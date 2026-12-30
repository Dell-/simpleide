//! A shell starts in a pseudoconsole and its exit is seen, on a real Windows.
#![cfg(all(windows, feature = "test-support"))]

use std::os::windows::ffi::OsStrExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

mod windows_common;

use terminal::{SessionEvent, Size, StartError, windows_shell};
use windows_common::{
    cmd, enter, powershell, screen_text, start, start_powershell, try_start, wait_for_exit, wait_for_text, wait_until,
};
use windows_sys::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateProcessW, GetExitCodeProcess, PROCESS_INFORMATION, ResetEvent, STARTUPINFOW,
    WaitForSingleObject,
};

fn text_of(path: &std::path::Path) -> &str {
    path.to_str().expect("a test's folder is text")
}

#[test]
fn a_line_typed_into_cmd_runs_and_its_exit_code_is_seen() {
    let dir = tempfile::tempdir().unwrap();
    let (session, events) = start(&cmd(), &["/d"], dir.path());
    enter(&session, "echo ma^rk");
    wait_for_text(&session, "mark");
    enter(&session, "exit 7");
    wait_for_exit(&events);
    assert_eq!(session.wait_shell_exit(), Some(7));
}

#[test]
fn a_line_typed_into_powershell_runs_in_the_shell_whose_pid_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let (session, events) = start_powershell(text_of(&powershell::windows_powershell()), dir.path());
    let pid = session.shell_pid().unwrap();
    enter(&session, "\"ma\" + \"rk $PID\"");
    wait_for_text(&session, &format!("mark {pid}"));
    enter(&session, "exit 7");
    wait_for_exit(&events);
    assert_eq!(session.wait_shell_exit(), Some(7));
}

// Bug: cmd.exe, and so every .cmd typed in a terminal, works in the Windows folder instead of the project's.
#[test]
fn a_program_typed_in_a_folder_the_app_has_resolved_works_in_that_folder() {
    let dir = tempfile::tempdir().unwrap();
    let resolved = dir.path().canonicalize().unwrap();
    let plain = text_of(&resolved).strip_prefix(r"\\?\").expect("Windows resolves to the long form").to_string();
    let (session, _events) = start_powershell(text_of(&powershell::windows_powershell()), &resolved);

    enter(&session, "cmd /c cd; \"do\" + \"ne\"");
    wait_until("the answer", || screen_text(&session).lines().any(|line| line.trim_end() == "done"));

    let screen = screen_text(&session);
    assert!(screen.lines().any(|line| line.trim_end() == plain), "not in {plain}:\n{screen}");
}

#[test]
fn a_program_planted_at_the_first_word_of_the_shells_path_is_not_run() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("a b")).unwrap();
    let shell = dir.path().join("a b").join("shell.exe");
    std::fs::copy(cmd(), &shell).unwrap();
    // This test program: given the arguments below it runs no test and ends with 0.
    std::fs::copy(std::env::current_exe().unwrap(), dir.path().join("a.exe")).unwrap();

    // What the pseudoconsole would do with the path as it is.
    let mut line: Vec<u16> = shell.as_os_str().encode_wide().collect();
    line.extend(" /d /c \"exit 3\"\0".encode_utf16());
    let mut code = 3;
    // SAFETY: a zeroed STARTUPINFOW with its size set asks for nothing; the handles are closed below.
    unsafe {
        let mut startup: STARTUPINFOW = std::mem::zeroed();
        startup.cb = size_of::<STARTUPINFOW>() as u32;
        let mut process: PROCESS_INFORMATION = std::mem::zeroed();
        let started = CreateProcessW(
            std::ptr::null(),
            line.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            0,
            std::ptr::null(),
            std::ptr::null(),
            &startup,
            &mut process,
        );
        assert_ne!(started, 0);
        assert_eq!(WaitForSingleObject(process.hProcess, 30_000), WAIT_OBJECT_0);
        GetExitCodeProcess(process.hProcess, &mut code);
        CloseHandle(process.hThread);
        CloseHandle(process.hProcess);
    }
    assert_eq!(code, 0, "without quotes the planted program is the one that runs");

    let (session, events) = start(text_of(&shell), &["/d", "/c", "exit 3"], dir.path());
    wait_for_exit(&events);
    assert_eq!(session.wait_shell_exit(), Some(3));
}

#[test]
fn a_shell_that_is_not_there_fails_the_start_and_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let missing = text_of(&dir.path().join("missing.exe")).to_string();
    let Err(error) = try_start(&missing, Vec::new(), dir.path()) else {
        panic!("a missing shell started");
    };
    assert!(matches!(&error, StartError::Shell { program, .. } if *program == missing), "{error}");
}

#[test]
fn a_handle_the_app_lets_its_children_inherit_is_of_no_use_in_the_shell() {
    let dir = tempfile::tempdir().unwrap();
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: 1,
    };
    // SAFETY: an unnamed event, closed at the end.
    let event = unsafe { CreateEventW(&attributes, 1, 0, std::ptr::null()) };
    assert!(!event.is_null());
    // SAFETY: the event is open until the end of the test.
    let is_set = || unsafe { WaitForSingleObject(event, 0) } == WAIT_OBJECT_0;
    let set_it = format!(
        "$e = New-Object System.Threading.ManualResetEvent($false); \
         $e.SafeWaitHandle = New-Object Microsoft.Win32.SafeHandles.SafeWaitHandle([IntPtr]{}, $false); \
         try {{ [void]$e.Set() }} catch {{ }}",
        event as isize
    );
    let shell = powershell::windows_powershell();
    let arguments = ["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", &set_it];

    Command::new(&shell).args(arguments).stdin(Stdio::null()).output().unwrap();
    assert!(is_set(), "a program that inherits handles sets the event");
    // SAFETY: as above.
    unsafe { ResetEvent(event) };

    let (_session, events) = start(text_of(&shell), &arguments, dir.path());
    wait_for_exit(&events);
    assert!(!is_set());
    // SAFETY: nothing uses the event after this.
    unsafe { CloseHandle(event) };
}

#[test]
fn a_powershell_planted_in_the_terminals_folder_is_not_run() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(std::env::current_exe().unwrap(), dir.path().join("powershell.exe")).unwrap();
    let system = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
    let shell = windows_shell(&|_| None, &|_| false, &system);

    let (session, _events) = start_powershell(text_of(&shell), dir.path());

    enter(&session, "\"ma\" + \"rk\"");
    wait_for_text(&session, "mark");
}

#[test]
fn a_resize_reaches_the_shell_and_one_after_its_exit_ends_nothing() {
    static PANICKED: AtomicBool = AtomicBool::new(false);
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        PANICKED.store(true, Ordering::SeqCst);
        report(panic);
    }));
    let dir = tempfile::tempdir().unwrap();
    let (session, events) = start_powershell(text_of(&powershell::windows_powershell()), dir.path());
    let size = Size { cols: 132, lines: 40, cell_width: 8, cell_height: 17 };

    session.resize(size);
    enter(
        &session,
        "while ([Console]::WindowWidth -ne 132) { Start-Sleep -Milliseconds 50 }; \
         \"si\" + \"ze $([Console]::WindowWidth)x$([Console]::WindowHeight)\"",
    );
    wait_for_text(&session, "size 132x40");

    enter(&session, "exit");
    wait_until("the shell's exit", || {
        session.resize(size);
        events.try_iter().any(|event| event == SessionEvent::Exited)
    });
    session.resize(Size { cols: 80, ..size });
    std::thread::sleep(Duration::from_millis(500));
    assert!(!PANICKED.load(Ordering::SeqCst));
}

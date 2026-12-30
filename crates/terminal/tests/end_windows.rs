//! The end of a terminal takes the whole tree of its shell with it, on a real Windows. Every program is looked at
//! through a handle opened while it ran.
#![cfg(all(windows, feature = "test-support"))]

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

mod windows_common;

use terminal::{Session, StartError, set_test_job_fails};
use windows_common::{cmd, enter, start, try_start, wait_until};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, DETACHED_PROCESS, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};

/// The folder a helper writes its pids into; without it a helper is a test that does nothing.
const HELPER: &str = "TERMINAL_END_HELPER";

fn ping(flags: u32) -> Child {
    let root = std::env::var_os("SystemRoot").unwrap();
    Command::new(Path::new(&root).join(r"System32\ping.exe"))
        .args(["-n", "300", "127.0.0.1"])
        .creation_flags(flags)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

/// Under another name first, so that a reader never sees half a list.
fn write_pids(folder: &Path, name: &str, pids: &[u32]) {
    let text: Vec<String> = pids.iter().map(ToString::to_string).collect();
    std::fs::write(folder.join("part"), text.join(" ")).unwrap();
    std::fs::rename(folder.join("part"), folder.join(name)).unwrap();
}

struct Running(u32, HANDLE);

impl Running {
    fn open(pid: u32) -> Running {
        // SAFETY: the handle is closed on drop.
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        assert!(!handle.is_null(), "process {pid} is not there");
        // SAFETY: the handle is open.
        assert_eq!(unsafe { WaitForSingleObject(handle, 0) }, WAIT_TIMEOUT, "process {pid} already ended");
        Running(pid, handle)
    }

    fn ends(&self) {
        // SAFETY: the handle is open.
        assert_eq!(unsafe { WaitForSingleObject(self.1, 10_000) }, WAIT_OBJECT_0, "process {} lives", self.0);
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // SAFETY: opened in `open` and closed once.
        unsafe { CloseHandle(self.1) };
    }
}

fn pids(folder: &Path, name: &str) -> Vec<Running> {
    let file = folder.join(name);
    wait_until(name, || file.exists());
    let text = std::fs::read_to_string(file).unwrap();
    text.split(' ').map(|pid| Running::open(pid.parse().unwrap())).collect()
}

/// In the terminal: an attached program (the helper itself and one more), a detached one and one without a window.
#[test]
fn helper_starts_programs() {
    let Some(folder) = std::env::var_os(HELPER) else {
        return;
    };
    let children = [ping(0), ping(DETACHED_PROCESS), ping(CREATE_NO_WINDOW)];
    let mut all: Vec<u32> = children.iter().map(Child::id).collect();
    all.push(std::process::id());
    write_pids(Path::new(&folder), "tree", &all);
    std::thread::sleep(Duration::from_secs(300));
}

/// A terminal with its tree, the shell first.
fn terminal_with_a_tree(folder: &Path) -> (Session, Vec<Running>) {
    let (session, _events) = start(&cmd(), &["/d"], folder);
    let shell = Running::open(session.shell_pid().unwrap());
    let helper = std::env::current_exe().unwrap();
    enter(&session, &format!("set {HELPER}={}", folder.display()));
    enter(&session, &format!("\"{}\" --exact helper_starts_programs", helper.display()));
    let mut all = vec![shell];
    all.extend(pids(folder, "tree"));
    (session, all)
}

#[test]
fn ending_a_terminal_ends_its_shell_and_all_it_started_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let mut other = ping(CREATE_NO_WINDOW);
    let (session, all) = terminal_with_a_tree(dir.path());

    session.end();
    session.end();

    all.iter().for_each(Running::ends);
    wait_until("the session to be gone", || session.is_gone());
    assert!(other.try_wait().unwrap().is_none(), "a program that is not the terminal's was ended");
    other.kill().unwrap();
}

#[test]
fn dropping_a_terminal_ends_its_shell_and_all_it_started() {
    let dir = tempfile::tempdir().unwrap();
    let (session, all) = terminal_with_a_tree(dir.path());

    drop(session);

    all.iter().for_each(Running::ends);
}

/// The window's process: a terminal with its tree and a child of its own that inherits what can be inherited.
#[test]
fn helper_holds_a_terminal() {
    let Some(folder) = std::env::var_os(HELPER) else {
        return;
    };
    let folder = PathBuf::from(folder);
    let (session, _events) = start(&cmd(), &["/d"], &folder);
    write_pids(&folder, "shell", &[session.shell_pid().unwrap()]);
    write_pids(&folder, "child", &[ping(CREATE_NO_WINDOW).id()]);
    let helper = std::env::current_exe().unwrap();
    enter(&session, &format!("set {HELPER}={}", folder.display()));
    enter(&session, &format!("\"{}\" --exact helper_starts_programs", helper.display()));
    std::thread::sleep(Duration::from_secs(300));
}

#[test]
fn killing_the_process_that_holds_a_terminal_ends_its_shell_and_all_it_started() {
    let dir = tempfile::tempdir().unwrap();
    let mut holder = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "helper_holds_a_terminal"])
        .env(HELPER, dir.path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let tree = pids(dir.path(), "tree");
    let shell = pids(dir.path(), "shell");
    let child = pids(dir.path(), "child");

    holder.kill().unwrap();
    holder.wait().unwrap();

    shell.iter().chain(&tree).for_each(Running::ends);
    // Still running: the run's own job ends it with everything else.
    // SAFETY: the handle is open.
    assert_eq!(unsafe { WaitForSingleObject(child[0].1, 0) }, WAIT_TIMEOUT);
}

#[test]
fn a_shell_that_cannot_be_put_in_its_job_is_ended_and_the_start_fails() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("shells");
    std::fs::create_dir(&folder).unwrap();
    set_test_job_fails(true);

    let started = try_start(&cmd(), vec!["/d".into()], &folder);

    set_test_job_fails(false);
    assert!(matches!(started, Err(StartError::Shell { .. })));
    // A running shell holds its folder.
    wait_until("the shell to be gone", || std::fs::remove_dir(&folder).is_ok());
}

//! A real shell in a pseudoconsole, for the tests that run on Windows.
#![allow(dead_code)]

#[path = "../powershell/mod.rs"]
pub mod powershell;
#[path = "../temp_home/mod.rs"]
mod temp_home;

use std::path::Path;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

pub use temp_home::temp_home_env;
use terminal::{Palette, Rgb, Session, SessionConfig, SessionEvent, Size, StartError, set_test_shell_arguments};

const LIMIT: Duration = Duration::from_secs(30);

/// A PowerShell script that reads its input as VT bytes twice, each time up to a `q`, and writes them out: before it
/// has set mode 1 and after. 0x200 is ENABLE_VIRTUAL_TERMINAL_INPUT.
pub const ARROWS_BEFORE_AND_AFTER_MODE_1: &str = "Add-Type -Name Console -Namespace Test -MemberDefinition '\
    [DllImport(\"kernel32.dll\")] public static extern IntPtr GetStdHandle(int which); \
    [DllImport(\"kernel32.dll\")] public static extern bool SetConsoleMode(IntPtr handle, int mode);'; \
    [void][Test.Console]::SetConsoleMode([Test.Console]::GetStdHandle(-10), 0x200); \
    foreach ($form in 'normal', 'application') { \
    if ($form -eq 'application') { [Console]::Write([char]27 + '[?1h') }; \
    'ready-' + $form; $s = $form; \
    while (($c = [Console]::ReadKey($true).KeyChar) -ne 'q') { $s += \" $([int]$c)\" }; $s }";

pub fn cmd() -> String {
    std::env::var("ComSpec").expect("Windows names its command prompt")
}

pub fn palette() -> Palette {
    let grey = Rgb(0x80, 0x80, 0x80);
    Palette { ansi: [grey; 16], foreground: grey, background: Rgb(0, 0, 0) }
}

pub fn config(shell: &str, folder: &Path) -> SessionConfig {
    SessionConfig {
        shell: shell.into(),
        folder: folder.into(),
        size: Size { cols: 200, lines: 50, cell_width: 8, cell_height: 17 },
        palette: palette(),
        host: None,
        env: temp_home_env(folder),
        deadline: None,
    }
}

pub fn try_start(
    shell: &str,
    arguments: Vec<String>,
    folder: &Path,
) -> Result<(Session, Receiver<SessionEvent>), StartError> {
    let config = config(shell, folder);
    set_test_shell_arguments(arguments);
    let (tx, rx) = channel();
    let session = Session::start(config, move |event| {
        let _ = tx.send(event);
    })?;
    Ok((session, rx))
}

pub fn start(shell: &str, arguments: &[&str], folder: &Path) -> (Session, Receiver<SessionEvent>) {
    let arguments = arguments.iter().map(ToString::to_string).collect();
    try_start(shell, arguments, folder).expect("the shell starts")
}

/// `shell` is a PowerShell; its history is a file of `folder`.
pub fn start_powershell(shell: &str, folder: &Path) -> (Session, Receiver<SessionEvent>) {
    try_start(shell, powershell::arguments(&folder.join("history.txt")), folder).expect("PowerShell starts")
}

pub fn screen_text(session: &Session) -> String {
    session.frame().text.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join("\n")
}

pub fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < LIMIT, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub fn wait_for_text(session: &Session, needle: &str) {
    wait_until(needle, || screen_text(session).contains(needle));
}

pub fn wait_for_exit(events: &Receiver<SessionEvent>) {
    wait_until("the shell's exit", || events.try_iter().any(|event| event == SessionEvent::Exited));
}

pub fn enter(session: &Session, line: &str) {
    session.write(format!("{line}\r").into_bytes());
}

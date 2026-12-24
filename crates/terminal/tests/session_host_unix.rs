//! The session scenarios, run twice: direct (a PTY of the process) and over an in-process host through a
//! `HostLink`. The same `Session` interface must give the same results. Linux (`/proc`).
#![cfg(unix)]

mod host_common;
mod temp_home;

use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use host_common::{Host, pid_alive};
use temp_home::temp_home_env;
use terminal::{HostLink, Palette, Rgb, Session, SessionConfig, SessionEvent, Size, StartError};

const LIMIT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug)]
enum Mode {
    Direct,
    Hosted,
}

/// A started session; the session ends before the host does.
struct Rig {
    session: Session,
    rx: Receiver<SessionEvent>,
    _host: Option<Host>,
}

fn config(shell: &str, folder: &Path, host: Option<Arc<HostLink>>) -> SessionConfig {
    let grey = Rgb(0x80, 0x80, 0x80);
    SessionConfig {
        shell: shell.into(),
        folder: folder.into(),
        size: Size { cols: 80, lines: 24, cell_width: 8, cell_height: 17 },
        palette: Palette { ansi: [grey; 16], foreground: grey, background: Rgb(0, 0, 0) },
        host,
        env: temp_home_env(folder),
        deadline: None,
    }
}

fn start(mode: Mode, folder: &Path) -> Rig {
    let host = match mode {
        Mode::Direct => None,
        Mode::Hosted => Some(Host::start()),
    };
    let link = host.as_ref().map(Host::link);
    let (tx, rx) = channel();
    let session = Session::start(config("/bin/sh", folder, link), move |event| {
        let _ = tx.send(event);
    })
    .expect("sh starts");
    Rig { session, rx, _host: host }
}

fn screen_text(session: &Session) -> String {
    session.frame().text.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join("\n")
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < LIMIT, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_for_text(session: &Session, needle: &str) {
    wait_until(needle, || screen_text(session).contains(needle));
}

fn run(session: &Session, command: &str) {
    session.write(format!("{command}\n").into_bytes());
}

/// Each scenario is a function of the mode; both modes are tests of their own.
macro_rules! both_modes {
    ($($name:ident => $scenario:ident),* $(,)?) => {
        mod direct { $( #[test] fn $name() { super::$scenario(super::Mode::Direct) } )* }
        mod hosted { $( #[test] fn $name() { super::$scenario(super::Mode::Hosted) } )* }
    };
}

both_modes! {
    the_shell_starts_in_the_given_folder_and_its_output_arrives => folder_and_output,
    the_program_sees_the_new_size_after_resize => resize,
    exit_is_reported_once_the_shell_ends => exit_event,
    ending_removes_the_shell_and_its_program_within_two_seconds => end_with_a_child,
    a_missing_shell_is_an_error_with_its_name => missing_shell,
}

// Bug: the relay starts the shell in the host's folder, or loses the first output. Fails: a hosted session that
// starts in the wrong folder or never shows output.
fn folder_and_output(mode: Mode) {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().canonicalize().unwrap();
    let rig = start(mode, &folder);
    assert_eq!(rig.rx.recv_timeout(LIMIT), Ok(SessionEvent::Output));
    run(&rig.session, "pwd");
    wait_for_text(&rig.session, folder.to_str().unwrap());
}

// Bug: a resize that stops at the local grid and never reaches the host (the program keeps 24x80), or reaches it with
// columns and rows swapped.
fn resize(mode: Mode) {
    let dir = tempfile::tempdir().unwrap();
    let rig = start(mode, dir.path());
    rig.session.resize(Size { cols: 40, lines: 12, cell_width: 8, cell_height: 17 });
    assert_eq!((rig.session.frame().cols, rig.session.frame().lines), (40, 12));
    // Typed text and the size reach a hosted shell by two connections, so the text may be there first. The command's
    // own echo must not hold the text waited for.
    run(&rig.session, "until [ \"$(stty size | tr ' ' x)\" = 12x40 ]; do sleep 0.02; done; stty size");
    wait_for_text(&rig.session, "12 40");
}

// Bug: the host's `Exited` never becomes `SessionEvent::Exited`, or `is_gone` stays false after the shell's end.
fn exit_event(mode: Mode) {
    let dir = tempfile::tempdir().unwrap();
    let rig = start(mode, dir.path());
    run(&rig.session, "exit 3");
    wait_until("the exit event", || rig.rx.recv_timeout(Duration::from_millis(50)) == Ok(SessionEvent::Exited));
    wait_until("the shell to be gone", || rig.session.is_gone());
}

// Bug: ending a hosted session leaves the shell's foreground program running, or takes longer than 2 s.
fn end_with_a_child(mode: Mode) {
    let dir = tempfile::tempdir().unwrap();
    let pid_file = dir.path().join("pid");
    let rig = start(mode, dir.path());
    run(&rig.session, &format!("sh -c 'echo $$ > {}; exec sleep 1000'", pid_file.display()));
    wait_until("the program's pid file", || std::fs::read_to_string(&pid_file).is_ok_and(|s| s.ends_with('\n')));
    let program: u32 = std::fs::read_to_string(&pid_file).unwrap().trim().parse().unwrap();
    rig.session.end();
    let ended = Instant::now();
    wait_until("the shell and the program to be gone", || rig.session.is_gone() && !pid_alive(program));
    assert!(ended.elapsed() < Duration::from_secs(2), "took {:?}", ended.elapsed());
}

// Bug: a shell that cannot start hangs the first terminal over a host (a failing `Spawn` is answered by `Exited` 127; the client
// must turn it into the error within 2 s), or is reported with another program's name. The error kind is not asserted over a link.
fn missing_shell(mode: Mode) {
    let dir = tempfile::tempdir().unwrap();
    let host = match mode {
        Mode::Direct => None,
        Mode::Hosted => Some(Host::start()),
    };
    let link = host.as_ref().map(Host::link);
    let folder = dir.path().to_path_buf();
    let (tx, rx) = channel();
    let worker = std::thread::spawn(move || {
        // The session is dropped here: only the verdict crosses the thread.
        let verdict = Session::start(config("/nonexistent/shell", &folder, link), |_| {}).map(|_| ());
        let _ = tx.send(verdict);
    });
    match rx.recv_timeout(Duration::from_secs(2)) {
        Ok(Err(StartError::Shell { program, .. })) => assert_eq!(program, "/nonexistent/shell"),
        other => panic!("{mode:?}: expected a start error naming the shell, got {other:?}"),
    }
    worker.join().unwrap();
}

// Bug: the exit event overtakes the last output (`drain_on_exit` off): the last line of a command is lost when the
// shell ends. The 5000 lines before it keep bytes in the socket when the exit is signalled.
#[test]
fn output_written_just_before_the_shell_exits_is_on_the_screen_when_the_exit_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let rig = start(Mode::Hosted, dir.path());
    run(&rig.session, "seq 1 5000; printf 'last-%s\\n' 42; exit 0");
    wait_until("the exit event", || rig.rx.recv_timeout(Duration::from_millis(50)) == Ok(SessionEvent::Exited));
    let text = screen_text(&rig.session);
    assert!(text.contains("last-42"), "the screen at the exit event lacks the last line:\n{text}");
    assert!(text.contains("5000"), "the screen at the exit event lacks the end of the output:\n{text}");
}

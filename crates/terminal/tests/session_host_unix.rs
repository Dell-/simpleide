//! The session scenarios, run twice: direct (a PTY of the process) and over an in-process host through a
//! `HostLink`. The same `Session` interface must give the same results.
#![cfg(unix)]

mod host_common;
mod temp_home;

use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use host_common::{Host, pid_alive, wait_dead};
use temp_home::temp_home_env;
use terminal::{Gone, HostLink, Opener, Palette, Rgb, Session, SessionConfig, SessionEvent, Size, StartError};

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

/// Longer than a shell takes to go after its `End`.
const NO_END: Duration = Duration::from_millis(700);

// Each test holds a link of its own: the loss of the last one would end the shells by itself.

/// Drops `value` as the unwinding of a panic on its thread does.
fn drop_by_panic<T: Send + 'static>(value: T) {
    let panicked = std::thread::spawn(move || {
        let _value = value;
        panic!("a test's panic");
    });
    assert!(panicked.join().is_err());
}

fn hosted_shell(link: &Arc<HostLink>, folder: &Path) -> (Session, u32) {
    let session = Session::start(config("/bin/sh", folder, Some(link.clone())), |_| {}).expect("sh starts");
    let pid = session.shell_pid().unwrap();
    (session, pid)
}

// Bug: a crash by panic that ends every terminal it should have kept.
#[test]
fn a_hosted_session_dropped_by_a_panic_sends_no_end() {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::start();
    let link = host.link();
    let (session, pid) = hosted_shell(&link, dir.path());
    host.track(pid);
    drop_by_panic(session);
    std::thread::sleep(NO_END);
    assert!(pid_alive(pid), "the shell was ended");
}

#[test]
fn a_hosted_session_dropped_without_a_panic_ends_its_shell() {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::start();
    let link = host.link();
    let (session, pid) = hosted_shell(&link, dir.path());
    host.track(pid);
    drop(session);
    assert!(wait_dead(pid, LIMIT), "the shell runs on");
}

/// What a window holds of two kept tabs: the first has its session, the second's attach is asked.
fn two_kept_tabs(
    link: Arc<HostLink>,
    folder: &Path,
    gate: Receiver<()>,
    started: std::sync::mpsc::Sender<u32>,
) -> (Session, terminal::Ticket<Session>, Opener<(), Session>) {
    let (first, pid) = hosted_shell(&link, folder);
    started.send(pid).unwrap();
    let folder = folder.to_path_buf();
    let gate = std::sync::Mutex::new(gate);
    let opener = Opener::new(
        move |(): (), _: &dyn Fn() -> bool| {
            let (second, pid) = hosted_shell(&link, &folder);
            started.send(pid).unwrap();
            let _ = gate.lock().unwrap().recv_timeout(LIMIT);
            second
        },
        |session: Session| -> Gone {
            session.end();
            Box::new(move || session.is_gone())
        },
    );
    let second = opener.ask(());
    (first, second, opener)
}

// Bug: the panic ends the shell of an attach that nobody took yet, answered or still under way.
#[test]
fn a_panic_of_the_owner_ends_no_shell_of_an_attach_that_answered() {
    for answered_before_the_drop in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let host = Host::start();
        let (release, gate) = channel();
        let (started, pids) = channel();
        let link = host.link();
        let tabs = two_kept_tabs(link.clone(), dir.path(), gate, started);
        let both = [pids.recv_timeout(LIMIT).unwrap(), pids.recv_timeout(LIMIT).unwrap()];
        both.iter().for_each(|pid| host.track(*pid));
        if answered_before_the_drop {
            release.send(()).unwrap();
            // The answer is handed back a moment after the start returns.
            std::thread::sleep(NO_END);
            drop_by_panic(tabs);
        } else {
            drop_by_panic(tabs);
            release.send(()).unwrap();
        }
        std::thread::sleep(NO_END);
        assert_eq!(both.map(pid_alive), [true, true], "answered before the drop: {answered_before_the_drop}");
    }
}

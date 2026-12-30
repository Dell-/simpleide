//! What runs in a terminal (`ForegroundProbe::running`) with a real `/bin/sh` in a PTY, direct and over an
//! in-process host. A job in the background must not read as an idle terminal. The
//! reads of a made-up process folder are unit tests of `os.rs` (`running_tests`), the reading of macOS's lists those of
//! `os/list.rs`. The shell's HOME and the four `XDG_*_HOME` are the test's own temporary folders.
#![cfg(unix)]

mod host_common;
mod temp_home;

use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use host_common::Host;
use temp_home::temp_home_env;
use terminal::{HostLink, Palette, Rgb, Running, Session, SessionConfig, SessionEvent, Size};

const LIMIT: Duration = Duration::from_secs(5);

fn config(folder: &Path, host: Option<Arc<HostLink>>) -> SessionConfig {
    let grey = Rgb(0x80, 0x80, 0x80);
    SessionConfig {
        shell: "/bin/sh".into(),
        folder: folder.into(),
        size: Size { cols: 80, lines: 24, cell_width: 8, cell_height: 17 },
        palette: Palette { ansi: [grey; 16], foreground: grey, background: Rgb(0, 0, 0) },
        host,
        env: temp_home_env(folder),
        deadline: None,
    }
}

/// A started session; the session ends before the host does.
struct Rig {
    session: Session,
    _rx: Receiver<SessionEvent>,
    _host: Option<Host>,
}

fn start_with(folder: &Path, host: Option<Host>) -> Rig {
    let link = host.as_ref().map(Host::link);
    let (tx, rx) = channel();
    let session = Session::start(config(folder, link), move |event| {
        let _ = tx.send(event);
    })
    .expect("sh starts");
    Rig { session, _rx: rx, _host: host }
}

fn start(folder: &Path) -> Rig {
    start_with(folder, None)
}

fn screen_text(session: &Session) -> String {
    session.frame().text.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join("\n")
}

fn run(session: &Session, command: &str) {
    session.write(format!("{command}\n").into_bytes());
}

fn wait_until(what: &str, limit: Duration, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < limit, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_for_text(session: &Session, needle: &str) {
    wait_until(needle, LIMIT, || screen_text(session).contains(needle));
}

/// Waits until the answer is `expected`; the failure says what it stayed at.
fn wait_for_running(session: &Session, expected: &Running, limit: Duration) {
    let started = Instant::now();
    loop {
        let seen = session.foreground_probe().running();
        if seen == *expected {
            return;
        }
        assert!(started.elapsed() < limit, "running() stays {seen:?}, wanted {expected:?}; screen: {}", screen_text(session));
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn sleep_named() -> Option<String> {
    Some("sleep".into())
}

// Break: the background job read as idle (`sleep 30 &` and the terminal closes
// without a question). A bug.
#[test]
fn a_job_in_the_background_with_the_shell_in_front_is_background() {
    let dir = tempfile::tempdir().unwrap();
    let rig = start(dir.path());
    run(&rig.session, "sleep 30 &");
    wait_for_running(&rig.session, &Running::Background(sleep_named()), LIMIT);
    run(&rig.session, "echo marker-$((6*7))");
    wait_for_text(&rig.session, "marker-42");
    assert_eq!(rig.session.foreground_probe().running(), Running::Background(sleep_named()), "still at the prompt");
}

// Break: a shell with nothing running answers something else than `Idle` (the question would be asked at every
// close), or one that ended leaves the answer behind. A bug.
#[test]
fn a_shell_at_its_prompt_with_nothing_running_is_idle() {
    let dir = tempfile::tempdir().unwrap();
    let rig = start(dir.path());
    run(&rig.session, "echo marker-$((1+2))");
    wait_for_text(&rig.session, "marker-3");
    assert_eq!(rig.session.foreground_probe().running(), Running::Idle, "after a command that ended");
    run(&rig.session, "sleep 1");
    run(&rig.session, "echo marker-$((2+2))");
    wait_for_text(&rig.session, "marker-4");
    assert_eq!(rig.session.foreground_probe().running(), Running::Idle, "after a program that ended");
}

// Break: a pause between the two children reads. The answer is asked on the UI thread for every idle terminal (the
// Restart popover, then once a second), so it takes microseconds. A bug.
#[test]
fn the_answer_for_an_idle_shell_is_given_without_a_pause() {
    let dir = tempfile::tempdir().unwrap();
    let rig = start(dir.path());
    run(&rig.session, "echo marker-$((3+3))");
    wait_for_text(&rig.session, "marker-6");
    let probe = rig.session.foreground_probe();
    let started = Instant::now();
    for _ in 0..10 {
        assert_eq!(probe.running(), Running::Idle);
    }
    assert!(started.elapsed() < Duration::from_millis(100), "ten answers took {:?}", started.elapsed());
}

// Break: a pipeline whose leader has ended answers without a name, or reads as idle. A bug.
#[test]
fn a_pipeline_whose_leader_has_ended_is_in_front_with_a_name() {
    let dir = tempfile::tempdir().unwrap();
    let rig = start(dir.path());
    run(&rig.session, "true | sleep 30");
    let probe = rig.session.foreground_probe();
    wait_until("a named program in front", LIMIT, || matches!(probe.running(), Running::Front(Some(_))));
}

// Break: the wrong row when both exist: a program in front and another behind the shell answer `Background`. A bug.
#[test]
fn a_program_in_front_and_another_in_the_background_is_front() {
    let dir = tempfile::tempdir().unwrap();
    let rig = start(dir.path());
    run(&rig.session, "sleep 30 &");
    run(&rig.session, "echo marker-$((6*7))");
    wait_for_text(&rig.session, "marker-42");
    run(&rig.session, "sleep 31");
    wait_for_running(&rig.session, &Running::Front(sleep_named()), LIMIT);
}

// Break: a random child named (the last, or the one with the highest pid). `sleep` starts first and `yes` after it;
// the oldest is named. A bug.
#[test]
fn of_two_background_jobs_the_oldest_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let rig = start(dir.path());
    let started = dir.path().join("yes-pid");
    run(&rig.session, "sleep 40 &");
    run(&rig.session, &format!("yes > /dev/null & echo $! > {}", started.display()));
    wait_until("both jobs to run", LIMIT, || std::fs::read_to_string(&started).is_ok_and(|s| s.ends_with('\n')));
    wait_for_running(&rig.session, &Running::Background(sleep_named()), LIMIT);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(rig.session.foreground_probe().running(), Running::Background(sleep_named()));
}

// Break: an ended shell asking (it has no terminal group any more: `foreground` says `Unknown`, and an `Unknown`
// there must not become the answer); `end()` on a gone shell panics. A bug.
#[test]
fn a_shell_that_has_ended_is_idle_and_ending_it_again_is_harmless() {
    let dir = tempfile::tempdir().unwrap();
    let rig = start(dir.path());
    run(&rig.session, "exit");
    wait_until("the shell to be gone", LIMIT, || rig.session.is_gone());
    assert_eq!(rig.session.foreground_probe().running(), Running::Idle);
    rig.session.end();
    assert_eq!(rig.session.foreground_probe().running(), Running::Idle);
}

// Break: a hosted shell that answers from who holds the terminal alone, so a job in the background reads as an idle
// terminal (or every hosted terminal as not known) and a close ends it without the question.
#[test]
fn over_a_host_the_answer_is_the_direct_paths_idle_background_and_front() {
    let dir = tempfile::tempdir().unwrap();
    let rig = start_with(dir.path(), Some(Host::start()));
    run(&rig.session, "echo marker-$((7*6))");
    wait_until("the marker", Duration::from_secs(10), || screen_text(&rig.session).contains("marker-42"));
    wait_for_running(&rig.session, &Running::Idle, Duration::from_secs(10));
    run(&rig.session, "sleep 33 &");
    run(&rig.session, "echo marker-$((7*7))");
    wait_until("the second marker", Duration::from_secs(10), || screen_text(&rig.session).contains("marker-49"));
    wait_for_running(&rig.session, &Running::Background(sleep_named()), Duration::from_secs(10));
    run(&rig.session, "sleep 34");
    wait_for_running(&rig.session, &Running::Front(sleep_named()), Duration::from_secs(10));
}

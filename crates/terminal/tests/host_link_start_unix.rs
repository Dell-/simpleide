//! `HostLink::start` waits for its helper's host as long as its caller says, on one connection, and leaves nothing
//! behind when it gives up. The stand-in helpers are scripts and this test binary run again.
#![cfg(unix)]

mod host_common;
mod temp_home;

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use host_common::{LIMIT, wait_dead};
use temp_home::temp_home_env;
use terminal::protocol::{Message, PROTOCOL, encode};
use terminal::{HostLink, LinkError, StartFault};

/// The part a run of this binary plays; unset in a test run.
const CHILD: &str = "SIMPLE_IDE_TEST_CHILD";
const CHILD_RUNTIME: &str = "SIMPLE_IDE_TEST_CHILD_RUNTIME";
/// The stand-in host writes one line here for each connection it accepts.
const CHILD_ACCEPTED: &str = "SIMPLE_IDE_TEST_CHILD_ACCEPTED";

// Not a test of its own: without the variables it does nothing. "answers-late" listens at once and answers `Hello`
// after 1 s, "listens-late" listens after 1 s, "never-answers" holds its connections open and says nothing.
#[test]
fn a_child_process_of_these_tests() {
    let Ok(role) = std::env::var(CHILD) else { return };
    let runtime = PathBuf::from(std::env::var_os(CHILD_RUNTIME).unwrap());
    let accepted = PathBuf::from(std::env::var_os(CHILD_ACCEPTED).unwrap());
    let pause = Duration::from_secs(1);
    if role == "listens-late" {
        std::thread::sleep(pause);
    }
    let pid = std::process::id();
    let listener = UnixListener::bind(runtime.join(format!("terminal-host-{pid}-0"))).unwrap();
    let mut held = Vec::new();
    for stream in listener.incoming() {
        let mut stream = stream.unwrap();
        let mut log = std::fs::OpenOptions::new().create(true).append(true).open(&accepted).unwrap();
        writeln!(log, "accepted").unwrap();
        if role == "never-answers" {
            held.push(stream);
            continue;
        }
        let answering = role.clone();
        std::thread::spawn(move || {
            let mut chunk = [0u8; 64];
            let _ = stream.read(&mut chunk);
            if answering == "answers-late" {
                std::thread::sleep(pause);
            }
            let answer = Message::HostHello { protocol: PROTOCOL, connection: 1 };
            let _ = stream.write_all(&encode(&answer).unwrap());
            // The link's end is the stand-in's: nothing of a passed test is left running.
            while stream.read(&mut chunk).is_ok_and(|read| read > 0) {}
            std::process::exit(0);
        });
    }
}

/// Script files are written and executed in this process: one test at a time ("text file busy").
static SCRIPTS: Mutex<()> = Mutex::new(());

/// A runtime folder and, beside it, a helper script that records its pid and then runs `body`.
struct Stand {
    dir: tempfile::TempDir,
    runtime: tempfile::TempDir,
    _one: MutexGuard<'static, ()>,
}

impl Stand {
    fn new() -> Stand {
        let one = SCRIPTS.lock().unwrap_or_else(|e| e.into_inner());
        let private = std::fs::Permissions::from_mode(0o700);
        let runtime = tempfile::Builder::new().permissions(private).tempdir().unwrap();
        Stand { dir: tempfile::tempdir().unwrap(), runtime, _one: one }
    }

    fn helper(&self, body: &str) -> PathBuf {
        let path = self.dir.path().join("helper");
        let script = format!("#!/bin/sh\necho $$ > '{}'\n{body}\n", self.dir.path().join("pid").display());
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        path
    }

    /// The helper that is this binary as the stand-in host `role`.
    fn host(&self, role: &str) -> PathBuf {
        self.helper(&format!(
            "exec env {CHILD}={role} {CHILD_RUNTIME}='{}' {CHILD_ACCEPTED}='{}' '{}' \
             --exact a_child_process_of_these_tests",
            self.runtime.path().display(),
            self.accepted().display(),
            std::env::current_exe().unwrap().display(),
        ))
    }

    fn accepted(&self) -> PathBuf {
        self.dir.path().join("accepted")
    }

    fn pid(&self) -> u32 {
        std::fs::read_to_string(self.dir.path().join("pid")).unwrap().trim().parse().unwrap()
    }

    fn start(&self, helper: PathBuf, wanted: Arc<AtomicBool>) -> Receiver<Result<HostLink, LinkError>> {
        let runtime: PathBuf = self.runtime.path().into();
        let env = temp_home_env(&runtime);
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let goes_on = || wanted.load(Ordering::SeqCst);
            let _ = tx.send(HostLink::start(&runtime, || terminal::host::spawn(&helper, &runtime, &env), &goes_on));
        });
        rx
    }

    fn sockets(&self) -> usize {
        let entries = std::fs::read_dir(self.runtime.path()).unwrap().filter_map(Result::ok);
        entries.filter(|entry| entry.file_name().to_string_lossy().starts_with("terminal-host-")).count()
    }
}

fn wanted() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(true))
}

fn assert_gone(pid: u32) {
    assert!(wait_dead(pid, Duration::from_secs(5)), "the helper {pid} is left");
}

fn reached(stand: &Stand, role: &str) -> HostLink {
    let verdict = stand.start(stand.host(role), wanted());
    verdict.recv_timeout(LIMIT).expect("start returns").expect("the host is reached")
}

fn connections(accepted: &Path) -> usize {
    std::fs::read_to_string(accepted).unwrap().lines().count()
}

// Breaks (bug): a greeting given up and tried again, which ends a real host: its first connection is its owner's.
#[test]
fn a_host_that_answers_late_is_waited_for_on_one_connection() {
    let stand = Stand::new();
    let link = reached(&stand, "answers-late");
    assert!(!link.is_lost());
    assert_eq!(connections(&stand.accepted()), 1);
}

// Breaks (bug): a slow machine's helper is given up before it listens.
#[test]
fn a_helper_that_listens_late_is_reached() {
    let stand = Stand::new();
    let link = reached(&stand, "listens-late");
    assert!(!link.is_lost());
}

// Breaks (bug): a closed window leaves its helper waiting, or its socket lying.
#[test]
fn a_wait_that_is_given_up_leaves_no_helper_and_no_socket() {
    for never_listens in [false, true] {
        let stand = Stand::new();
        let helper = if never_listens { stand.helper("exec sleep 60") } else { stand.host("never-answers") };
        let still = wanted();
        let verdict = stand.start(helper, still.clone());
        let early = verdict.recv_timeout(Duration::from_millis(300)).map(|started| started.map(|_| ()));
        assert_eq!(early, Err(RecvTimeoutError::Timeout), "returned while wanted");
        still.store(false, Ordering::SeqCst);
        let ended = verdict.recv_timeout(Duration::from_secs(1)).expect("start returns once it is not wanted");
        match ended.map(|_| ()) {
            Err(LinkError::Start(StartFault::Silent { .. })) => {}
            other => panic!("never listens: {never_listens}: {other:?}"),
        }
        assert_gone(stand.pid());
        assert_eq!(stand.sockets(), 0, "never listens: {never_listens}");
    }
}

// Breaks (bug): a wait without an end for what no wait cures.
#[test]
fn a_socket_that_cannot_be_connected_to_fails_at_once() {
    let stand = Stand::new();
    // A link to itself; `$2` is the runtime folder.
    let helper = stand.helper("ln -s \"terminal-host-$$-0\" \"$2/terminal-host-$$-0\"; exec sleep 60");
    let verdict = stand.start(helper, wanted());
    let ended = verdict.recv_timeout(Duration::from_secs(1)).expect("start returns at once");
    match ended.map(|_| ()) {
        Err(LinkError::Start(StartFault::System(reason))) => assert!(!reason.is_empty()),
        other => panic!("{other:?}"),
    }
    assert_gone(stand.pid());
}

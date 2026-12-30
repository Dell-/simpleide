//! A helper's own end, a set time after its first stop signal (`host::stop_on_signals`). The stand-in helper is this
//! test binary run again.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus};
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process};
use terminal::host::{self, EndingHook, HostConfig};

/// The part a run of this binary plays; unset in a test run.
const CHILD: &str = "SIMPLE_IDE_TEST_CHILD";
const CHILD_RUNTIME: &str = "SIMPLE_IDE_TEST_CHILD_RUNTIME";
const HARD_END: Duration = Duration::from_secs(3);
/// What the one who ends a host waits before it says that it cannot.
const CALLERS_WAIT: Duration = Duration::from_secs(4);
const LIMIT: Duration = Duration::from_secs(20);

// Not a test of its own: without the variables it does nothing. "held" never gets past the start of its end, "prompt"
// ends at once; "held-for-good" is "held" without a hard end.
#[test]
fn a_child_process_of_these_tests() {
    let Ok(role) = std::env::var(CHILD) else { return };
    let mut config = HostConfig::new(PathBuf::from(std::env::var_os(CHILD_RUNTIME).unwrap()));
    config.first_owner_wait = LIMIT;
    if role != "prompt" {
        config.on_ending = Some(EndingHook(std::sync::Arc::new(|| std::thread::sleep(LIMIT))));
    }
    host::stop_on_signals(&config.stop, (role != "held-for-good").then_some(HARD_END)).unwrap();
    host::run(config).unwrap();
}

struct StandIn {
    child: Child,
    runtime: tempfile::TempDir,
}

impl StandIn {
    /// A host of the part `role`, listening; its signal handlers are in place before its socket is.
    fn start(role: &str) -> StandIn {
        let private = std::fs::Permissions::from_mode(0o700);
        let runtime = tempfile::Builder::new().permissions(private).tempdir().unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["a_child_process_of_these_tests", "--exact", "--test-threads=1"])
            .env(CHILD, role)
            .env(CHILD_RUNTIME, runtime.path())
            .spawn()
            .unwrap();
        let stand_in = StandIn { child, runtime };
        let started = Instant::now();
        while stand_in.sockets() == 0 {
            assert!(started.elapsed() < LIMIT, "the stand-in does not listen");
            std::thread::sleep(Duration::from_millis(10));
        }
        stand_in
    }

    fn sockets(&self) -> usize {
        std::fs::read_dir(self.runtime.path()).unwrap().count()
    }

    fn terminate(&self) {
        let pid = Pid::from_raw(self.child.id() as i32).unwrap();
        kill_process(pid, Signal::TERM).unwrap();
    }

    fn ended_within(&mut self, within: Duration) -> Option<ExitStatus> {
        let started = Instant::now();
        loop {
            let status = self.child.try_wait().unwrap();
            if status.is_some() || started.elapsed() >= within {
                return status;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        // Ended already, or a test failed.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// Break: a helper stuck on its way out that outlives the wait of whoever ends it, or one that is cut off before its
// own end had its time.
#[test]
fn a_helper_that_cannot_end_is_gone_within_the_callers_wait_and_not_at_once() {
    let mut held = StandIn::start("held");
    held.terminate();
    assert_eq!(held.ended_within(HARD_END - Duration::from_millis(500)), None, "cut off too early");
    let rest = CALLERS_WAIT - (HARD_END - Duration::from_millis(500));
    assert!(held.ended_within(rest).is_some(), "still there when the caller gives up");
}

// Break: a hard end that delays a host that ends in time, or takes its clean-up away.
#[test]
fn a_helper_that_ends_in_time_exits_as_ever_and_removes_its_socket() {
    let mut prompt = StandIn::start("prompt");
    prompt.terminate();
    let status = prompt.ended_within(HARD_END - Duration::from_secs(1)).expect("ends on its own");
    assert!(status.success(), "{status}");
    assert_eq!(prompt.sockets(), 0);
}

// Break: a host in another program's process (the tests' in-process hosts) that ends that program.
#[test]
fn without_a_hard_end_a_stop_signal_only_asks_the_host_to_stop() {
    let mut held = StandIn::start("held-for-good");
    held.terminate();
    assert_eq!(held.ended_within(CALLERS_WAIT), None);
}

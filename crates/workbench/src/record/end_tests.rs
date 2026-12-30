//! A recorded process is ended only if it is still that process.

#![cfg(any(target_os = "linux", target_os = "macos"))]

use super::*;
use crate::os::{self, Sameness};
use std::io::{BufRead, BufReader};
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

const SIGTERM: i32 = 15;

fn sleeper() -> (Child, u64) {
    let child = Command::new("sleep").arg("30").spawn().unwrap();
    let start = os::process_start(child.id()).unwrap();
    (child, start)
}

fn ended(child: &mut Child) -> ExitStatus {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            panic!("the child did not end");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn assert_lives(mut child: Child) {
    // A signal that was sent is delivered within this.
    std::thread::sleep(Duration::from_millis(200));
    let status = child.try_wait().unwrap();
    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(status, None);
}

// Break (bug): End Them ends nothing.
#[test]
fn a_child_named_with_its_start_time_ends() {
    let (mut child, start) = sleeper();
    assert_eq!(end_process(child.id(), start).unwrap(), Ended::Signalled);
    assert_eq!(ended(&mut child).signal(), Some(SIGTERM));
}

// Break (bug): a host killed by force leaves the programs that ignore its hang-up with nothing to end them.
#[test]
fn a_process_that_ignores_the_signal_is_signalled_and_lives() {
    let mut child = Command::new("sh").args(["-c", "trap '' TERM; echo ready; exec sleep 30"]).stdout(Stdio::piped()).spawn().unwrap();
    let mut ready = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut ready).unwrap();
    let start = os::process_start(child.id()).unwrap();
    assert_eq!(end_process(child.id(), start).unwrap(), Ended::Signalled);
    assert_lives(child);
}

// Break (bug): a stopped host never ends.
#[test]
fn a_stopped_process_ends() {
    let (mut child, start) = sleeper();
    assert!(Command::new("kill").args(["-STOP", &child.id().to_string()]).status().unwrap().success());
    assert_eq!(end_process(child.id(), start).unwrap(), Ended::Signalled);
    assert_eq!(ended(&mut child).signal(), Some(SIGTERM));
}

// Break (bug): a signal to a pid that is another process now, or to one nobody can tell about.
#[test]
fn another_process_and_one_that_cannot_be_told_get_no_signal() {
    let (child, start) = sleeper();
    assert_eq!(end_process(child.id(), start + 1).unwrap(), Ended::Gone);
    assert_eq!(os::end_process(child.id(), start, |_, _| Sameness::CannotTell).unwrap(), Ended::CannotTell);
    assert_lives(child);
}

#[test]
fn a_process_that_has_gone_is_gone() {
    let (mut child, start) = sleeper();
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(end_process(child.id(), start).unwrap(), Ended::Gone);
}

// Break (bug): pid 0 signals a whole group, 1 the system, the own pid this program.
#[test]
fn pids_that_are_never_a_host_are_refused() {
    for pid in [0, 1, std::process::id(), i32::MAX as u32 + 1, u32::MAX] {
        let error = end_process(pid, 1).expect_err("refused");
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{pid}");
    }
}

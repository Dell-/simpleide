//! A helper whose host speaks another protocol is not left running.
#![cfg(unix)]

mod host_common;
mod temp_home;

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use host_common::wait_dead;
use temp_home::temp_home_env;
use terminal::protocol::{Message, PROTOCOL, encode};
use terminal::{HostLink, LinkError};

/// A folder only its owner may enter: `HostLink::start` refuses any other as its runtime folder.
fn private_dir() -> tempfile::TempDir {
    tempfile::Builder::new().permissions(std::fs::Permissions::from_mode(0o700)).tempdir().unwrap()
}

/// Set in the helper's process: the runtime folder the stand-in host listens in.
const CHILD_RUNTIME: &str = "SIMPLE_IDE_TEST_CHILD_RUNTIME";

// Not a test of its own: without the variable it does nothing. With it, this binary is the helper of the test below:
// it listens under its own socket name, answers one `Hello` with another protocol and stays alive.
#[test]
fn a_child_process_of_this_test() {
    let Some(runtime) = std::env::var_os(CHILD_RUNTIME).map(PathBuf::from) else { return };
    let pid = std::process::id();
    let listener = UnixListener::bind(runtime.join(format!("terminal-host-{pid}-0"))).unwrap();
    let (mut stream, _) = listener.accept().unwrap();
    let mut hello = [0u8; 64];
    let _ = stream.read(&mut hello);
    let answer = Message::HostHello { protocol: PROTOCOL + 1, connection: u64::from(pid) };
    stream.write_all(&encode(&answer).unwrap()).unwrap();
    std::thread::sleep(Duration::from_secs(60));
}

// Bug: `start` returns `Refused` and leaves the detached helper (with its host) running until reboot. The stand-in is
// the helper's own process (this binary run again), since the link checks the pid of the host it reaches; it records
// its pid, answers another protocol and stays alive. Fails when it is still alive 5 s after `start` has returned.
#[test]
fn a_helper_whose_host_refuses_the_protocol_is_ended() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = private_dir();
    let pid_file = dir.path().join("pid");
    let helper = dir.path().join("helper");
    let script = format!(
        "#!/bin/sh\necho $$ > '{}'\nexec env {CHILD_RUNTIME}='{}' '{}' --exact a_child_process_of_this_test\n",
        pid_file.display(),
        runtime.path().display(),
        std::env::current_exe().unwrap().display(),
    );
    std::fs::write(&helper, script).unwrap();
    std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let verdict = HostLink::start(
        runtime.path(),
        || terminal::host::spawn(&helper, runtime.path(), &temp_home_env(runtime.path())),
        &|| Instant::now() < deadline,
    )
    .map(|_| ());
    assert_eq!(verdict, Err(LinkError::Refused { host_protocol: PROTOCOL + 1 }));
    let pid = std::fs::read_to_string(&pid_file).unwrap().trim().parse::<u32>().unwrap();
    assert!(wait_dead(pid, Duration::from_secs(5)), "the helper {pid} is still running after a refused start");
}

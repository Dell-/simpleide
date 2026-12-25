//! `HostLink::connect` and `HostLink::start`: errors are values, never hangs; the helper starts
//! detached - tested with a stand-in script. Linux (`/proc`).
#![cfg(unix)]

mod host_common;
mod temp_home;

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use host_common::wait_dead;
use temp_home::temp_home_env;
use terminal::protocol::{Message, PROTOCOL, ProtocolError, decode, encode};
use terminal::{HostLink, LinkError, StartFault};

const LIMIT: Duration = Duration::from_secs(10);

/// Script files are written and executed in this process: one at a time, so no other thread's fork holds the file
/// open for writing when it is executed ("text file busy").
static SCRIPTS: Mutex<()> = Mutex::new(());

/// Runs `call` on a thread; its verdict (the link is dropped there) or a timeout is what the test sees.
fn bounded(call: impl FnOnce() -> Result<HostLink, LinkError> + Send + 'static) -> Receiver<Result<(), LinkError>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _ = tx.send(call().map(|_| ()));
    });
    rx
}

/// A fake host: answers the first frame of its first connection with `answer` (if any) and closes.
fn fake_host(dir: &Path, answer: Option<Message>) -> (PathBuf, Receiver<Message>) {
    let path = dir.join("fake-host");
    let listener = UnixListener::bind(&path).unwrap();
    let (tx, first) = channel();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(LIMIT)).unwrap();
        let mut buf = Vec::new();
        loop {
            match decode(&buf) {
                Ok((message, _)) => {
                    let _ = tx.send(message);
                    break;
                }
                Err(ProtocolError::Truncated) => {}
                Err(_) => return,
            }
            let mut chunk = [0u8; 256];
            match stream.read(&mut chunk) {
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Ok(0) | Err(_) => return,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
        }
        if let Some(message) = answer {
            let _ = stream.write_all(&encode(&message).unwrap());
        }
    });
    (path, first)
}

// Bug: a host of another protocol hangs the window or is accepted. Fails when `connect` does not return an error
// naming the host's protocol within the limit, or when the client's `Hello` does not carry its own protocol.
#[test]
fn a_hello_refused_for_another_protocol_is_an_error_value_not_a_hang() {
    let dir = tempfile::tempdir().unwrap();
    let other = PROTOCOL + 1;
    let (path, first) = fake_host(dir.path(), Some(Message::HostHello { protocol: other, connection: 1 }));
    let verdict = bounded(move || HostLink::connect(&path, std::process::id(), Instant::now() + LIMIT));
    match verdict.recv_timeout(LIMIT) {
        Ok(Err(LinkError::Refused { host_protocol })) => assert_eq!(host_protocol, other),
        got => panic!("expected Refused, got {got:?}"),
    }
    match first.recv_timeout(LIMIT) {
        Ok(Message::Hello { protocol, .. }) => assert_eq!(protocol, PROTOCOL),
        got => panic!("the first frame was not a Hello: {got:?}"),
    }
}

// Bug: a host that closes without answering hangs the window (a read with no end). Fails on a hang or an `Ok`.
#[test]
fn a_host_that_closes_without_an_answer_is_an_error_value_not_a_hang() {
    let dir = tempfile::tempdir().unwrap();
    let (path, _first) = fake_host(dir.path(), None);
    let verdict = bounded(move || HostLink::connect(&path, std::process::id(), Instant::now() + LIMIT));
    match verdict.recv_timeout(LIMIT) {
        Ok(Err(LinkError::Io(_) | LinkError::Refused { .. })) => {}
        got => panic!("expected an error value, got {got:?}"),
    }
}

// Bug: `connect` to a socket nobody listens on panics or hangs.
#[test]
fn attaching_to_a_missing_socket_is_an_error_value() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("no-such-socket");
    let verdict = bounded(move || HostLink::connect(&path, std::process::id(), Instant::now() + LIMIT));
    assert!(matches!(verdict.recv_timeout(LIMIT), Ok(Err(LinkError::Io(_)))));
}

fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// A folder only its owner may enter: `HostLink::start` refuses any other as its runtime folder.
fn private_dir() -> tempfile::TempDir {
    tempfile::Builder::new().permissions(std::fs::Permissions::from_mode(0o700)).tempdir().unwrap()
}

// Bug: a missing helper hangs the first terminal, or is reported without a reason. Fails on a hang, an `Ok`, another
// fault, or an empty reason.
#[test]
fn a_helper_that_does_not_exist_is_a_start_error_with_a_reason() {
    let dir = private_dir();
    let (helper, runtime) = (dir.path().join("no-such-helper"), dir.path().to_path_buf());
    let env = temp_home_env(&runtime);
    let deadline = Instant::now() + LIMIT;
    let verdict = bounded(move || HostLink::start(&helper, &runtime, &env, &|| Instant::now() < deadline));
    match verdict.recv_timeout(LIMIT) {
        Ok(Err(LinkError::Start(StartFault::System(reason)))) => assert!(!reason.is_empty()),
        got => panic!("expected a start error, got {got:?}"),
    }
}

// Bug: a helper that ends at once (no host listening ever) leaves `start` waiting for a socket for ever.
#[test]
fn a_helper_that_exits_at_once_is_a_start_error_with_a_reason() {
    let _one = SCRIPTS.lock().unwrap_or_else(|e| e.into_inner());
    let dir = private_dir();
    let helper = script(dir.path(), "exits-at-once", "exit 3");
    let runtime = dir.path().to_path_buf();
    let env = temp_home_env(&runtime);
    let deadline = Instant::now() + LIMIT;
    let verdict = bounded(move || HostLink::start(&helper, &runtime, &env, &|| Instant::now() < deadline));
    match verdict.recv_timeout(LIMIT) {
        Ok(Err(LinkError::Start(StartFault::Ended { status }))) => assert!(status.contains('3'), "{status}"),
        got => panic!("expected a start error, got {got:?}"),
    }
}

/// Field 6 (the session id) of `/proc/<pid>/stat`; the name field may hold spaces, so it is cut after the last `)`.
fn session_of(pid: &str) -> u32 {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    let rest = stat.rsplit(')').next().unwrap();
    rest.split_whitespace().nth(3).unwrap().parse().unwrap()
}

fn kill(pid: u32) {
    let _ = std::process::Command::new("kill").args(["-KILL", &pid.to_string()]).status();
}

/// Kills the recorded pid when the test ends, also by a failed assertion.
struct Killer(u32);

impl Drop for Killer {
    fn drop(&mut self) {
        kill(self.0);
    }
}

// Bug: the helper dies with the window's terminal (same session) or holds the app's pipes (standard streams not on
// null). The stand-in records its own pid, session id and standard streams, then stays alive; the test ends it by
// that pid, and `start` (which never gets a host from it) then returns a start error.
#[test]
fn the_helper_starts_in_its_own_session_with_its_standard_streams_on_null() {
    let _one = SCRIPTS.lock().unwrap_or_else(|e| e.into_inner());
    let dir = private_dir();
    let record = dir.path().join("record");
    let body = format!(
        "sid=$(awk '{{print $6}}' /proc/$$/stat); i=$(readlink /proc/$$/fd/0); o=$(readlink /proc/$$/fd/1); \
         e=$(readlink /proc/$$/fd/2); {{ echo \"pid=$$\"; echo \"sid=$sid\"; echo \"in=$i\"; echo \"out=$o\"; \
         echo \"err=$e\"; }} > {tmp}; mv {tmp} {record}; exec sleep 60",
        tmp = dir.path().join("record.tmp").display(),
        record = record.display()
    );
    let helper = script(dir.path(), "stand-in", &body);
    let runtime = dir.path().to_path_buf();
    let env = temp_home_env(&runtime);
    let deadline = Instant::now() + LIMIT;
    let verdict = bounded(move || HostLink::start(&helper, &runtime, &env, &|| Instant::now() < deadline));
    let started = Instant::now();
    while !record.exists() {
        assert!(started.elapsed() < LIMIT, "the stand-in never ran (start returned {:?})", verdict.try_recv());
        std::thread::sleep(Duration::from_millis(20));
    }
    let text = std::fs::read_to_string(&record).unwrap();
    let field = |name: &str| text.lines().find_map(|l| l.strip_prefix(&format!("{name}="))).unwrap().to_string();
    let pid: u32 = field("pid").parse().unwrap();
    let _ends = Killer(pid);
    assert_eq!(field("sid"), pid.to_string(), "the helper leads its own session");
    assert_ne!(field("sid").parse::<u32>().unwrap(), session_of("self"), "not the caller's session");
    for stream in ["in", "out", "err"] {
        assert_eq!(field(stream), "/dev/null", "standard {stream}");
    }
    kill(pid);
    assert!(wait_dead(pid, Duration::from_secs(5)), "the stand-in {pid} is still alive");
    assert!(matches!(verdict.recv_timeout(LIMIT), Ok(Err(LinkError::Start(_)))), "start after the helper died");
}

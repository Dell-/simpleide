//! Another user on either end of a socket. Ignored: it needs `sudo -n -u nobody` and `nc`, so it is asked for by name.
#![cfg(unix)]

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use terminal::host::{self, HostConfig};
use terminal::protocol::{Message, PROTOCOL, Role, decode, encode};
use terminal::{HostLink, LinkError};

const LIMIT: Duration = Duration::from_secs(10);

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < LIMIT, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn set_mode(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

fn as_nobody(command: &str) -> Child {
    Command::new("sudo")
        .args(["-n", "-u", "nobody", "sh", "-c", command])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap()
}

/// What a host that expects the user `peer_uid` (`None`: its own) answers to a `Hello` of `nobody`.
fn answer_to_nobody(peer_uid: Option<u32>) -> Option<Message> {
    // Not the user's own temporary folder, which on macOS nobody else can reach.
    let runtime = tempfile::tempdir_in("/tmp").unwrap();
    set_mode(runtime.path(), 0o700);
    let mut config = HostConfig::new(runtime.path());
    config.peer_uid = peer_uid;
    let stop = config.stop.clone();
    let running = std::thread::spawn(move || host::run(config));
    let socket = || std::fs::read_dir(runtime.path()).unwrap().next().map(|entry| entry.unwrap().path());
    wait_until("the host's socket", || socket().is_some());
    let socket = socket().unwrap();
    // Opened to others only now: a host listens in no folder that they can enter.
    set_mode(&socket, 0o666);
    set_mode(runtime.path(), 0o755);
    let mut client = as_nobody(&format!("exec nc -U '{}'", socket.display()));
    let mut input = client.stdin.take().unwrap();
    input.write_all(&encode(&Message::Hello { protocol: PROTOCOL, role: Role::Inspect }).unwrap()).unwrap();
    let mut output = client.stdout.take().unwrap();
    let mut read = Vec::new();
    let mut chunk = [0u8; 256];
    let answer = loop {
        if let Ok((message, _)) = decode(&read) {
            break Some(message);
        }
        match output.read(&mut chunk).unwrap() {
            0 => break None,
            count => read.extend_from_slice(&chunk[..count]),
        }
    };
    stop.request();
    running.join().unwrap().unwrap();
    drop(input);
    client.wait().unwrap();
    answer
}

// Bug: a stranger taken for the host, or served by it.
#[test]
#[ignore = "needs sudo to run programs as nobody"]
fn another_user_is_neither_served_by_the_host_nor_taken_for_it() {
    let id = Command::new("id").args(["-u", "nobody"]).output().unwrap();
    let nobody: u32 = String::from_utf8(id.stdout).unwrap().trim().parse().unwrap();
    assert_eq!(answer_to_nobody(None), None);
    // The same client is served once its number is the one expected: the refusal above was for its user.
    assert!(matches!(answer_to_nobody(Some(nobody)), Some(Message::HostHello { .. })));

    let folder = tempfile::tempdir_in("/tmp").unwrap();
    set_mode(folder.path(), 0o777);
    let socket = folder.path().join("socket");
    let pid_file = folder.path().join("pid");
    let listener = as_nobody(&format!(
        "umask 0; echo $$ > '{}'; exec nc -l -U '{}'",
        pid_file.display(),
        socket.display()
    ));
    let pid = || std::fs::read_to_string(&pid_file).ok().and_then(|text| text.trim().parse::<u32>().ok());
    wait_until("the listener of nobody", || pid().is_some() && socket.exists());
    let link = HostLink::connect(&socket, pid().unwrap(), Instant::now() + LIMIT).map(|_| ());
    assert_eq!(link, Err(LinkError::Peer));
    let received = listener.wait_with_output().unwrap().stdout;
    assert!(received.is_empty(), "bytes were sent to another user: {received:?}");
}

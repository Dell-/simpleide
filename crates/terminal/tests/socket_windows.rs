//! The host's transport on a real Windows: a pair only of this process, no socket in a started program, and a
//! shutdown that frees whoever waits.
#![cfg(all(windows, feature = "test-support"))]

use std::io::{Read, Write};
use std::net::Shutdown;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use terminal::test_transport::{Listener, Stream, file_identity, is_self_or_gone};

#[path = "windows_common/access.rs"]
mod access;

const LIMIT: Duration = Duration::from_secs(10);
const SHORT: Duration = Duration::from_millis(300);
/// The socket a helper process connects to; without it the helper is a test that does nothing.
const STRANGER: &str = "TERMINAL_SOCKET_STRANGER";

/// A folder with the runtime folder's list, as a socket binds in no other; short, for the socket's path.
fn private_folder() -> PathBuf {
    static FOLDERS: AtomicU32 = AtomicU32::new(0);
    let home = std::env::temp_dir().join(format!("r{}", FOLDERS.fetch_add(1, Ordering::Relaxed)));
    access::private_folder(&home)
}

fn pair(folder: &Path) -> (Stream, Stream) {
    Stream::pair_in(folder).expect("a pair")
}

fn read_within(stream: &Stream) -> std::io::Result<usize> {
    stream.set_read_timeout(Some(LIMIT))?;
    (&mut &*stream).read(&mut [0; 16])
}

fn on_a_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (tell, told) = channel();
    std::thread::spawn(move || tell.send(work()));
    told
}

#[test]
fn a_pair_carries_bytes_both_ways_and_leaves_no_name_in_the_folder() {
    let folder = private_folder();
    let (mut one, mut other) = pair(&folder);
    let mut read = [0; 3];

    one.write_all(b"out").unwrap();
    other.read_exact(&mut read).unwrap();
    assert_eq!(&read, b"out");
    other.write_all(b"ack").unwrap();
    one.read_exact(&mut read).unwrap();
    assert_eq!(&read, b"ack");
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
}

#[test]
fn helper_connects_first_and_waits() {
    let Some(path) = std::env::var_os(STRANGER).map(PathBuf::from) else {
        return;
    };
    let _held = Stream::connect(&path).expect("the stranger connects");
    std::fs::write(path.with_extension("there"), "").unwrap();
    std::thread::sleep(LIMIT);
}

// Bug: another process that connects first is taken for the other end of the pair.
#[test]
fn a_stranger_that_connects_first_gets_no_pair() {
    let folder = private_folder();
    let mut stranger: Option<Child> = None;

    let paired = Stream::pair_in_after(&folder, |path| {
        let helper = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "helper_connects_first_and_waits", "--test-threads=1"])
            .env(STRANGER, path)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        stranger = Some(helper);
        let there = path.with_extension("there");
        while !there.exists() {
            std::thread::sleep(Duration::from_millis(10));
        }
        std::fs::remove_file(there).unwrap();
    });

    let mut stranger = stranger.expect("the stranger was started");
    stranger.kill().unwrap();
    stranger.wait().unwrap();
    assert!(paired.is_err());
}

// Bug: a program started by the window holds a connection, so the other end never sees it close.
#[test]
fn a_program_started_beside_200_connections_holds_none_of_them() {
    let folder = private_folder();
    let path = folder.join("s");
    let listener = Listener::bind(&path).unwrap();
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let starting = {
        let stop = stop.clone();
        std::thread::spawn(move || {
            let mut started = Vec::new();
            while !stop.load(Ordering::Relaxed) && started.len() < 100 {
                let waits = Command::new("cmd.exe")
                    .args(["/d", "/c", "pause"])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .spawn()
                    .unwrap();
                started.push(waits);
                std::thread::sleep(Duration::from_millis(2));
            }
            started
        })
    };
    let kept: Vec<(bool, Stream)> = (0..200)
        .map(|turn| {
            let client = Stream::connect(&path).unwrap();
            let accepted = listener.accept().unwrap();
            // Each side is closed in turn; the other is looked at once the programs have started.
            if turn % 2 == 0 { (true, accepted) } else { (false, client) }
        })
        .collect();
    stop.store(true, Ordering::Relaxed);
    let mut started = starting.join().unwrap();

    let held: Vec<bool> =
        kept.iter().filter(|(_, other)| !matches!(read_within(other), Ok(0))).map(|(client, _)| *client).take(1).collect();

    for child in &mut started {
        child.kill().unwrap();
        child.wait().unwrap();
    }
    assert!(!started.is_empty());
    assert_eq!(held, Vec::<bool>::new(), "a started program holds an end (true: a client's)");
}

#[test]
fn a_shutdown_through_a_clone_frees_a_blocked_read() {
    let folder = private_folder();
    let (ours, _theirs) = pair(&folder);
    let reading = ours.try_clone().unwrap();
    let read = on_a_thread(move || matches!((&mut &reading).read(&mut [0; 16]), Ok(0) | Err(_)));
    assert!(read.recv_timeout(SHORT).is_err(), "nothing to read yet");

    ours.shutdown(Shutdown::Both).unwrap();

    assert!(read.recv_timeout(LIMIT).expect("the read ends"));
}

#[test]
fn a_shutdown_through_a_clone_frees_a_blocked_write() {
    let folder = private_folder();
    let (ours, _theirs) = pair(&folder);
    let writing = ours.try_clone().unwrap();
    let written = on_a_thread(move || while (&mut &writing).write(&[0; 65536]).is_ok_and(|n| n > 0) {});
    assert!(written.recv_timeout(SHORT).is_err(), "nobody reads, so the writer waits");

    ours.shutdown(Shutdown::Both).unwrap();

    written.recv_timeout(LIMIT).expect("the write ends");
}

// Bug: bytes of a former window reach the shell through a read that started after it was put out.
#[test]
fn a_read_after_the_shutdown_gets_none_of_the_peers_bytes() {
    let folder = private_folder();
    let (ours, theirs) = pair(&folder);
    (&mut &theirs).write_all(b"before").unwrap();

    ours.shutdown(Shutdown::Both).unwrap();
    let _ = (&mut &theirs).write_all(b"after");

    assert!(matches!(read_within(&ours), Ok(0) | Err(_)));
}

#[test]
fn the_wait_for_a_client_gives_one_and_ends_when_the_stop_closes() {
    let folder = private_folder();
    let path = folder.join("s");
    let listener = Listener::bind(&path).unwrap();
    listener.set_nonblocking(true).unwrap();
    let (stopped, stop) = pair(&folder);
    let _client = Stream::connect(&path).unwrap();
    assert!(listener.wait_for_client(&stopped).unwrap());
    listener.accept().unwrap();
    let waited = on_a_thread(move || listener.wait_for_client(&stopped).unwrap());
    assert!(waited.recv_timeout(SHORT).is_err(), "nothing to answer yet");

    drop(stop);

    assert!(!waited.recv_timeout(LIMIT).expect("the wait ends"));
}

#[test]
fn a_peer_is_closed_once_it_has_shut_its_sending_side_and_not_before() {
    let folder = private_folder();
    let (ours, theirs) = pair(&folder);
    assert!(!ours.peer_closed());
    (&mut &theirs).write_all(b"unread").unwrap();
    assert!(!ours.peer_closed());
    theirs.shutdown(Shutdown::Write).unwrap();
    assert!(ours.peer_closed(), "shut with bytes unread");
    let (ours, theirs) = pair(&folder);
    drop(theirs);
    assert!(ours.peer_closed(), "closed");
}

// Bug: a host that ends removes the name of a newer socket, as no two files can be told apart.
#[test]
fn a_socket_bound_again_under_the_same_name_is_another_file() {
    let path = private_folder().join("s");
    let first = Listener::bind(&path).unwrap();
    let bound = file_identity(&path);

    assert!(bound.is_some());
    assert_eq!(file_identity(&path), bound);

    drop(first);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(file_identity(&path), None, "no file");
    let _second = Listener::bind(&path).unwrap();
    assert_ne!(file_identity(&path), bound);
}

// Bug: a dead host's socket stays for good; or one of a host that may still live is removed.
#[test]
fn only_this_process_and_an_ended_one_are_self_or_gone() {
    let mut waits = Command::new("cmd.exe");
    waits.args(["/d", "/c", "pause"]).stdin(Stdio::piped()).stdout(Stdio::null());
    let mut child = waits.spawn().unwrap();

    assert!(is_self_or_gone(std::process::id()), "this process");
    assert!(!is_self_or_gone(child.id()), "a running one");
    // The system's own process: it answers "access denied", which says nothing.
    assert!(!is_self_or_gone(4), "one that cannot be asked");

    child.kill().unwrap();
    child.wait().unwrap();
    // `child` still holds its handle, so the number is not another's.
    assert!(is_self_or_gone(child.id()), "an ended one");
}

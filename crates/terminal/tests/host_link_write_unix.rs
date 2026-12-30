//! The bound on a write to a host that does not read. The host here is the test itself: it greets the link and
//! then reads only when the test does.
#![cfg(unix)]

mod temp_home;

use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use temp_home::temp_home_env;
use terminal::protocol::{MAX_FRAME, Message, PROTOCOL, encode};
use terminal::{HostLink, Palette, Rgb, Session, SessionConfig, Size, StartError};

const LIMIT: Duration = Duration::from_secs(10);
/// Below this a write has returned in time: several times the link's own limit, and no frozen window.
const BOUND: Duration = Duration::from_secs(2);

struct Greeted {
    link: Arc<HostLink>,
    /// The host's side of the control connection, its `Hello` read.
    host: UnixStream,
    _listener: UnixListener,
    dir: tempfile::TempDir,
}

fn greeted() -> Greeted {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("host");
    let listener = UnixListener::bind(&path).unwrap();
    let accepting = listener.try_clone().unwrap();
    let greeting = std::thread::spawn(move || {
        let (mut stream, _) = accepting.accept().unwrap();
        let mut length = [0; 4];
        stream.read_exact(&mut length).unwrap();
        stream.read_exact(&mut vec![0; u32::from_le_bytes(length) as usize]).unwrap();
        let hello = Message::HostHello { protocol: PROTOCOL, connection: 1 };
        stream.write_all(&encode(&hello).unwrap()).unwrap();
        stream
    });
    let link = HostLink::connect(&path, std::process::id(), Instant::now() + LIMIT).expect("a link");
    Greeted { link: Arc::new(link), host: greeting.join().unwrap(), _listener: listener, dir }
}

fn wait_lost(link: &HostLink) {
    let started = Instant::now();
    while !link.is_lost() {
        assert!(started.elapsed() < LIMIT, "the link is not lost");
        std::thread::sleep(Duration::from_millis(10));
    }
}

// Bug caught: a window that stands still for ever at the close of a terminal of a hung host.
#[test]
fn a_write_to_a_host_that_reads_nothing_returns_and_loses_the_link() {
    let stuck = greeted();
    let writer = stuck.link.clone();
    let watch = stuck.link.watch();
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        // Far more than the buffers of a socket hold; the write that waits is the slow one.
        for _ in 0..100_000 {
            let started = Instant::now();
            writer.end(7);
            if started.elapsed() > Duration::from_millis(100) {
                let _ = tx.send((started.elapsed(), writer.is_lost()));
                return;
            }
        }
    });
    let (waited, lost) = rx.recv_timeout(LIMIT).expect("the write that waits returns");
    assert!(waited < BOUND, "{waited:?}");
    // Else the next terminal still asks this link, and does not start.
    assert!(lost, "the link is not lost at once");
    assert!(!stuck.link.is_taken());
    // Its own shutdown of the connection must not read as the host's.
    assert!(watch.host_hangs(Instant::now()), "a host that reads nothing does not read as hung");
    let started = Instant::now();
    stuck.link.end(7);
    assert!(started.elapsed() < Duration::from_millis(100), "{:?} on a lost link", started.elapsed());
}

// Bug caught: a start that hangs on a hung host, or one that leaves a half-written frame on a link in use.
#[test]
fn an_open_that_cannot_be_written_fails_in_time_and_loses_the_link() {
    let stuck = greeted();
    let grey = Rgb(0x80, 0x80, 0x80);
    let mut env = temp_home_env(stuck.dir.path());
    // One frame larger than the buffers of a socket.
    env.push(("BIG".into(), "x".repeat(MAX_FRAME / 2)));
    let config = SessionConfig {
        shell: "/bin/sh".into(),
        folder: stuck.dir.path().into(),
        size: Size { cols: 80, lines: 24, cell_width: 8, cell_height: 17 },
        palette: Palette { ansi: [grey; 16], foreground: grey, background: grey },
        host: Some(stuck.link.clone()),
        env,
        deadline: None,
    };
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let started = Instant::now();
        let verdict = Session::start(config, |_| {}).map(|_| ());
        let _ = tx.send((verdict, started.elapsed()));
    });
    let (verdict, took) = rx.recv_timeout(LIMIT).expect("the open returns");
    let timed_out = matches!(verdict, Err(StartError::Host { kind: ErrorKind::TimedOut }));
    assert!(timed_out, "{verdict:?}");
    assert!(took < BOUND, "{took:?}");
    wait_lost(&stuck.link);
}

// Bug caught: a limit that ends the shells of a host that is only slow.
#[test]
fn a_host_that_reads_after_a_pause_keeps_the_link() {
    const WRITES: usize = 2000;
    let slow = greeted();
    let expected = WRITES * encode(&Message::End { session: 7 }).unwrap().len();
    let mut host = slow.host;
    let reading = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        host.set_read_timeout(Some(LIMIT)).unwrap();
        let mut received = vec![0; expected];
        host.read_exact(&mut received).map(|()| host)
    });
    let started = Instant::now();
    (0..WRITES).for_each(|_| slow.link.end(7));
    assert!(started.elapsed() >= Duration::from_millis(100), "the writes never waited for the host");
    let _host = reading.join().unwrap().expect("every frame arrives");
    assert!(!slow.link.is_lost());
}

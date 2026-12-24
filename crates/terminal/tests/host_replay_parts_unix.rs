//! The replay against a stand-in host (this process listening under the host's name): the parts at their sizes,
//! what `Attached` says, an `Exited` that comes before the session is made, and a part that never ends. Linux.
#![cfg(target_os = "linux")]

mod host_common;
mod temp_home;

use std::io::{self, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use host_common::owner::wait_until;
use host_common::replay::{palette, rows, shows, wait_shows};
use host_common::{LIMIT, size};
use terminal::protocol::{Message, PROTOCOL, Part, Role, SessionInfo, decode, encode};
use terminal::{HostLink, Session, SessionEvent, Size};

/// The bound of an attach that must succeed, and of one that must give up.
const AMPLE: Duration = Duration::from_secs(30);
const SHORT: Duration = Duration::from_secs(3);
const OWNER: u64 = 5;

struct StandIn {
    listener: UnixListener,
    control: UnixStream,
    link: Arc<HostLink>,
    _runtime: tempfile::TempDir,
}

/// The next message; `None` once the peer closed. Panics after `LIMIT`.
fn next(stream: &mut UnixStream) -> Option<Message> {
    stream.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
    let started = Instant::now();
    let mut bytes = Vec::new();
    loop {
        if let Ok((message, _)) = decode(&bytes) {
            return Some(message);
        }
        let mut byte = [0];
        match stream.read(&mut byte) {
            Ok(0) => return None,
            Ok(_) => bytes.push(byte[0]),
            Err(_) => assert!(started.elapsed() < LIMIT, "no message from the client"),
        }
    }
}

fn send(stream: &mut UnixStream, message: &Message) {
    stream.write_all(&encode(message).unwrap()).unwrap();
}

fn accept(listener: &UnixListener, what: &str) -> UnixStream {
    let mut accepted = None;
    wait_until(what, || {
        accepted = listener.accept().ok();
        accepted.is_some()
    });
    let stream = accepted.unwrap().0;
    stream.set_nonblocking(false).unwrap();
    stream.set_write_timeout(Some(LIMIT)).unwrap();
    stream
}

impl StandIn {
    /// A host with the sessions `ids` (shell pid 4000 + id) that a window has adopted.
    fn adopted(ids: &[u32]) -> StandIn {
        let runtime = tempfile::Builder::new().permissions(std::fs::Permissions::from_mode(0o700)).tempdir().unwrap();
        let name = format!("terminal-host-{}-0", std::process::id());
        let listener = UnixListener::bind(runtime.path().join(&name)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let folder = runtime.path().to_path_buf();
        let adopting = std::thread::spawn(move || {
            HostLink::adopt(&folder, &name, std::process::id(), Instant::now() + LIMIT).expect("adopt")
        });
        let mut control = accept(&listener, "adopt to connect");
        assert_eq!(next(&mut control), Some(Message::Hello { protocol: PROTOCOL, role: Role::Attach }));
        send(&mut control, &Message::HostHello { protocol: PROTOCOL, connection: OWNER });
        let list: Vec<SessionInfo> = ids
            .iter()
            .map(|&id| SessionInfo { id, folder: b"/".to_vec(), shell_pid: 4000 + id, log_cut: false })
            .collect();
        assert_eq!(next(&mut control), Some(Message::AskSessions));
        send(&mut control, &Message::Sessions(list.clone()));
        assert_eq!(next(&mut control), Some(Message::Take));
        send(&mut control, &Message::Sessions(list));
        let (link, _) = adopting.join().unwrap();
        StandIn { listener, control, link, _runtime: runtime }
    }

    /// Calls `Session::attach` on a thread of its own, which the stand-in serves meanwhile.
    fn attaching(&self, session: u32, limit: Duration) -> Receiver<(io::Result<Session>, Receiver<SessionEvent>)> {
        let link = self.link.clone();
        let (done, result) = channel();
        std::thread::spawn(move || {
            let (tell, events) = channel();
            let attached = Session::attach(&link, session, palette(), Instant::now() + limit, move |event| {
                let _ = tell.send(event);
            });
            let _ = done.send((attached, events));
        });
        result
    }

    /// The data connection the client makes for `session`.
    fn data(&self, session: u32) -> UnixStream {
        let mut data = accept(&self.listener, "a data connection of the attach");
        assert_eq!(next(&mut data), Some(Message::Data { session, owner: OWNER }));
        data
    }
}

/// `Attached` with a part for each of `parts`: (columns, rows, the announced length).
fn attached(session: u32, log_cut: bool, size: Size, parts: &[(u16, u16, usize)]) -> Message {
    let parts = parts.iter().map(|&(cols, rows, length)| Part { cols, rows, length: length as u32 }).collect();
    Message::Attached { session, log_cut, size, parts }
}

fn result(of: Receiver<(io::Result<Session>, Receiver<SessionEvent>)>) -> (Session, Receiver<SessionEvent>) {
    let (session, events) = of.recv_timeout(AMPLE).expect("attach returns");
    (session.expect("the session is attached"), events)
}

// Bug: every part is parsed at one size (the terminal's, or the first part's); or each part has a parser of its own,
// so a sequence across two parts is printed as text; or the emulator stays at the last part's size.
#[test]
fn each_part_is_handled_at_its_size_by_one_parser_and_the_terminal_ends_at_the_attached_size() {
    let host = StandIn::adopted(&[1]);
    let attaching = host.attaching(1, AMPLE);
    let mut data = host.data(1);
    // The last column of a 10 wide terminal, then half of a cursor address; its end and the last column of 30.
    let (first, second) = (b"\x1b[1;99HR\x1b[2;", b"99HS");
    let parts = [(10, 5, first.len()), (30, 8, second.len())];
    send(&mut data, &attached(1, false, size(40, 8), &parts));
    data.write_all(first).unwrap();
    data.write_all(second).unwrap();
    let (session, _events) = result(attaching);
    assert_eq!((session.frame().cols, session.frame().lines), (40, 8));
    let screen = rows(&session);
    assert_eq!(screen[0], format!("{}R", " ".repeat(9)));
    assert_eq!(screen[1], format!("{}S", " ".repeat(29)));
    host.control.shutdown(std::net::Shutdown::Both).unwrap();
}

// Bug: the window makes up what only the host knows: a terminal entry without its shell's pid after a restart, no
// "earlier output was not kept", or a size taken from a part.
#[test]
fn an_attached_session_has_the_hosts_pid_cut_flag_and_size() {
    let host = StandIn::adopted(&[7]);
    let attaching = host.attaching(7, AMPLE);
    let mut data = host.data(7);
    let hosts = Size { cols: 100, lines: 30, cell_width: 9, cell_height: 20 };
    send(&mut data, &attached(7, true, hosts, &[(80, 24, 0)]));
    let (session, _events) = result(attaching);
    assert_eq!(session.shell_pid(), Some(4007));
    assert!(session.log_cut());
    assert_eq!(session.size(), hosts);
}

/// The replayed text is on the screen, then exactly one `Exited`.
fn ends_once_after(session: &Session, events: &Receiver<SessionEvent>, text: &str) {
    wait_shows(session, text);
    wait_until("Exited", || events.recv_timeout(Duration::from_millis(50)) == Ok(SessionEvent::Exited));
    assert!(shows(session, text), "the end was reported before the replayed output: {:?}", rows(session));
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(500) {
        assert_ne!(events.recv_timeout(Duration::from_millis(50)), Ok(SessionEvent::Exited), "a second Exited");
    }
}

// Bug: an `Exited` read for a listed session before `attach` has made it is dropped (no `Session` holds its signal):
// the tab never learns that its shell has ended.
#[test]
fn an_exit_the_link_reads_before_the_attach_reaches_the_session() {
    let mut host = StandIn::adopted(&[1]);
    send(&mut host.control, &Message::Exited { session: 1, status: 0 });
    // Nothing public tells that the link has read it; either order must work.
    std::thread::sleep(Duration::from_millis(500));
    let attaching = host.attaching(1, AMPLE);
    let mut data = host.data(1);
    send(&mut data, &attached(1, false, size(80, 24), &[(80, 24, 11)]));
    data.write_all(b"final-words").unwrap();
    let (session, events) = result(attaching);
    ends_once_after(&session, &events, "final-words");
}

// Bug: the same while the parts are still read; or the end cuts the reading of the parts short.
#[test]
fn an_exit_that_arrives_between_the_parts_bytes_reaches_the_session() {
    let mut host = StandIn::adopted(&[1]);
    let attaching = host.attaching(1, AMPLE);
    let mut data = host.data(1);
    send(&mut data, &attached(1, false, size(80, 24), &[(80, 24, 11)]));
    data.write_all(b"final-").unwrap();
    send(&mut host.control, &Message::Exited { session: 1, status: 0 });
    std::thread::sleep(Duration::from_millis(500));
    data.write_all(b"words").unwrap();
    let (session, events) = result(attaching);
    ends_once_after(&session, &events, "final-words");
}

// Bug: no deadline on the parts, or a timeout per read that a slow sender renews for ever: a new window stands still
// behind one terminal; or the failure closes the whole link and every terminal is lost.
#[test]
fn a_part_that_never_ends_fails_its_attach_alone_at_the_deadline() {
    let mut host = StandIn::adopted(&[1, 2]);
    let started = Instant::now();
    let attaching = host.attaching(1, SHORT);
    let mut data = host.data(1);
    send(&mut data, &attached(1, false, size(80, 24), &[(80, 24, 1 << 20)]));
    data.write_all(&vec![b'x'; 1 << 19]).unwrap();
    // The rest trickles; `true` once the client has closed the connection.
    let trickling = std::thread::spawn(move || {
        let since = Instant::now();
        while since.elapsed() < LIMIT {
            if data.write_all(b"x").is_err() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    });
    let (attempt, _) = attaching.recv_timeout(LIMIT + LIMIT).expect("attach returns at its deadline");
    assert!(attempt.is_err(), "half a part was taken for the whole");
    assert!(started.elapsed() < SHORT * 4, "took {:?}", started.elapsed());
    assert!(trickling.join().unwrap(), "the failed attach left its data connection open");
    assert!(!host.link.is_lost(), "the link went with one attach");

    let attaching = host.attaching(2, AMPLE);
    let mut data = host.data(2);
    send(&mut data, &attached(2, false, size(80, 24), &[(80, 24, 11)]));
    data.write_all(b"other-lives").unwrap();
    let (session, _events) = result(attaching);
    data.write_all(b" on").unwrap();
    wait_shows(&session, "other-lives on");
    // The failed attach ended no shell: that is the caller's to do.
    host.control.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
    let mut byte = [0];
    assert!(host.control.read(&mut byte).is_err(), "the link sent something for the failed attach");

    // The link still knows the shell, and what it reads about it meanwhile.
    send(&mut host.control, &Message::Exited { session: 1, status: 0 });
    std::thread::sleep(Duration::from_millis(500));
    let attaching = host.attaching(1, AMPLE);
    let mut data = host.data(1);
    send(&mut data, &attached(1, false, size(80, 24), &[(80, 24, 11)]));
    data.write_all(b"second-time").unwrap();
    let (session, events) = result(attaching);
    assert_eq!(session.shell_pid(), Some(4001));
    ends_once_after(&session, &events, "second-time");
}

// Bug: an update left open in one part is held over the size change and handled at the next part's size.
#[test]
fn an_update_left_open_in_a_part_is_handled_at_that_parts_size() {
    let host = StandIn::adopted(&[1]);
    let attaching = host.attaching(1, AMPLE);
    let mut data = host.data(1);
    let (first, second) = (b"\x1b[?2026h\x1b[1;99HR", b"\x1b[2;99HS");
    let parts = [(10, 5, first.len()), (30, 8, second.len())];
    send(&mut data, &attached(1, false, size(40, 8), &parts));
    data.write_all(first).unwrap();
    data.write_all(second).unwrap();
    let (session, _events) = result(attaching);
    let screen = rows(&session);
    assert_eq!(screen[0], format!("{}R", " ".repeat(9)));
    assert_eq!(screen[1], format!("{}S", " ".repeat(29)));
}

/// A whole part of 2 MB that asks for billions of characters: `begin`, one character, then "repeat it" over and over.
fn costly_part_fails_at_the_deadline(begin: &[u8]) {
    let host = StandIn::adopted(&[1, 2]);
    let mut part = begin.to_vec();
    part.push(b'x');
    while part.len() < 2 << 20 {
        part.extend_from_slice(b"\x1b[65535b");
    }
    // Long enough to read the whole part, so that the deadline passes while it is handled.
    let attaching = host.attaching(1, SHORT);
    let mut data = host.data(1);
    send(&mut data, &attached(1, false, size(80, 24), &[(80, 24, part.len())]));
    // An error means the client has given up.
    std::thread::spawn(move || data.write_all(&part));
    let (attempt, _) = attaching.recv_timeout(LIMIT).expect("attach returns at its deadline");
    assert_eq!(attempt.err().map(|error| error.kind()), Some(io::ErrorKind::TimedOut));

    let attaching = host.attaching(2, AMPLE);
    let mut data = host.data(2);
    send(&mut data, &attached(2, false, size(80, 24), &[(80, 24, 11)]));
    data.write_all(b"other-lives").unwrap();
    let (session, _events) = result(attaching);
    wait_shows(&session, "other-lives");
}

// Bug: the deadline is looked at only between reads, so what a program printed decides how long the call takes.
#[test]
fn a_part_that_takes_long_to_handle_fails_at_the_deadline() {
    costly_part_fails_at_the_deadline(b"");
}

// Bug: the same inside a synchronized update, which the parser collects and then handles in one call.
#[test]
fn a_synchronized_update_that_takes_long_to_handle_fails_at_the_deadline() {
    costly_part_fails_at_the_deadline(b"\x1b[?2026h");
}

//! `HostLink::adopt`. A stand-in host (this process listening under the host's name) holds
//! each answer until the test says so; the ids after an adopt are checked against the real host.
#![cfg(unix)]

mod host_common;
mod temp_home;

use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use host_common::owner::*;
use host_common::{Control, Host, LIMIT};
use temp_home::temp_home_env;
use terminal::protocol::{Message, PROTOCOL, Role, SessionInfo, decode, encode};
use terminal::{HostLink, LinkError, Palette, Rgb, Session, SessionConfig, Size};

/// The bound given to `adopt`, and how long past it the test looks.
const BOUND: Duration = Duration::from_secs(2);
const MARGIN: Duration = Duration::from_secs(1);

/// The host's side of one connection, driven by the test.
struct StandIn {
    stream: UnixStream,
    bytes: Vec<u8>,
}

impl StandIn {
    /// The next message; `None` once the client closed. Panics after `LIMIT`.
    fn next(&mut self) -> Option<Message> {
        let started = Instant::now();
        loop {
            if let Ok((message, used)) = decode(&self.bytes) {
                self.bytes.drain(..used);
                return Some(message);
            }
            let mut chunk = [0u8; 4096];
            match self.stream.read(&mut chunk) {
                Ok(0) => return None,
                Ok(count) => self.bytes.extend_from_slice(&chunk[..count]),
                Err(_) => assert!(started.elapsed() < LIMIT, "no message from the client"),
            }
        }
    }

    fn send(&mut self, message: &Message) {
        std::io::Write::write_all(&mut self.stream, &encode(message).unwrap()).unwrap();
    }

    /// The client has neither sent anything nor closed for `for_`.
    fn stays_open_and_silent(&mut self, for_: Duration) {
        let started = Instant::now();
        while started.elapsed() < for_ {
            let mut chunk = [0u8; 64];
            match self.stream.read(&mut chunk) {
                Ok(0) => panic!("the client closed the connection"),
                Ok(_) => panic!("the client sent more"),
                Err(_) => {}
            }
        }
    }
}

type Adopted = Result<Vec<SessionInfo>, LinkError>;

/// Listens as a host of this process and runs `adopt` against it on its own thread; answers the `Hello`.
fn adopting() -> (StandIn, Receiver<Adopted>, tempfile::TempDir, Instant) {
    let runtime = tempfile::Builder::new().permissions(std::fs::Permissions::from_mode(0o700)).tempdir().unwrap();
    let name = format!("terminal-host-{}-0", std::process::id());
    let listener = UnixListener::bind(runtime.path().join(&name)).unwrap();
    let folder = runtime.path().to_path_buf();
    let (tell, result) = channel();
    let started = Instant::now();
    std::thread::spawn(move || {
        let adopted = HostLink::adopt(&folder, &name, std::process::id(), Instant::now() + BOUND, &|| true);
        // The link is kept until the test ends: its drop would close the connection.
        match adopted {
            Ok((link, list)) => {
                let _ = tell.send(Ok(list));
                std::thread::sleep(LIMIT);
                drop(link);
            }
            Err(error) => drop(tell.send(Err(error))),
        }
    });
    listener.set_nonblocking(true).unwrap();
    let mut accepted = None;
    wait_until("adopt to connect", || {
        accepted = listener.accept().ok();
        accepted.is_some()
    });
    let stream = accepted.unwrap().0;
    stream.set_nonblocking(false).unwrap();
    stream.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
    let mut host = StandIn { stream, bytes: Vec::new() };
    assert_eq!(host.next(), Some(Message::Hello { protocol: PROTOCOL, role: Role::Attach }));
    host.send(&Message::HostHello { protocol: PROTOCOL, connection: 5 });
    (host, result, runtime, started)
}

fn listed(id: u32) -> SessionInfo {
    SessionInfo { id, folder: b"/".to_vec(), shell_pid: 1000 + id, log_cut: false }
}

// Bug: a window takes the shells of a host it could not talk to (`Take` sent without an answered `AskSessions`), or
// waits for ever for it.
#[test]
fn a_host_that_never_answers_gets_no_take_and_adopt_returns_at_its_deadline() {
    let (mut host, result, _runtime, started) = adopting();
    assert_eq!(host.next(), Some(Message::AskSessions));
    let adopted = result.recv_timeout(BOUND + MARGIN * 5).expect("adopt returns at its deadline");
    assert!(adopted.is_err(), "{adopted:?}");
    assert_ne!(adopted, Err(LinkError::Gone), "a host that hangs is taken for gone");
    assert!(started.elapsed() < BOUND + MARGIN * 5);
    assert_eq!(host.next(), None, "something was sent after the deadline");
}

// Bug: a deadline that fires after `Take` closes the owner's connection of a host that has obeyed, and every shell
// ends with both windows alive; and the first list returned instead of the one that answers `Take`.
#[test]
fn an_answer_to_take_after_the_deadline_is_waited_for_and_its_list_returned() {
    let (mut host, result, _runtime, _started) = adopting();
    assert_eq!(host.next(), Some(Message::AskSessions));
    host.send(&Message::Sessions(vec![listed(1), listed(2)]));
    assert_eq!(host.next(), Some(Message::Take));
    host.stays_open_and_silent(BOUND + MARGIN);
    assert!(result.try_recv().is_err(), "adopt returned before the host answered Take");
    host.send(&Message::Sessions(vec![listed(2)]));
    let adopted = result.recv_timeout(LIMIT).expect("adopt returns with the answer");
    assert_eq!(adopted, Ok(vec![listed(2)]));
}

// Bug: a window that waits for the shells of a host that ended, or says nothing true of them.
#[test]
fn a_host_that_is_not_there_is_gone() {
    let runtime = tempfile::Builder::new().permissions(std::fs::Permissions::from_mode(0o700)).tempdir().unwrap();
    let name = format!("terminal-host-{}-0", std::process::id());
    let adopt = || {
        let deadline = Instant::now() + BOUND;
        HostLink::adopt(runtime.path(), &name, std::process::id(), deadline, &|| true).map(|(_, list)| list)
    };
    assert_eq!(adopt(), Err(LinkError::Gone), "no socket");
    // `bind` also listens: under its real name the socket appears only when nobody listens any more.
    let before = runtime.path().join("bound");
    drop(UnixListener::bind(&before).unwrap());
    std::fs::rename(before, runtime.path().join(&name)).unwrap();
    assert_eq!(adopt(), Err(LinkError::Gone), "nobody listens");
}

// Bug: as above, for a host that ends while it is being taken.
#[test]
fn a_connection_that_ends_before_or_after_take_says_the_host_is_gone() {
    for take_written in [false, true] {
        let (mut host, result, _runtime, _started) = adopting();
        assert_eq!(host.next(), Some(Message::AskSessions));
        if take_written {
            host.send(&Message::Sessions(vec![listed(1)]));
            assert_eq!(host.next(), Some(Message::Take));
        }
        drop(host);
        let adopted = result.recv_timeout(LIMIT).expect("adopt returns at the connection's end");
        assert_eq!(adopted, Err(LinkError::Gone), "Take written: {take_written}");
    }
}

// Bug: the adopted link counts its sessions from 1 again, so New Terminal after a restart sends a number in use and
// fails.
#[test]
fn a_new_session_on_an_adopted_link_starts_and_has_a_number_of_its_own() {
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    for session in 1..=3 {
        owner.start_sh(&host, session, &folder);
    }
    let (link, list) =
        HostLink::adopt(host.runtime.path(), &socket_name(&host), std::process::id(), Instant::now() + LIMIT, &|| true)
            .expect("the running host is adopted");
    assert_eq!(ids(&list), [1, 2, 3]);
    let grey = Rgb(0x80, 0x80, 0x80);
    let config = SessionConfig {
        shell: "/bin/sh".into(),
        folder: folder.path().into(),
        size: Size { cols: 80, lines: 24, cell_width: 8, cell_height: 17 },
        palette: Palette { ansi: [grey; 16], foreground: grey, background: Rgb(0, 0, 0) },
        host: Some(link.clone()),
        env: temp_home_env(folder.path()),
        deadline: None,
    };
    let _session = Session::start(config, |_| {}).expect("a new terminal after the adopt");
    let mut visitor = Control::open(&host, Role::Inspect);
    let after = ids(&visitor.sessions());
    assert_eq!(after.len(), 4, "{after:?}");
    assert!(after[3] > 3);
}

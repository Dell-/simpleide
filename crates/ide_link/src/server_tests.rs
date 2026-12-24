//! What a client of the finished link cannot see or not in time: the address, and a connection that is slow or late.

use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, channel};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::{Link, Reserved};
use crate::server::{Event, PATIENCE, serve};

const TOKEN: &str = "t";

/// One connection of a server that is `stopped` or not, and the events nobody reads.
fn serving(stopped: bool) -> (TcpStream, JoinHandle<()>, Receiver<Event>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (stream, _) = listener.accept().unwrap();
    let (events, received) = channel();
    let served = thread::spawn(move || {
        let _ = serve(0, stream, TOKEN, &events, &(Arc::new(|_| {}) as _), &AtomicBool::new(stopped));
    });
    (client, served, received)
}

fn ends_within(served: &JoinHandle<()>, limit: Duration) -> bool {
    let started = Instant::now();
    while !served.is_finished() && started.elapsed() < limit {
        thread::sleep(Duration::from_millis(10));
    }
    served.is_finished()
}

// Breaks (bug): another computer of the network reaches the link.
#[test]
fn the_link_listens_on_the_loopback_address_only() {
    let home = tempfile::tempdir().unwrap();
    let link = Link::start(Reserved::new().unwrap(), home.path(), home.path(), |_| {}).unwrap();
    assert_eq!(link.server.address.ip(), Ipv4Addr::LOCALHOST);
}

// Breaks (bug): a program without the token that sends a byte now and then holds a place for ever, and with all places
// held no chat connects.
#[test]
fn a_slow_handshake_ends_in_time() {
    let (mut client, served, _events) = serving(false);
    let started = Instant::now();
    client.write_all(b"GET / HTTP/1.1\r\nX: ").unwrap();
    while !served.is_finished() && started.elapsed() < PATIENCE * 2 {
        let _ = client.write_all(b"x");
        // `tungstenite` itself ends a handshake of more than 64 small packets.
        thread::sleep(Duration::from_millis(500));
    }
    assert!(served.is_finished(), "still served after {:?}", started.elapsed());
}

// Breaks (bug): a chat that connects while the window closes stays connected to nothing, and its thread stays too.
#[test]
fn a_connection_let_in_after_the_stop_ends() {
    let (mut client, served, _events) = serving(true);
    let request = format!(
        "GET / HTTP/1.1\r\nHost: x\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nX-Claude-Code-Ide-Authorization: {TOKEN}\r\n\r\n"
    );
    client.write_all(request.as_bytes()).unwrap();
    client.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut start = [0; 12];
    client.read_exact(&mut start).unwrap();
    assert_eq!(&start, b"HTTP/1.1 101");
    assert!(ends_within(&served, Duration::from_secs(5)));
}

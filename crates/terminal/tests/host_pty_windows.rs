//! The client's side of a hosted terminal on a real Windows: the data connection and the shell's end as alacritty's
//! event loop polls them.
#![cfg(all(windows, feature = "test-support"))]

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use alacritty_terminal::tty::{self, ChildEvent, EventedPty, EventedReadWrite};
use polling::{Event, Events, PollMode, Poller};
use terminal::test_transport::{ExitSignal, HostPty, Stream};

#[path = "windows_common/access.rs"]
mod access;

const LIMIT: Duration = Duration::from_secs(10);
/// The keys alacritty's loop waits for.
const TERMINAL: usize = tty::PTY_READ_WRITE_TOKEN;
const EXIT: usize = tty::PTY_CHILD_EVENT_TOKEN;

fn private_folder() -> PathBuf {
    static FOLDERS: AtomicU32 = AtomicU32::new(0);
    let home = std::env::temp_dir().join(format!("h{}", FOLDERS.fetch_add(1, Ordering::Relaxed)));
    access::private_folder(&home)
}

/// A host's terminal, its signal and the host's end of the data connection.
fn terminal() -> (HostPty, ExitSignal, Stream) {
    let runtime = private_folder();
    let (data, host) = Stream::pair_in(&runtime).unwrap();
    host.set_read_timeout(Some(LIMIT)).unwrap();
    let (pty, signal) = HostPty::new(data, &runtime, Box::new(|_| {})).expect("a terminal over the connection");
    (pty, signal, host)
}

fn registered(pty: &mut HostPty) -> Arc<Poller> {
    let poller = Arc::new(Poller::new().unwrap());
    // SAFETY: every test drops the poller's last use before the pty.
    unsafe { pty.register(&poller, Event::readable(0), PollMode::Level) }.expect("the connection is polled");
    poller
}

/// The events the poller reports until `wanted` holds for them (or the limit).
fn events_until(poller: &Poller, wanted: impl Fn(&[Event]) -> bool) -> Vec<Event> {
    let mut seen = Vec::new();
    let mut events = Events::new();
    let started = Instant::now();
    while !wanted(&seen) && started.elapsed() < LIMIT {
        events.clear();
        poller.wait(&mut events, Some(Duration::from_millis(100))).unwrap();
        seen.extend(events.iter());
    }
    seen
}

fn keys(events: &[Event]) -> BTreeSet<usize> {
    events.iter().map(|event| event.key).collect()
}

fn exit_code(pty: &mut HostPty) -> Option<i32> {
    match pty.next_child_event() {
        Some(ChildEvent::Exited(status)) => status.and_then(|status| status.code()),
        _ => None,
    }
}

// Bug: the numbers of the Unix loop, so that alacritty's loop on Windows is deaf to the data or never sees the exit.
#[test]
fn bytes_and_the_exit_arrive_under_the_numbers_of_alacrittys_loop() {
    let (mut pty, signal, mut host) = terminal();
    let poller = registered(&mut pty);

    host.write_all(b"from-shell").unwrap();
    let seen = events_until(&poller, |seen| !seen.is_empty());
    assert_eq!(keys(&seen), BTreeSet::from([TERMINAL]));
    let mut read = [0; 64];
    let n = pty.reader().read(&mut read).unwrap();
    assert_eq!(&read[..n], b"from-shell");

    pty.writer().write_all(b"typed").unwrap();
    let n = host.read(&mut read).unwrap();
    assert_eq!(&read[..n], b"typed");

    assert!(pty.next_child_event().is_none(), "no exit yet");
    signal.exited(7);
    let seen = events_until(&poller, |seen| keys(seen).contains(&EXIT));
    assert_eq!(keys(&seen), BTreeSet::from([EXIT]));
    assert_eq!(exit_code(&mut pty), Some(7));
    pty.deregister(&poller).unwrap();
}

// Bug: the loop asks to be told when it may write again and never is, so a long paste stops.
#[test]
fn a_loop_that_waits_to_write_is_told_that_it_may() {
    let (mut pty, _signal, _host) = terminal();
    let poller = registered(&mut pty);

    pty.reregister(&poller, Event::all(0), PollMode::Level).unwrap();
    let writable = |seen: &[Event]| seen.iter().any(|event| event.key == TERMINAL && event.writable);
    assert!(writable(&events_until(&poller, writable)));
    pty.deregister(&poller).unwrap();
}

// Bug: an exit that the link had read before the loop registered is never seen; a status above `i32::MAX`, as a
// shell ended by Ctrl+C has, loses its bits.
#[test]
fn an_exit_that_came_before_the_loop_is_seen_with_its_whole_status() {
    let (mut pty, signal, _host) = terminal();
    let interrupted = 0xC000_013Au32 as i32;
    signal.exited(interrupted);

    let poller = registered(&mut pty);
    let seen = events_until(&poller, |seen| keys(seen).contains(&EXIT));
    assert!(keys(&seen).contains(&EXIT));
    assert_eq!(exit_code(&mut pty), Some(interrupted));
    pty.deregister(&poller).unwrap();
}

// Bug: a host that died over unread input ends the event loop with an error, before the exit signal.
#[test]
fn a_connection_that_broke_reads_as_ended_and_takes_what_is_written() {
    let (mut pty, _signal, host) = terminal();
    let poller = registered(&mut pty);
    pty.writer().write_all(b"typed").unwrap();
    drop(host);

    let seen = events_until(&poller, |seen| !seen.is_empty());
    assert!(keys(&seen).contains(&TERMINAL));
    let mut read = [0; 64];
    assert_eq!(pty.reader().read(&mut read).unwrap(), 0);
    assert_eq!(pty.reader().read(&mut read).unwrap(), 0);
    assert_eq!(pty.writer().write(b"more").unwrap(), 4);
    pty.deregister(&poller).unwrap();
}

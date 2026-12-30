//! The `HostPty` against alacritty's own `Pty`, on a socket pair.

#![cfg(unix)]

use std::collections::{BTreeSet, HashMap};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use super::*;
use crate::session::open_pty;
use crate::values::Size;

const LIMIT: Duration = Duration::from_secs(10);

/// The temporary HOME of the shell: `HOME` and the four `XDG_*_HOME` under `root`, like the helper of the
/// integration tests (those cannot be shared with a unit test module).
fn temp_home_env(root: &Path) -> HashMap<String, String> {
    let home = root.join("home");
    let at = |name: &str, folder: &str| (name.to_string(), home.join(folder).to_string_lossy().into_owned());
    HashMap::from([
        ("HOME".to_string(), home.to_string_lossy().into_owned()),
        at("XDG_CONFIG_HOME", ".config"),
        at("XDG_DATA_HOME", ".local/share"),
        at("XDG_STATE_HOME", ".local/state"),
        at("XDG_CACHE_HOME", ".cache"),
    ])
}

/// The event keys the poller reports until `wanted` keys were seen (or the limit).
fn keys_until(poller: &Arc<Poller>, wanted: usize) -> BTreeSet<usize> {
    let mut seen = BTreeSet::new();
    let mut events = polling::Events::new();
    let started = Instant::now();
    while seen.len() < wanted && started.elapsed() < LIMIT {
        events.clear();
        poller.wait(&mut events, Some(Duration::from_millis(100))).unwrap();
        seen.extend(events.iter().map(|e| e.key));
    }
    seen
}

// Bug: an alacritty update changes its private tokens (0 reads / writes, 1 child event) and `HostPty` keeps its own
// numbers, so the event loop is deaf to the data or never sees the exit. The expectation is read from a real `Pty`
// and also pinned as the literal {0, 1}.
#[test]
fn the_host_pty_registers_on_the_same_tokens_as_a_real_pty() {
    let dir = tempfile::tempdir().unwrap();
    let size = Size { cols: 80, lines: 24, cell_width: 8, cell_height: 17 };
    let mut pty = open_pty("/bin/sh", dir.path(), temp_home_env(dir.path()), size).unwrap();
    let poller = Arc::new(Poller::new().unwrap());
    // SAFETY: the pty outlives the poller's registration in this test.
    unsafe { pty.register(&poller, Event::readable(5), PollMode::Level) }.unwrap();
    pty.writer().write_all(b"exit\n").unwrap();
    let real = keys_until(&poller, 2);
    assert_eq!(real, BTreeSet::from([0, 1]), "alacritty's own tokens");

    let (data, mut peer) = UnixStream::pair().unwrap();
    let (mut host_pty, signal) = HostPty::new(data, Path::new(""), Box::new(|_| {})).unwrap();
    let poller = Arc::new(Poller::new().unwrap());
    unsafe { host_pty.register(&poller, Event::readable(5), PollMode::Level) }.unwrap();
    peer.write_all(b"x").unwrap();
    signal.exited(0);
    assert_eq!(keys_until(&poller, 2), real);
}

// Bug: bytes of the data connection are not what the program wrote (framing added), the writer goes elsewhere, or
// the exit signal does not surface as a child event. Fails on any of the three.
#[test]
fn the_host_pty_is_the_data_connection_and_reports_the_exit() {
    let (data, mut peer) = UnixStream::pair().unwrap();
    let (mut host_pty, signal) = HostPty::new(data, Path::new(""), Box::new(|_| {})).unwrap();
    let poller = Arc::new(Poller::new().unwrap());
    unsafe { host_pty.register(&poller, Event::readable(0), PollMode::Level) }.unwrap();

    peer.write_all(b"from-shell").unwrap();
    assert!(keys_until(&poller, 1).contains(&0));
    let mut buf = [0u8; 64];
    let n = host_pty.reader().read(&mut buf).unwrap();
    assert_eq!(&buf[..n], b"from-shell");

    host_pty.writer().write_all(b"typed").unwrap();
    host_pty.writer().flush().unwrap();
    peer.set_read_timeout(Some(LIMIT)).unwrap();
    let n = peer.read(&mut buf).unwrap();
    assert_eq!(&buf[..n], b"typed");

    assert!(host_pty.next_child_event().is_none(), "no exit yet");
    signal.exited(3);
    assert!(keys_until(&poller, 2).contains(&1));
    assert!(matches!(host_pty.next_child_event(), Some(ChildEvent::Exited(_))));
}

// Bug: a host that died over unread input breaks the event loop with an error, before the exit signal: a frozen
// terminal nobody is told of.
#[test]
fn a_connection_that_broke_reads_as_ended_and_takes_what_is_written() {
    let (data, peer) = UnixStream::pair().unwrap();
    let (mut host_pty, _signal) = HostPty::new(data, Path::new(""), Box::new(|_| {})).unwrap();
    host_pty.writer().write_all(b"typed").unwrap();
    drop(peer);
    let mut buf = [0u8; 64];
    assert_eq!(host_pty.reader().read(&mut buf).unwrap(), 0);
    assert_eq!(host_pty.reader().read(&mut buf).unwrap(), 0);
    assert_eq!(host_pty.writer().write(b"more").unwrap(), 4);
}

// Bug: a resize is lost between the event loop and the host (the closure is never called) or its columns and rows
// are swapped (the host would resize the shell to 12x40).
#[test]
fn a_resize_reaches_the_host_with_columns_before_rows() {
    let (data, _peer) = UnixStream::pair().unwrap();
    let (tx, rx) = channel();
    let resize = move |size: WindowSize| tx.send((size.num_cols, size.num_lines)).unwrap();
    let (mut host_pty, _signal) = HostPty::new(data, Path::new(""), Box::new(resize)).unwrap();
    host_pty.on_resize(WindowSize { num_lines: 12, num_cols: 40, cell_width: 8, cell_height: 17 });
    assert_eq!(rx.recv_timeout(LIMIT), Ok((40, 12)));
}

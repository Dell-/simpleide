//! A look at a host that is not taken (`HostLink::look`).
#![cfg(unix)]

mod host_common;
mod temp_home;

use std::io::{ErrorKind, Read};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::time::{Duration, Instant};

use host_common::owner::{Folder, wait_until};
use host_common::{Control, Data, Host, LIMIT, pid_alive, wait_dead};
use terminal::host;
use terminal::protocol::Role;
use terminal::{HostLink, LinkError, Running};

fn look(runtime: &Path) -> Result<Vec<(u32, u32, Running)>, LinkError> {
    let mut seen: Vec<_> = HostLink::look(runtime, std::process::id(), Instant::now() + LIMIT)?
        .into_iter()
        .map(|(info, running)| (info.id, info.shell_pid, running))
        .collect();
    seen.sort_by_key(|row| row.0);
    Ok(seen)
}

// Break: a look that takes (the owner reads `Taken` and loses its shells), or that says a program of a shell at its
// prompt.
#[test]
fn a_look_lists_the_shells_with_their_programs_and_the_owner_keeps_them() {
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    let busy = owner.start_sh(&host, 1, &folder);
    let idle = owner.start_sh(&host, 2, &folder);
    let mut data = Data::attach(&host, 1);
    host.track(data.start_sleeper("sleeper"));

    let want = vec![(1, busy, Running::Front(Some("sleep".into()))), (2, idle, Running::Idle)];
    wait_until("the look to say what runs", || look(host.runtime.path()).unwrap() == want);

    owner.silent_for(Duration::from_millis(300));
    assert_eq!(owner.sessions().len(), 2, "the owner's connection is not served any more");
}

// Break: a look that stops or restarts the bound's clock, or takes the mark off: shells for ever under a window that
// only asked, or a host that nothing finds any more.
#[test]
fn a_look_leaves_the_clock_and_the_mark_of_a_host_without_an_owner() {
    const BOUND: Duration = Duration::from_secs(5);
    let host = Host::start_with(|config| config.orphan = Some(BOUND));
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    let shell = owner.start_sh(&host, 1, &folder);
    drop(owner);
    let marked = || host::marked(host.runtime.path()).unwrap() == vec![std::process::id()];
    wait_until("the mark", marked);

    for _ in 0..4 {
        assert!(host.still_running_after(BOUND / 5));
        assert_eq!(look(host.runtime.path()).unwrap().len(), 1);
    }
    assert!(pid_alive(shell) && marked(), "a look ended the shell or took the mark off");
    // Over at the bound only if no look started the clock again: the last one came four fifths into it.
    assert!(host.finished_within(BOUND * 7 / 10), "a look stopped the clock or started it again");
    assert!(wait_dead(shell, Duration::from_secs(1)), "the shell is still alive");
}

/// A runtime folder where a socket is named as the host of `pid` names its own, and what listens behind it, which
/// answers nothing: to a client, a host that is stopped.
fn silent_host(pid: u32) -> (tempfile::TempDir, UnixListener) {
    let runtime = tempfile::tempdir().unwrap();
    let listener = UnixListener::bind(runtime.path().join(format!("terminal-host-{pid}-0"))).unwrap();
    listener.set_nonblocking(true).unwrap();
    (runtime, listener)
}

/// What each connection that has reached `listener` sent before it was closed; one still open fails the test.
fn closed_connections(listener: &UnixListener) -> Vec<Vec<u8>> {
    let read = |mut stream: UnixStream| {
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut sent = Vec::new();
        stream.read_to_end(&mut sent).expect("the connection is closed");
        sent
    };
    let mut seen = Vec::new();
    loop {
        match listener.accept() {
            Ok((stream, _)) => seen.push(read(stream)),
            Err(error) if error.kind() == ErrorKind::WouldBlock => return seen,
            Err(error) => panic!("{error}"),
        }
    }
}

// Break: a look that talks to whatever has the name: another program's socket, or a process that got the pid.
#[test]
fn a_look_says_nothing_to_what_is_not_the_host_of_that_process() {
    let deadline = || Instant::now() + LIMIT;

    let empty = tempfile::tempdir().unwrap();
    assert_eq!(look(empty.path()), Err(LinkError::Gone), "no socket of the process");

    let (elsewhere, behind) = silent_host(std::process::id());
    let socket = format!("terminal-host-{}-0", std::process::id());
    std::os::unix::fs::symlink(elsewhere.path().join(&socket), empty.path().join(&socket)).unwrap();
    let refused = look(empty.path());
    assert!(matches!(refused, Err(LinkError::Io(_))), "a link in place of the socket: {refused:?}");
    assert!(closed_connections(&behind).is_empty(), "the link was followed");

    let other = std::process::id() + 1;
    let (runtime, listener) = silent_host(other);
    let refused = HostLink::look(runtime.path(), other, deadline());
    assert!(matches!(refused, Err(LinkError::Peer)), "a peer of another pid: {refused:?}");
    assert_eq!(closed_connections(&listener), vec![Vec::<u8>::new()], "something was said to it");
}

// Break: a look that waits for a stopped host as long as its caller would, or that leaves its connection open.
#[test]
fn a_look_at_a_host_that_does_not_answer_ends_within_its_bound_and_closes_its_connection() {
    let (runtime, listener) = silent_host(std::process::id());
    for wait in [Duration::from_millis(300), LIMIT] {
        let started = Instant::now();
        let answer = HostLink::look(runtime.path(), std::process::id(), started + wait);
        assert!(matches!(answer, Err(LinkError::Io(_))), "{answer:?}");
        assert!(started.elapsed() < Duration::from_secs(3), "a look of {wait:?} took {:?}", started.elapsed());
        assert_eq!(closed_connections(&listener).len(), 1, "one look, one connection");
    }
}

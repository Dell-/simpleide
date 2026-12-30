//! The order of events between the old window, the host and the new window around `Take`. Every
//! order is built by holding a side at a known point: a connection nobody reads, a shell that waits for a file, the host's
//! ending hook.
#![cfg(unix)]

mod host_common;
mod temp_home;

use std::io::Write;
use std::net::Shutdown;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use host_common::owner::*;
use host_common::{Control, Data, Host, LIMIT, pid_alive, size, spawn_message, wait_dead};
use temp_home::temp_home_env;
use terminal::host::EndingHook;
use terminal::protocol::{Message, NotStartedReason, Role};
use terminal::{Running, host::HostConfig};

/// macOS takes no path of 1024 bytes or more.
const DEPTH: usize = if cfg!(target_os = "macos") { 700 } else { 3600 };
/// Bytes unread that show the host in the write of a list far larger than the buffers; a socket of macOS holds 8 KB.
const WRITING: u64 = if cfg!(target_os = "macos") { 4_000 } else { 100_000 };

/// A folder below `folder` whose path is so long that the `Sessions` of a few dozen shells in it does not fit a
/// socket's buffers.
fn deep(folder: &Folder) -> std::path::PathBuf {
    let mut path = folder.path().to_path_buf();
    while path.as_os_str().len() < DEPTH {
        path.push("d".repeat(200));
    }
    std::fs::create_dir_all(&path).unwrap();
    path
}

/// The bytes waiting unread on the connection.
fn unread(control: &mut Control) -> u64 {
    rustix::io::ioctl_fionread(control.stream()).unwrap()
}

// Bug: after `Take` the old window still ends (`End`, `EndAll`) or resizes the shells it just gave away, or takes
// them back with a `Take` it had queued, or reads a closed connection and reports "host lost". The former
// owner's thread is held in the write of one big `Sessions`, so its commands are read after the `Take` was obeyed.
#[test]
fn after_a_take_the_former_owner_reads_taken_and_nothing_it_sent_reaches_a_shell() {
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    let deep = deep(&folder);
    let shells: Vec<u32> = (1..=80)
        .map(|session| {
            owner.send(&spawn_message(session, "/bin/sh", &deep, temp_home_env(folder.path())));
            owner.wait_for("Spawned", |m| match m {
                Message::Spawned { session: s, shell_pid } if *s == session => Some(*shell_pid),
                _ => None,
            })
        })
        .inspect(|pid| host.track(*pid))
        .collect();
    let mut taker = Control::open(&host, Role::Attach);
    let old = owner.connection;

    owner.send(&Message::AskSessions);
    wait_until("the host to be writing the list", || unread(&mut owner) > WRITING);
    for message in [
        Message::End { session: 1 },
        Message::EndAll,
        Message::Resize { session: 2, size: size(100, 30) },
        Message::Take,
    ] {
        owner.send(&message);
    }
    let list = taker.take(&host);
    assert_eq!(list.len(), 80);
    // The former owner reads now: the list it asked for, `Taken`, the end.
    owner.wait_for("Taken", |m| matches!(m, Message::Taken).then_some(()));
    assert!(owner.closed_by_host(), "the former owner's connection stays open");
    assert!(raw_data_is_refused(&host, old), "the former owner's number is still served");

    assert_eq!(taker.sessions().len(), 80);
    assert!(shells.iter().all(|pid| pid_alive(*pid)), "a queued command of the former owner was obeyed");
    let mut data = Data::attach(&host, 2);
    data.run("echo size=$(stty size | tr ' ' x); echo s-$((1+1))", "s-2");
    assert!(String::from_utf8_lossy(&data.seen).contains("size=24x80"), "the former owner's Resize was obeyed");
    taker.send(&Message::End { session: 1 });
    assert!(wait_dead(shells[0], LIMIT), "the taker's End was not obeyed");
}

fn raw_data_is_refused(host: &Host, owner: u64) -> bool {
    read_to(&mut raw_data(host, 2, owner), None).is_empty()
}

// Bug: the data loop writes to the shell what it reads from a connection the `Take` has shut (a shut socket still
// hands out its queue), so what was typed in the old window arrives after what is typed in the new one.
#[test]
fn what_the_former_owner_had_queued_for_a_shell_is_dropped_at_a_take() {
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    let reader =
        folder.script("reader", "stty raw -echo\ntouch ready\nwhile [ ! -e go ]; do sleep 0.02; done\nexec cat > got");
    owner.start_script(&host, 1, &folder, &reader);
    folder.wait_file("ready");
    let mut old = raw_data(&host, 1, owner.connection);
    read_attached(&mut old, 1);
    fill(&mut old, &[b'a'; 4096]);

    let mut taker = Control::open(&host, Role::Attach);
    taker.take(&host);
    let mut new = Data::attach(&host, 1);
    new.send("MARK");
    folder.touch("go");
    wait_until("the new owner's bytes", || folder.read("got").windows(4).any(|w| w == b"MARK"));
    // Until nothing more comes for a second: a queue still being written would grow the file.
    let mut last = (0, Instant::now());
    wait_until("the queue to drain", || {
        let length = folder.read("got").len();
        if length != last.0 {
            last = (length, Instant::now());
        }
        last.1.elapsed() > Duration::from_secs(1)
    });
    let old_bytes = folder.read("got").iter().filter(|byte| **byte == b'a').count();
    // The piece in hand (at most 16 KB) and what the terminal had already taken; the sockets held about 180 KB more.
    assert!(old_bytes <= 80_000, "{old_bytes} bytes of the former owner reached the shell");
}

// Bug: `Take` writes to, or waits for, a window that reads nothing: the whole host stands still and the restart
// loses the shells; or the thread of the `Take` waits for the former owner's writer and reads no further
// command of the taker.
#[test]
fn a_former_owner_that_reads_nothing_holds_nobody_up() {
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    let flood = folder.script("flood", "exec yes");
    let flooding = owner.start_script(&host, 1, &folder, &flood);
    let mut old_data = raw_data(&host, 1, owner.connection);
    read_attached(&mut old_data, 1);
    wait_blocked(flooding);
    fill(owner.stream(), &many(&Message::AskSessions, 800));

    let started = Instant::now();
    let mut taker = Control::open(&host, Role::Attach);
    assert_eq!(ids(&taker.take(&host)), [1]);
    let mut data = raw_data(&host, 1, taker.connection);
    read_attached(&mut data, 1);
    assert!(pid_alive(flooding), "the flooding shell ended");
    let second = taker.start_sh(&host, 2, &folder);
    taker.send(&Message::AskRunning { session: 2, question: 41 });
    taker.wait_for("Running", |m| matches!(m, Message::Running { session: 2, question: 41, .. }).then_some(()));
    taker.send(&Message::Resize { session: 2, size: size(100, 30) });
    let mut two = Data::attach(&host, 2);
    two.run("until [ \"$(stty size | tr ' ' x)\" = 30x100 ]; do sleep 0.02; done; echo sized-$((1+1))", "sized-2");
    assert!(pid_alive(second));
    assert!(started.elapsed() < LIMIT, "took {:?}", started.elapsed());
    // Only now does the former owner read: its connection was ended by the host.
    read_to(owner.stream(), None);
}

// Bug: a `Take` whose sender had already given up (it closed its side) moves the shells to a connection nobody
// watches, and the window that lives is told `Taken`. The sender's replies to the asks before its `Take` do not fit
// the buffers, so the host cannot read the `Take` before the sender has shut its side.
#[test]
fn a_take_whose_sender_has_closed_is_not_obeyed() {
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    let long = deep(&folder);
    owner.send(&spawn_message(1, "/bin/sh", &long, temp_home_env(folder.path())));
    owner.wait_for("Spawned", |m| matches!(m, Message::Spawned { .. }).then_some(()));
    let pid = owner.shell_pid(&host, 1);

    let mut gone = Control::open(&host, Role::Attach);
    let mut bytes = many(&Message::AskSessions, 400);
    bytes.extend(many(&Message::Take, 1));
    gone.stream().write_all(&bytes).unwrap();
    gone.stream().shutdown(Shutdown::Write).unwrap();
    read_to(gone.stream(), None);

    owner.send(&Message::AskSessions);
    match owner.next() {
        Some(Message::Sessions(list)) => assert_eq!(ids(&list), [1]),
        other => panic!("the owner lost its shells: {other:?}"),
    }
    owner.start_sh(&host, 2, &folder);
    assert!(pid_alive(pid));
}

/// The host's ending hook, held: `entered` hears that the host got there, `release` lets it go on.
struct Held {
    entered: Receiver<()>,
    release: std::sync::mpsc::Sender<()>,
}

fn held(config: &mut HostConfig) -> Held {
    let (tell, entered) = channel();
    let (release, wait) = channel::<()>();
    let wait = Mutex::new(wait);
    config.on_ending = Some(EndingHook(Arc::new(move || {
        let _ = tell.send(());
        // A test that failed has dropped `release`, which ends the wait too.
        let _ = wait.lock().unwrap().recv_timeout(LIMIT);
    })));
    Held { entered, release }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    OwnersLoss,
    Stop,
}

/// The host is ending and still has a shell (which outlives its hang-up until `go`): a `Take` and an `Open` now
/// must not be obeyed.
fn an_ending_host_obeys_nothing(end: End) {
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    let pid = owner.start_script(&host, 1, &folder, &folder.stubborn("one"));
    folder.wait_file("ready-one");
    let mut taker = Control::open(&host, Role::Attach);

    let owner = match end {
        End::OwnersLoss => {
            drop(owner);
            None
        }
        End::Stop => {
            host.stop.request();
            Some(owner)
        }
    };
    folder.wait_file("hup-one");

    taker.try_send(&Message::Take);
    taker.closed_without_a_word();
    let mut late = Control::hello(&host, Role::Open);
    late.closed_without_a_word();
    if let Some(mut owner) = owner {
        owner.send(&spawn_message(2, "/bin/sh", folder.path(), temp_home_env(folder.path())));
        let reason = owner.wait_for("NotStarted", |m| match m {
            Message::NotStarted { session: 2, reason } => Some(*reason),
            Message::Spawned { .. } => panic!("a shell started in a host that is going"),
            _ => None,
        });
        assert_eq!(reason, NotStartedReason::Other);
    }
    folder.touch("go");
    assert!(wait_dead(pid, LIMIT), "the shell outlives its host");
    assert!(host.finished_within(LIMIT), "run did not return");
}

// Bug: between the owner's loss and the shells' end an adopter's `Take` "succeeds" with shells that are being ended.
#[test]
fn after_the_owners_loss_no_take_and_no_open_is_obeyed() {
    an_ending_host_obeys_nothing(End::OwnersLoss);
}

// Bug: the same after a requested stop, which ends the shells by another path; and a shell started by the
// owner while the host goes.
#[test]
fn after_a_requested_stop_nothing_is_obeyed_and_no_shell_starts() {
    an_ending_host_obeys_nothing(End::Stop);
}

// Bug: the end of `first_owner_wait` does not mark the host as ending, so an `Open` that arrives then is made the
// owner of a host that leaves under its window.
#[test]
fn an_open_after_the_first_owner_wait_has_ended_is_closed() {
    let mut hold = None;
    let host = Host::start_with(|config| {
        config.first_owner_wait = Duration::from_millis(300);
        hold = Some(held(config));
    });
    let hold = hold.unwrap();
    hold.entered.recv_timeout(LIMIT).expect("a host with no owner ends after first_owner_wait");
    let mut late = Control::hello(&host, Role::Open);
    late.closed_without_a_word();
    hold.release.send(()).unwrap();
    assert!(host.finished_within(LIMIT), "run did not return");
}

// Bug: a host that keeps the shells of a taker that has gone (nobody shows them), or ends them when a mere visitor
// leaves.
#[test]
fn the_takers_loss_ends_the_shells_and_a_visitors_loss_ends_nothing() {
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    let pid = owner.start_sh(&host, 1, &folder);
    {
        let mut visitor = Control::open(&host, Role::Attach);
        visitor.sessions();
    }
    let mut taker = Control::open(&host, Role::Attach);
    taker.take(&host);
    // The former owner going is not an owner's loss.
    drop(owner);
    let running = |taker: &mut Control| {
        taker.send(&Message::AskRunning { session: 1, question: 7 });
        taker.wait_for("Running", |m| match m {
            Message::Running { session: 1, question: 7, kind } => Some(kind.clone()),
            _ => None,
        })
    };
    assert_ne!(running(&mut taker), Running::Unknown);
    assert!(pid_alive(pid) && host.still_running_after(Duration::from_millis(300)));
    drop(taker);
    assert!(wait_dead(pid, LIMIT), "the taker's shells live on");
    assert!(host.finished_within(LIMIT), "run did not return");
}

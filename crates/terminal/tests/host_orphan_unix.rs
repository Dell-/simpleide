//! The bound of a host without an owner (`HostConfig::orphan`).
#![cfg(unix)]

mod host_common;
mod temp_home;

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use host_common::{Control, Data, Host, LIMIT, pid_alive, wait_dead};
use temp_home::temp_home_env;
use terminal::host::{self, EndingHook, HostConfig};
use terminal::protocol::{Message, Role};

/// The bound the hosts of these tests are given; the first owner's wait (10 s) is far longer.
const BOUND: Duration = Duration::from_secs(5);
/// Well inside the bound.
const BEFORE: Duration = Duration::from_millis(800);
/// The bound and the time a host may need to end its shells.
const PAST: Duration = Duration::from_secs(8);

/// A host with one shell whose owner is connected.
fn owned(adjust: impl FnOnce(&mut HostConfig)) -> (Host, tempfile::TempDir, Control, u32) {
    let host = Host::start_with(|config| {
        config.orphan = Some(BOUND);
        adjust(config);
    });
    let folder = tempfile::tempdir().unwrap();
    let mut owner = Control::open(&host, Role::Open);
    owner.spawn(1, folder.path(), temp_home_env(folder.path()));
    let pid = owner.shell_pid(&host, 1);
    (host, folder, owner, pid)
}

fn take(host: &Host) -> Control {
    let mut next = Control::open(host, Role::Attach);
    next.send(&Message::Take);
    next.wait_for("Sessions", |m| matches!(m, Message::Sessions(_)).then_some(()));
    host.owner.set(next.connection);
    next
}

// Break: no bound (the shells of a gone window run for ever), or one that ends them at the loss.
#[test]
fn an_orphan_keeps_its_shell_until_the_bound_then_ends_it_exits_and_removes_its_socket() {
    let (host, _folder, owner, pid) = owned(|_| {});
    drop(owner);
    assert!(host.still_running_after(BEFORE), "the host went before the bound");
    assert!(pid_alive(pid), "the shell went before the bound");
    assert!(host.finished_within(PAST), "the host is still there past the bound");
    assert!(wait_dead(pid, Duration::from_secs(1)), "the shell is still alive");
    assert_eq!(std::fs::read_dir(host.runtime.path()).unwrap().count(), 0, "the socket is still there");
}

// Break: a bound that fires under the window that took the shells, or one that is not armed, or counts from the first
// loss, when that window is lost too.
#[test]
fn a_take_stops_the_clock_and_the_next_loss_starts_it_again() {
    let (host, _folder, owner, pid) = owned(|_| {});
    drop(owner);
    let next = take(&host);
    assert!(host.still_running_after(BOUND + BEFORE), "the bound fired under a living owner");
    let mut data = Data::attach(&host, 1);
    assert_eq!(data.echo_pid("taken"), pid);
    drop(data);
    drop(next);
    assert!(host.still_running_after(BEFORE), "the second loss did not start the clock again");
    assert!(pid_alive(pid));
    assert!(host.finished_within(PAST), "the second loss armed no bound");
    assert!(wait_dead(pid, Duration::from_secs(1)), "the shell is still alive");
}

// Break: a look, a bare `Hello` or a refused connection that counts as an owner and keeps an abandoned host alive.
#[test]
fn only_a_take_stops_the_clock() {
    let (host, _folder, owner, pid) = owned(|_| {});
    drop(owner);
    let mut looks = Vec::new();
    for _ in 0..4 {
        assert!(host.still_running_after(BOUND / 5));
        let mut inspect = Control::open(&host, Role::Inspect);
        assert_eq!(inspect.sessions().len(), 1);
        let mut bare = Control::open(&host, Role::Attach);
        assert_eq!(bare.sessions().len(), 1);
        let mut late = Control::open(&host, Role::Open);
        late.try_send(&Message::EndAll);
        looks.push((inspect, bare, late));
    }
    assert!(pid_alive(pid), "a connection without ownership ended the shell");
    // Over at the bound only if no look started the clock again: the last one came four fifths into it.
    assert!(host.finished_within(BOUND * 7 / 10), "a look stopped the clock or started it again");
    assert!(wait_dead(pid, Duration::from_secs(1)), "the shell is still alive");
}

// Break: a `Take` that comes when the time is over is answered with `Sessions` and the shells end under it.
#[test]
fn a_take_after_the_time_is_over_is_refused() {
    let (reached, at_ending) = channel();
    let (release, held) = channel::<()>();
    let held = Mutex::new(held);
    let hook = EndingHook(Arc::new(move || {
        let _ = reached.send(());
        let _ = held.lock().unwrap().recv_timeout(LIMIT);
    }));
    let (host, _folder, owner, _pid) = owned(|config| config.on_ending = Some(hook));
    drop(owner);
    at_ending.recv_timeout(PAST).expect("the bound ends the host");
    let mut next = Control::open(&host, Role::Attach);
    next.send(&Message::Take);
    let answer = next.next();
    assert!(answer.is_none(), "{answer:?}");
    release.send(()).unwrap();
    assert!(host.finished_within(PAST));
}

/// The pids whose mark lies in the host's runtime folder.
fn marks(host: &Host) -> Vec<u32> {
    host::marked(host.runtime.path()).unwrap()
}

fn hosts_own() -> Vec<u32> {
    vec![std::process::id()]
}

/// The ending hook and what hears that the host got there; the host goes on once the second is sent to or dropped.
fn held_at_ending() -> (EndingHook, Receiver<()>, Sender<()>) {
    let (reached, at_ending) = channel();
    let (release, held) = channel::<()>();
    let held = Mutex::new(held);
    let hook = EndingHook(Arc::new(move || {
        let _ = reached.send(());
        let _ = held.lock().unwrap().recv_timeout(LIMIT);
    }));
    (hook, at_ending, release)
}

fn wait_marked(host: &Host) {
    let started = Instant::now();
    while marks(host) != hosts_own() {
        assert!(started.elapsed() < BEFORE, "no mark after the owner's loss: {:?}", marks(host));
        std::thread::sleep(Duration::from_millis(10));
    }
}

// Break: a host without an owner that nothing can find, or one with an owner that reads as abandoned.
#[test]
fn a_mark_is_there_from_the_loss_to_the_take_and_at_no_other_time() {
    let (host, _folder, owner, _pid) = owned(|_| {});
    assert!(marks(&host).is_empty(), "a host with its first owner is marked");
    drop(owner);
    wait_marked(&host);
    // The socket is still the one name that a connect by pid finds.
    let prefix = format!("terminal-host-{}-", std::process::id());
    let sockets = std::fs::read_dir(host.runtime.path())
        .unwrap()
        .filter(|entry| entry.as_ref().unwrap().file_name().to_string_lossy().starts_with(&prefix));
    assert_eq!(sockets.count(), 1);
    let first = take(&host);
    assert!(marks(&host).is_empty(), "the mark outlived the take");
    let second = take(&host);
    assert!(marks(&host).is_empty(), "a hand-over marks the host");
    drop(first);
    assert!(marks(&host).is_empty(), "a former owner's end marks the host");
    drop(second);
    wait_marked(&host);
    assert!(host.finished_within(PAST));
    assert!(marks(&host).is_empty(), "the host's end left its mark");
}

// Break: a host that has just started marked as abandoned, or one that takes a dead host's mark of its pid for its own.
#[test]
fn a_host_removes_the_marks_of_its_own_pid_before_it_listens() {
    let other = std::process::id() + 1;
    let host = Host::start_with(|config| {
        config.orphan = Some(BOUND);
        for pid in [std::process::id(), other] {
            std::fs::write(config.runtime.join(format!("orphan-{pid}-99")), "").unwrap();
        }
    });
    drop(host.connect());
    assert_eq!(marks(&host), [other]);
}

// Break: a mark on a host that ends its shells at the loss.
#[test]
fn a_host_without_a_bound_has_no_mark() {
    let (hook, at_ending, release) = held_at_ending();
    let (host, _folder, owner, _pid) = owned(|config| {
        config.orphan = None;
        config.on_ending = Some(hook);
    });
    drop(owner);
    at_ending.recv_timeout(PAST).expect("the loss ends the host");
    assert!(marks(&host).is_empty());
    release.send(()).unwrap();
    assert!(host.finished_within(PAST));
}

// Break: a mark that cannot be written ends the shells at the loss, or takes the bound with it.
#[test]
fn a_mark_that_cannot_be_written_leaves_the_shells_and_the_bound() {
    let (host, _folder, owner, pid) = owned(|_| {});
    // A folder where the mark would go: its name has the socket's two numbers.
    let socket = host.socket().file_name().unwrap().to_str().unwrap().to_string();
    std::fs::create_dir(host.runtime.path().join(socket.replace("terminal-host-", "orphan-"))).unwrap();
    drop(owner);
    assert!(host.still_running_after(BEFORE));
    assert!(pid_alive(pid));
    assert!(host.finished_within(PAST), "the bound did not hold");
    assert!(wait_dead(pid, Duration::from_secs(1)), "the shell is still alive");
}

// Break: a host that is ending marks itself after it has removed its mark, and the mark stays for good.
#[test]
fn an_owner_lost_while_the_host_ends_leaves_no_mark() {
    let (hook, at_ending, release) = held_at_ending();
    let (host, _folder, owner, pid) = owned(|config| config.on_ending = Some(hook));
    let mut data = Data::attach(&host, 1);
    // A shell that outlives the hang-up, so the host still has it when the owner goes.
    data.run("trap '' HUP; echo held-$((1+1))", "held-2");
    host.stop.request();
    at_ending.recv_timeout(PAST).expect("the stop ends the host");
    drop(owner);
    std::thread::sleep(Duration::from_millis(300));
    assert!(marks(&host).is_empty());
    release.send(()).unwrap();
    assert!(host.finished_within(PAST));
    assert!(wait_dead(pid, PAST), "the shell is still alive");
}

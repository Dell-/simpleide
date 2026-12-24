//! One data client that stops reading must not freeze the host, and a stop must still
//! return. Each test builds the same stall: session 1's client never reads while its shell floods, then the
//! window asks `Sessions` (the restart popover's question). Every wait is bounded, so a hang fails and never blocks.
#![cfg(target_os = "linux")]

mod host_common;
mod temp_home;

use std::time::Duration;

use host_common::{Control, Data, Host, LIMIT};
use temp_home::temp_home_env;
use terminal::protocol::{Message, Role};

/// A host with sessions 1 and 2; the client of 1 is returned unread after its shell wrote ~3 MB, `Sessions` is asked
/// on the control connection (its answer is left unread), and 2 has a working client.
fn stalled() -> (Host, tempfile::TempDir, Control, Data, Data) {
    let host = Host::start();
    let dir = tempfile::tempdir().unwrap();
    let mut control = Control::open(&host, Role::Open);
    control.spawn(1, dir.path(), temp_home_env(dir.path()));
    control.spawn(2, dir.path(), temp_home_env(dir.path()));
    control.shell_pid(&host, 1);
    control.shell_pid(&host, 2);
    let mut stuck = Data::attach(&host, 1);
    let ok = Data::attach(&host, 2);
    stuck.send("seq 1 400000\n");
    std::thread::sleep(Duration::from_millis(700)); // the shell's output has filled the unread socket
    control.send(&Message::AskSessions);
    (host, dir, control, stuck, ok)
}

// Break: `Sessions` taking a relay lock under the registry lock freezes every other shell's end (no `Exited`).
#[test]
fn another_shells_exit_still_reaches_the_control_connection_while_a_client_does_not_read() {
    let (_host, _dir, mut control, _stuck, mut ok) = stalled();
    ok.send("exit\n");
    control.wait_for("Exited of 2", |m| matches!(m, Message::Exited { session: 2, .. }).then_some(()));
}

// Break: Spawn and a new attach blocked behind the registry lock.
#[test]
fn a_new_spawn_and_a_new_attach_still_work_while_a_client_does_not_read() {
    let (host, dir, mut control, _stuck, _ok) = stalled();
    control.spawn(3, dir.path(), temp_home_env(dir.path()));
    control.shell_pid(&host, 3);
    let mut three = Data::attach(&host, 3);
    three.run("echo third-$((1+1))", "third-2");
}

// Break: the stop path waiting on the stalled relay before it shuts the connections (run returns within 2 s;
// the bound here is looser, a hang is what fails).
#[test]
fn a_stop_still_returns_while_a_client_does_not_read() {
    let (host, _dir, _control, _stuck, _ok) = stalled();
    host.stop.request();
    assert!(host.finished_within(Duration::from_secs(5)), "run did not return after a stop with a stalled client");
}

// Break: the host closing (half-closing) an attached data connection when its shell ends; alacritty's loop skips a
// hung-up socket, so the client learns of the end from the control message and drains the data first.
#[test]
fn the_host_does_not_close_an_attached_data_connection_when_its_shell_ends() {
    let host = Host::start();
    let dir = tempfile::tempdir().unwrap();
    let mut control = Control::open(&host, Role::Open);
    control.spawn(1, dir.path(), temp_home_env(dir.path()));
    control.shell_pid(&host, 1);
    let mut data = Data::attach(&host, 1);
    data.send("echo bye-$((1+1)); exit\n");
    control.wait_for("Exited", |m| matches!(m, Message::Exited { session: 1, .. }).then_some(()));
    data.read_until("bye-2", LIMIT);
    assert!(!data.closed_within(Duration::from_millis(700)), "the host closed the data connection under the client");
}

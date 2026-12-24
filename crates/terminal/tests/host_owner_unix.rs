//! Who may command and who may take the shells. Raw control and data connections against
//! an in-process host with real shells. Linux (`/proc`).
#![cfg(target_os = "linux")]

mod host_common;
mod temp_home;

use host_common::owner::*;
use host_common::{Control, Data, Host, pid_alive, size, spawn_message};
use temp_home::temp_home_env;
use terminal::protocol::{Message, Role};

/// A host, its window (`Open`) and two `/bin/sh` shells, 1 and 2.
fn window() -> (Host, Folder, Control, [u32; 2]) {
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    let pids = [owner.start_sh(&host, 1, &folder), owner.start_sh(&host, 2, &folder)];
    (host, folder, owner, pids)
}

fn assert_untouched(owner: &mut Control, pids: [u32; 2]) {
    let list = owner.sessions();
    assert_eq!(ids(&list), [1, 2]);
    assert!(pids.iter().all(|pid| pid_alive(*pid)), "a shell was ended");
}

/// The size the shell's terminal reports, asked through `data`.
fn stty(data: &mut Data, tag: &str) -> String {
    data.run(&format!("echo {tag}=$(stty size | tr ' ' x); echo {tag}-$((1+1))"), &format!("{tag}-2"))
}

// Bug: a second program says `Open` and becomes the owner, so the window's own commands are ignored or its shells
// end when that program goes.
#[test]
fn a_second_open_on_a_host_with_an_owner_is_closed_and_the_first_still_commands() {
    let (host, folder, mut owner, pids) = window();
    let mut intruder = Control::hello(&host, Role::Open);
    intruder.closed_without_a_word();
    assert_untouched(&mut owner, pids);
    owner.start_sh(&host, 3, &folder);
}

// Bug: any connection of the user ends, resizes or starts the window's programs: the host looks at no sender.
#[test]
fn a_command_from_a_connection_that_is_not_the_owner_is_not_obeyed_and_closes_it() {
    let (host, folder, mut owner, pids) = window();
    let mut data = Data::attach(&host, 1);
    assert!(stty(&mut data, "before").contains("before=24x80"));
    let commands = [
        spawn_message(9, "/bin/sh", folder.path(), temp_home_env(folder.path())),
        Message::Resize { session: 1, size: size(100, 30) },
        Message::End { session: 1 },
        Message::EndAll,
    ];
    for role in [Role::Inspect, Role::Attach] {
        for command in &commands {
            let mut other = Control::open(&host, role);
            other.send(command);
            assert!(other.closed_by_host(), "{role:?} {command:?}: the connection stays open");
            assert_untouched(&mut owner, pids);
        }
    }
    let mut inspect = Control::open(&host, Role::Inspect);
    inspect.send(&Message::Take);
    assert!(inspect.closed_by_host(), "a Take of an Inspect connection is not refused");
    assert_untouched(&mut owner, pids);
    assert!(stty(&mut data, "after").contains("after=24x80"), "an intruder's Resize was obeyed");
}

// Bug: saying `Hello { Attach }` or asking already moves the ownership, so an adopter that gives up before `Take`
// (it could not talk to the host) has taken the shells from a window that lives, and they end with its connection.
#[test]
fn an_adopter_that_only_asks_and_leaves_changes_nothing() {
    let (host, folder, mut owner, pids) = window();
    let mut data = Data::attach(&host, 1);
    {
        let mut adopter = Control::open(&host, Role::Attach);
        assert_eq!(ids(&adopter.sessions()), [1, 2]);
    }
    assert_untouched(&mut owner, pids);
    owner.start_sh(&host, 3, &folder);
    data.run("echo still-$((1+1))", "still-2");
    // `start_sh` and `sessions` skip other messages, so ask once more and look at every frame.
    owner.send(&Message::AskSessions);
    match owner.next() {
        Some(Message::Sessions(_)) => {}
        other => panic!("the owner was told something: {other:?}"),
    }
}

// Bug: a repeated `Take`, or one from the owner itself, is treated as an owner's loss or ends every shell.
#[test]
fn a_take_from_the_present_owner_is_answered_and_changes_nothing() {
    let (host, folder, mut owner, pids) = window();
    let mut data = Data::attach(&host, 1);
    assert_eq!(ids(&owner.take(&host)), [1, 2]);
    data.run("echo by-open-$((1+1))", "by-open-2");
    assert_untouched(&mut owner, pids);

    let mut taker = Control::open(&host, Role::Attach);
    assert_eq!(ids(&taker.take(&host)), [1, 2]);
    let mut data = Data::attach(&host, 1);
    for _ in 0..2 {
        assert_eq!(ids(&taker.take(&host)), [1, 2]);
    }
    data.run("echo twice-$((1+1))", "twice-2");
    assert_untouched(&mut taker, pids);
    taker.start_sh(&host, 3, &folder);
}

// Bug: a data connection is served to whoever names a session, so the old window goes on typing into (and reading)
// the programs the new window has taken.
#[test]
fn a_data_connection_that_does_not_name_the_owner_is_closed_with_nothing_sent() {
    let (host, _folder, owner, pids) = window();
    let old = owner.connection;
    let refused = |session, number| {
        let mut stream = raw_data(&host, session, number);
        let got = read_to(&mut stream, None);
        assert!(got.is_empty(), "number {number}: the host sent {} bytes", got.len());
    };
    refused(1, old + 1000);
    let mut taker = Control::open(&host, Role::Attach);
    refused(1, taker.connection);
    taker.take(&host);
    refused(1, old);
    Data::attach(&host, 1).run("echo new-$((1+1))", "new-2");
    assert_untouched(&mut taker, pids);
}

// Bug: the old window had spawned a shell and connects its data connection after the `Take`: served, it replaces the
// new window's connection (`Shell::attach` closes the older one), and the new tab is dead for ever.
#[test]
fn a_late_data_connection_of_the_former_owner_does_not_replace_the_takers() {
    let (host, _folder, owner, _pids) = window();
    let old = owner.connection;
    let mut taker = Control::open(&host, Role::Attach);
    taker.take(&host);
    let mut data = Data::attach(&host, 2);
    data.run("echo first-$((1+1))", "first-2");
    let mut late = raw_data(&host, 2, old);
    assert!(read_to(&mut late, None).is_empty(), "the late connection was served");
    data.run("echo after-$((1+1))", "after-2");
}

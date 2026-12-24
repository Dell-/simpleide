//! A shell that ends while nothing is attached is held for the attach, and one that was told
//! to end never is. Linux (`/proc`).
#![cfg(target_os = "linux")]

mod host_common;
mod temp_home;

use std::time::{Duration, Instant};

use host_common::owner::*;
use host_common::{Control, Data, Host, LIMIT, find, pid_alive};
use terminal::protocol::{Message, Role};

/// Long enough for a message that was on its way to arrive.
const QUIET: Duration = Duration::from_millis(500);

/// A window with one shell, `quick`, that printed `last-words` and ended with status 7 before any data connection,
/// and that the host has seen.
fn ended() -> (Host, Folder, Control, u32) {
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    let quick = folder.script("quick", "echo last-$((1+1))-words\nexit 7");
    let pid = owner.start_script(&host, 1, &folder, &quick);
    wait_reaped(pid);
    (host, folder, owner, pid)
}

/// The shell is held: listed, and no `Exited` for it.
fn assert_held(owner: &mut Control) {
    owner.silent_for(QUIET);
    assert_eq!(ids(&owner.sessions()), [1]);
}

fn assert_gone(owner: &mut Control, session: u32) {
    assert!(owner.sessions().iter().all(|info| info.id != session), "session {session} is still listed");
}

// Bug: the host drops a shell at its end, so a build's last output is lost over a restart and a quick command reads
// as a failed start.
#[test]
fn a_shell_that_ends_before_its_data_connection_keeps_its_output_and_then_reports() {
    let (host, _folder, mut owner, _pid) = ended();
    assert_held(&mut owner);
    let mut stream = raw_data(&host, 1, owner.connection);
    read_attached(&mut stream, 1);
    let got = read_to(&mut stream, None);
    assert!(find(&got, b"last-2-words").is_some(), "{:?}", String::from_utf8_lossy(&got));
    assert_eq!(owner.exited(), (1, 7));
    assert_gone(&mut owner, 1);
}

// Bug: an ended shell is held for ever when the owner ends it instead of attaching.
#[test]
fn end_for_a_held_shell_reports_it_and_frees_it() {
    let (_host, _folder, mut owner, _pid) = ended();
    assert_held(&mut owner);
    owner.send(&Message::End { session: 1 });
    assert_eq!(owner.exited(), (1, 7));
    assert_gone(&mut owner, 1);
}

// Bug: a held shell keeps a host alive after its owner has gone.
#[test]
fn a_held_shell_does_not_keep_a_host_without_an_owner() {
    let (host, _folder, mut owner, _pid) = ended();
    assert_held(&mut owner);
    drop(owner);
    assert!(host.finished_within(LIMIT), "run did not return");
}

/// How a shell is told to end.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Told {
    End,
    EndAll,
    Stop,
}

/// A shell that outlives its hang-up is told to end, then loses its data connection (a closed tab), then ends.
fn a_shell_told_to_end_is_not_held(told: Told) {
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    owner.start_script(&host, 1, &folder, &folder.stubborn("one"));
    folder.wait_file("ready-one");
    let mut data = raw_data(&host, 1, owner.connection);
    read_attached(&mut data, 1);
    match told {
        Told::End => owner.send(&Message::End { session: 1 }),
        Told::EndAll => owner.send(&Message::EndAll),
        Told::Stop => host.stop.request(),
    }
    folder.wait_file("hup-one");
    close_and_wait(&mut data);
    let ending = Instant::now();
    folder.touch("go");
    if told == Told::Stop {
        // The stop's own bound is 2.5 s, which a held shell would use up.
        assert!(host.finished_within(Duration::from_secs(2)), "run waited for a shell that had ended");
        assert!(ending.elapsed() < Duration::from_secs(2));
        // The owner is told by the end of the connection that the host went, not the shell by itself.
        let exited = std::iter::from_fn(|| owner.next()).find(|message| matches!(message, Message::Exited { .. }));
        assert!(exited.is_none(), "{exited:?}");
    } else {
        assert_eq!(owner.exited().0, 1);
        assert_gone(&mut owner, 1);
    }
}

// Bug: a closed tab is held for ever: its `Exited` never comes, a window close waits its full bound, a later window
// brings the terminal back.
#[test]
fn a_shell_ended_by_end_is_reported_though_nothing_is_attached() {
    a_shell_told_to_end_is_not_held(Told::End);
}

#[test]
fn a_shell_ended_by_end_all_is_reported_though_nothing_is_attached() {
    a_shell_told_to_end_is_not_held(Told::EndAll);
}

#[test]
fn a_requested_stop_returns_when_its_detached_shells_have_ended() {
    a_shell_told_to_end_is_not_held(Told::Stop);
}

// Bug: the slot of a closed terminal is not freed, so the 129th terminal of a window's life is refused.
#[test]
fn after_128_shells_ended_this_way_the_next_spawn_is_obeyed() {
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    for session in 1..=128 {
        let name = format!("s{session}");
        owner.start_script(&host, session, &folder, &folder.stubborn(&name));
    }
    for session in 1..=128 {
        folder.wait_file(&format!("ready-s{session}"));
    }
    for session in 1..=128 {
        owner.send(&Message::End { session });
    }
    for session in 1..=128 {
        folder.wait_file(&format!("hup-s{session}"));
    }
    folder.touch("go");
    for _ in 1..=128 {
        owner.exited();
    }
    owner.start_sh(&host, 129, &folder);
}

// Bug: a `Take` right after an `End` lists the ending shell, so a terminal the user closed comes back as a tab of the
// new window; or its `Exited` arrives before the list, for a session the taker does not know.
#[test]
fn a_take_does_not_list_a_shell_that_is_ending() {
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    let other = owner.start_sh(&host, 1, &folder);
    owner.start_script(&host, 2, &folder, &folder.stubborn("two"));
    folder.wait_file("ready-two");
    let mut taker = Control::open(&host, Role::Attach);
    owner.send(&Message::End { session: 2 });
    folder.wait_file("hup-two");
    // `take` requires `Sessions` as the first frame.
    let list = taker.take(&host);
    assert_eq!(ids(&list), [1]);
    assert_eq!(list[0].shell_pid, other);
    folder.touch("go");
    assert_eq!(taker.exited().0, 2);
    assert!(pid_alive(other));
}

// Bug: the data connection a `Take` shut still counts as attached, so a shell that ends before the taker attaches is
// dropped and its last output lost. The former owner's data thread is stuck writing to a program that reads
// nothing, so it cannot have noticed the shut connection.
#[test]
fn after_a_take_a_shell_that_ends_before_the_takers_attach_is_held() {
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    let deaf = folder.script(
        "deaf",
        "stty raw -echo\ntouch ready\nwhile [ ! -e go ]; do sleep 0.02; done\necho last-$((1+1))-words\ntouch printed\nexec sleep 1000",
    );
    let pid = owner.start_script(&host, 1, &folder, &deaf);
    folder.wait_file("ready");
    let mut old = raw_data(&host, 1, owner.connection);
    read_attached(&mut old, 1);
    fill(&mut old, &[b'a'; 4096]);
    let mut taker = Control::open(&host, Role::Attach);
    taker.take(&host);
    folder.touch("go");
    folder.wait_file("printed");
    rustix::process::kill_process(rustix::process::Pid::from_raw(pid as i32).unwrap(), rustix::process::Signal::KILL)
        .unwrap();
    wait_reaped(pid);
    assert_eq!(ids(&taker.sessions()), [1], "the shell was dropped");
    let mut data = raw_data(&host, 1, taker.connection);
    read_attached(&mut data, 1);
    let got = read_to(&mut data, None);
    assert!(find(&got, b"last-2-words").is_some(), "the last output is lost");
    assert_eq!(taker.exited(), (1, 128 + 9));
}

// Bug: the shell's end takes its relay lock while it holds the registry's, and the relay lock is held by the write
// to a client that does not read: the whole host stands still.
#[test]
fn a_shell_that_ends_behind_a_client_that_does_not_read_stalls_nobody() {
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    let flood = folder.script("flood", "exec yes");
    let flooding = owner.start_script(&host, 1, &folder, &flood);
    owner.start_sh(&host, 2, &folder);
    let mut stuck = raw_data(&host, 1, owner.connection);
    read_attached(&mut stuck, 1);
    wait_blocked(flooding);
    rustix::process::kill_process(
        rustix::process::Pid::from_raw(flooding as i32).unwrap(),
        rustix::process::Signal::KILL,
    )
    .unwrap();
    wait_reaped(flooding);
    owner.send(&Message::AskRunning { session: 2, question: 3 });
    owner.wait_for("Running", |m| matches!(m, Message::Running { session: 2, question: 3, .. }).then_some(()));
    owner.sessions();
}

// Bug: a shell that ends while its first attach is still being written loses its last line, or reports its end twice
// or never. The log is larger than the sockets' buffers, so the attach cannot finish before the client reads.
#[test]
fn a_shell_that_ends_while_its_first_attach_is_written_loses_nothing_and_reports_once() {
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    let big = folder.script(
        "big",
        "head -c 1000000 /dev/zero | tr '\\0' x\ntouch filled\nwhile [ ! -e go ]; do sleep 0.02; done\necho last-$((1+1))-words\nexit 0",
    );
    let pid = owner.start_script(&host, 1, &folder, &big);
    folder.wait_file("filled");
    let mut slow = raw_data(&host, 1, owner.connection);
    read_attached(&mut slow, 1);
    folder.touch("go");
    wait_reaped(pid);
    let got = read_to(&mut slow, Some("last-2-words"));
    assert!(find(&got, b"last-2-words").is_some(), "the last line is lost");
    assert_eq!(owner.exited(), (1, 0));
    owner.silent_for(QUIET);
}

/// A program in front that ignores the hang-up, in a shell that does not, and the way its shell is then ended.
fn a_program_that_ignores_the_hang_up_is_gone_when_the_end_is_reported(told: Option<Told>) {
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    owner.start_sh(&host, 1, &folder);
    let mut data = Data::attach(&host, 1);
    data.send("sh -c 'trap \"\" HUP; echo $$ > program; exec sleep 1000'\n");
    let mut program = 0;
    wait_until("the program's pid", || {
        program = String::from_utf8_lossy(&folder.read("program")).trim().parse().unwrap_or(0);
        program != 0
    });
    host.track(program);
    match told {
        Some(Told::Stop) => {
            host.stop.request();
            assert!(host.finished_within(LIMIT), "run did not return");
        }
        Some(_) => {
            owner.send(&Message::End { session: 1 });
            assert_eq!(owner.exited().0, 1);
        }
        None => {
            drop(owner);
            assert!(host.finished_within(LIMIT), "run did not return");
        }
    }
    // At once: the helper ends with `run`, and nothing would be left to kill the program.
    assert!(!pid_alive(program), "the program outlives the report");
}

// Bug: the helper exits before the kill, and a program that ignores the hang-up runs on with no window.
#[test]
fn a_host_whose_owner_is_lost_returns_only_when_such_a_program_is_gone() {
    a_program_that_ignores_the_hang_up_is_gone_when_the_end_is_reported(None);
}

#[test]
fn a_host_asked_to_stop_returns_only_when_such_a_program_is_gone() {
    a_program_that_ignores_the_hang_up_is_gone_when_the_end_is_reported(Some(Told::Stop));
}

#[test]
fn an_ended_terminal_is_reported_only_when_such_a_program_is_gone() {
    a_program_that_ignores_the_hang_up_is_gone_when_the_end_is_reported(Some(Told::End));
}

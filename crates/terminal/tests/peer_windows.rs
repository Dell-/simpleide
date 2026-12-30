//! Who is on the other end of the host's socket on a real Windows: the second layer behind the socket file's list.
#![cfg(all(windows, feature = "test-support"))]

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

use terminal::test_transport::{
    Listener, Stream, peer, same_sids, set_test_failing_call, test_group_in_force,
};

#[path = "windows_common/access.rs"]
mod access;

/// The socket a helper process connects to; without it the helper is a test that does nothing.
const SOCKET: &str = "TERMINAL_PEER_SOCKET";
/// The helper lowers itself to low integrity once it is connected: the list has admitted it by then.
const LOWERED: &str = "TERMINAL_PEER_LOWERED";

fn private_folder() -> PathBuf {
    static FOLDERS: AtomicU32 = AtomicU32::new(0);
    let home = std::env::temp_dir().join(format!("r{}", FOLDERS.fetch_add(1, Ordering::Relaxed)));
    access::private_folder(&home)
}

#[test]
fn helper_connects_and_says_whether_it_accepts_the_listener() {
    let Some(path) = std::env::var_os(SOCKET).map(PathBuf::from) else {
        return;
    };
    let mut client = Stream::connect(&path).expect("the helper connects");
    if std::env::var_os(LOWERED).is_some() {
        access::lower_this_process();
    }
    client.write_all(&[u8::from(peer(&client).is_ok())]).unwrap();
    // Alive until the other side has looked.
    let _ = client.read(&mut [0]);
}

/// What this process says of a helper that connected, the helper's process, and whether the helper accepted this one.
fn meet(lowered: bool) -> (Option<u32>, u32, bool) {
    let path = private_folder().join("s");
    let listener = Listener::bind(&path).unwrap();
    let mut helper = Command::new(std::env::current_exe().unwrap());
    helper.args(["--exact", "helper_connects_and_says_whether_it_accepts_the_listener", "--test-threads=1"]);
    helper.env(SOCKET, &path).stdout(Stdio::null());
    if lowered {
        helper.env(LOWERED, "1");
    }
    let mut helper = helper.spawn().unwrap();
    let mut accepted = listener.accept().unwrap();
    let mut accepts_us = [0];
    accepted.read_exact(&mut accepts_us).unwrap();
    let seen = peer(&accepted).ok().map(|(_, pid)| pid);
    drop(accepted);
    assert!(helper.wait().unwrap().success());
    (seen, helper.id(), accepts_us == [1])
}

#[test]
fn another_process_of_this_user_and_level_is_accepted_by_both_sides() {
    let (seen, helper, accepts_us) = meet(false);

    assert_eq!(seen, Some(helper));
    assert!(accepts_us);
}

// Bug: a sandboxed program of the user drives the shells, or an ordinary window adopts an elevated one's host. The
// helper is the lower side in one direction, this process the higher one in the other.
#[test]
fn a_peer_of_a_lower_level_and_one_of_a_higher_are_refused() {
    let (seen, _, accepts_us) = meet(true);

    assert_eq!(seen, None, "the lower peer");
    assert!(!accepts_us, "the higher peer");
}

// Bug: the peer's process is opened only at the look, when its number may be another program's.
#[test]
fn a_peer_whose_process_could_not_be_opened_at_the_accept_stays_refused() {
    let path = private_folder().join("s");
    let listener = Listener::bind(&path).unwrap();
    let _client = Stream::connect(&path).unwrap();

    set_test_failing_call(Some(0));
    let accepted = listener.accept();
    set_test_failing_call(None);

    assert!(peer(&accepted.unwrap()).is_err());
}

// Bug: one answer of the system is ignored: one of the two looks at a user or a level.
#[test]
fn any_one_failed_system_call_means_no_peer() {
    let (ours, _theirs) = Stream::pair_in(&private_folder()).unwrap();

    let refused = (0..100)
        .take_while(|&call| {
            set_test_failing_call(Some(call));
            let answer = peer(&ours);
            set_test_failing_call(None);
            answer.is_err()
        })
        .count();

    // A token and what it says, for the user, the level and the groups of both processes.
    assert_eq!(refused, 12);
}

// Bug: a group that a token holds only to deny counts as one of its rights.
#[test]
fn a_group_that_only_denies_is_not_in_force() {
    // The group Users, which every account is in.
    const USERS: &str = "S-1-5-32-545";
    let own = test_group_in_force(access::own_copy(None), USERS).unwrap();
    let denying = test_group_in_force(access::only_denying(USERS), USERS).unwrap();

    assert_eq!((own, denying), (true, false), "the own token, and one in which it only denies");
}

#[test]
fn another_users_sid_is_not_ours() {
    let ours = access::user_sid();

    assert!(same_sids(&ours, &ours));
    assert!(!same_sids(&ours, "S-1-5-18"), "the system's");
}

//! A `Spawn` that fails is answered at once by `NotStarted` with its reason. Linux.
#![cfg(unix)]

mod host_common;
mod temp_home;

use host_common::{Control, Host, spawn_message};
use temp_home::temp_home_env;
use terminal::protocol::{Message, NotStartedReason, Role};

// Bug: a failing shell gets no answer (the client waits for ever), or gets `Spawned` first (the client believes the
// shell runs), or an exit status in place of a reason, or the session stays listed.
#[test]
fn a_spawn_of_a_shell_that_cannot_start_is_answered_by_not_started_and_never_by_spawned() {
    let host = Host::start();
    let mut control = Control::open(&host, Role::Open);
    let dir = tempfile::tempdir().unwrap();
    control.send(&spawn_message(7, "/nonexistent/shell", dir.path(), temp_home_env(dir.path())));
    let answer = control.next();
    assert_eq!(answer, Some(Message::NotStarted { session: 7, reason: NotStartedReason::NotFound }));
    assert!(control.sessions().iter().all(|s| s.id != 7), "the failed session is not listed");
}

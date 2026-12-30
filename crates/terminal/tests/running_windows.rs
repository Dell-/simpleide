//! A terminal knows what runs in it, on a real Windows.
#![cfg(all(windows, feature = "test-support"))]

mod windows_common;

use terminal::{Foreground, Running, Session};
use windows_common::{cmd, enter, start, wait_for_text, wait_until};

/// The system names the file as it is on the disk, in whatever case.
fn is_ping(running: &Running) -> bool {
    matches!(running, Running::Front(Some(name)) if name.eq_ignore_ascii_case("ping"))
}

fn running(session: &Session) -> Running {
    session.foreground_probe().running()
}

#[test]
fn a_prompt_is_idle_and_a_program_is_named_until_it_is_interrupted() {
    let dir = tempfile::tempdir().unwrap();
    let (session, _events) = start(&cmd(), &["/d"], dir.path());
    wait_for_text(&session, ">");
    assert_eq!(running(&session), Running::Idle);
    assert_eq!(session.foreground_probe().foreground(), Foreground::Shell);

    enter(&session, "ping -t 127.0.0.1");

    wait_until("ping to be named", || is_ping(&running(&session)));
    assert!(matches!(session.foreground_probe().foreground(), Foreground::Program(Some(name)) if name.eq_ignore_ascii_case("ping")));

    session.write(vec![3]);

    wait_until("the prompt to be idle again", || running(&session) == Running::Idle);
    assert_eq!(session.foreground_probe().foreground(), Foreground::Shell);
}

#[test]
fn more_programs_than_the_first_look_has_room_for_are_still_seen() {
    let dir = tempfile::tempdir().unwrap();
    let (session, _events) = start(&cmd(), &["/d"], dir.path());

    enter(&session, "for /l %i in (1,1,70) do @start /b ping -n 300 127.0.0.1 >nul");
    enter(&session, "echo al^l started");
    wait_for_text(&session, "all started");

    assert!(is_ping(&running(&session)), "{:?}", running(&session));
}

//! The tabs that wait for the old window stop waiting once the process of its host has ended.

use workbench::record;

use super::host_gone::lost;
use super::waits::{in_old_window, unreachable_line};
use super::words::{after_the_first_second, click};
use super::*;

/// The time between two looks at the host's process, on the test's clock.
const LOOK: u64 = 10_000;

/// A new window whose kept tabs wait for the old one. `later` moves the recorded start off the host's.
fn waiting_tabs(user: &User, old: &Old, line: &StateLine, later: u64, cx: &mut TestAppContext) -> Fixture {
    let mut given = adopted(&unreachable_line(user, old, line), &[old.host], Duration::from_secs(20));
    given.alive[0].start += later;
    let new = window_only(cx, None);
    let take = adopt(&new, given, cx);
    open_folder(&new, &old.folder, cx);
    finish(&new, take, cx);
    new.wait_until("the kept tabs", cx, |new, cx| new.tabs(cx) == ["sh 1", "sh 2"]);
    new.wait_for_shells(cx);
    new
}

fn assert_both_say(new: &Fixture, says: fn(&str) -> [String; 2], cx: &mut TestAppContext) {
    for tab in ["sh 1", "sh 2"] {
        new.select_tab(tab, cx);
        assert_eq!(new.not_started(cx), Some(says(tab)));
    }
}

// Breaks (bug): tabs that promise terminals which have ended; a window that goes on waking for them.
#[gpui_kit::test]
fn waiting_tabs_say_their_terminals_ended_once_the_hosts_process_is_gone(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let new = waiting_tabs(&user, &old, &line, 0, cx);
    advance(cx, 6 * LOOK);
    assert_both_say(&new, in_old_window, cx);

    let start = record::process_start(old.host).unwrap();
    signal("-KILL", old.host);
    new.wait_until("the process to be gone", cx, |_, _| !record::same_process(old.host, start));
    advance(cx, LOOK);
    assert_both_say(&new, lost, cx);
    assert!(new.toasts(cx).is_empty(), "{:?}", new.toasts(cx));
    assert!(!looking(&new, cx));

    after_the_first_second(&new, cx);
    click(&new, "terminal-restart", cx);
    shell_of_tab(&new, &old.folder, "again", cx);
}

// Breaks (bug): another process under the host's pid taken for the host.
#[gpui_kit::test]
fn waiting_tabs_say_their_terminals_ended_when_the_hosts_pid_is_another_process(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let new = waiting_tabs(&user, &old, &line, 1, cx);

    advance(cx, LOOK);
    assert_both_say(&new, lost, cx);
    assert!(new.toasts(cx).is_empty(), "{:?}", new.toasts(cx));
    signal("-0", old.host);
}

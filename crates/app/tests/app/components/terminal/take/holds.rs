//! What the window says it holds, asked for its record while it works.

use contract::KeptState;

use super::late::{stay_knowing, take_host};
use super::*;

pub(super) fn held(app: &Fixture, cx: &mut TestAppContext) -> Option<KeptState> {
    cx.update(|cx| (WINDOW_STATE.state)(app.app.read(cx).parts(), cx))
}

fn line(held: &KeptState) -> StateLine {
    StateLine::decode(&held.text).expect("a line")
}

// Breaks (bug): a record that differs from what a restart hands over; terminals that fall silent at the first write.
#[gpui_kit::test]
fn the_state_is_what_save_would_write_and_asking_silences_nothing(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (_guard, folder) = dir();
    let app = window_only(cx, None);
    assert_eq!(held(&app, cx), None);
    open_folder(&app, &folder, cx);
    app.wait_for_shells(cx);

    let first = held(&app, cx).expect("a state");
    assert_eq!(held(&app, cx), Some(first.clone()));
    assert_eq!(first.processes, user.hosts());

    let _link = take_host(&user, &line(&first));
    app.wait_until("the tab to say so", cx, |app, cx| {
        advance(cx, 10);
        app.not_started(cx) == Some(super::super::host_gone::taken("sh 1"))
    });
    assert_eq!(held(&app, cx), None, "another window's host is not this window's");
}

// Breaks (bug): a record of the same window that names less than `save`.
#[gpui_kit::test]
fn with_one_link_the_state_and_the_saved_line_are_one(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, _line) = two_tabs(&user, cx);
    let asked = held(&old.app, cx);
    let saved = cx.update(|cx| (WINDOW_STATE.save)(&keeps(), old.app.app.read(cx).parts(), cx));
    assert_eq!(asked, saved);
}

// Breaks (bug): a look at the state that drops what `save` noted, so a window is never told of a late take.
#[gpui_kit::test]
fn a_window_that_stayed_knowing_still_closes_after_its_state_was_asked(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    stay_knowing(&old.app, cx);
    assert!(held(&old.app, cx).is_some());
    let _link = take_host(&user, &line);
    old.app.wait_closed(cx);
}

// Breaks (bug): "none" for a window whose kept tabs wait, or a whole state refused for one of them.
#[gpui_kit::test]
fn a_tab_that_waits_for_an_unanswered_take_is_not_named_and_one_with_a_shell_is(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let stopped = Stopped::pid(old.host);
    let new = window_only(cx, None);
    let take = adopt(&new, adopted(&line.encode(), &[old.host], Duration::from_millis(2500)), cx);
    open_folder(&new, &old.folder, cx);
    assert_eq!(held(&new, cx), None);

    new.click("new-terminal", cx);
    let shell = shell_of_tab(&new, &old.folder, "own", cx);
    let held = held(&new, cx).expect("a state");
    let named: Vec<u32> = self::line(&held).sessions.iter().map(|session| session.shell_pid).collect();
    assert_eq!(named, [shell]);
    assert_ne!(held.processes, [old.host]);
    finish(&new, take, cx);
    drop(stopped);
}

// Breaks (bug): a tab left out between the take's answer and its attach, so the record names fewer terminals.
#[gpui_kit::test]
fn a_tab_that_waits_only_for_its_attach_is_named_with_its_label(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let stopped = Stopped::pid(old.host);
    let (new, take) = given(&old, &line, cx);
    drop(stopped);
    // Real time only: the test's tasks do not run, so no tab has heard of its attach.
    let since = Instant::now();
    let held = loop {
        if let Some(held) = held(&new, cx) {
            break held;
        }
        assert!(since.elapsed() < Duration::from_secs(10), "no state");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(sessions(&self::line(&held)), sessions(&line));
    finish(&new, take, cx);
}

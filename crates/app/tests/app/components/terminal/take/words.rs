//! What a kept terminal that waits, was not kept or is not back says in its tab, and what its buttons and keys do.

use super::giving_up::{BOTH, ONE, not_back, until_told};
use super::slow::{Data, Relay, assert_attached, beside, session_of};
use super::waits::assert_info;
use super::*;
use crate::components::terminal::host_gone::taken as taken_lines;

fn bringing_back(tab: &str, back: &str) -> [String; 2] {
    [format!("Bringing back {tab}\u{2026}"), format!("Its programs keep running.{back}")]
}

// Breaks (bug): words that flash at every restart; a count of one terminal; a strip that restarts a shell that is
// waited for.
#[gpui_kit::test]
fn a_waiting_tab_shows_a_spinner_after_200_ms_and_its_lines_after_1_s(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let stopped = Stopped::pid(old.host);
    let (new, take) = given(&old, &line, cx);
    new.wait_until("the kept tabs", cx, |new, cx| new.tabs(cx) == ["sh 1", "sh 2"]);
    new.frame(cx);
    assert!(!new.shows("terminal-spinner", cx));

    for (millis, spinner) in [(200, true), (700, true)] {
        advance(cx, millis);
        new.frame(cx);
        assert_eq!(new.shows("terminal-spinner", cx), spinner);
        assert_eq!(new.bringing_back(cx), None);
        assert!(!new.shows("terminal-waiting-state", cx));
    }
    advance(cx, 100);
    new.frame(cx);
    assert_eq!(new.bringing_back(cx), Some(bringing_back("sh 2", " 0 of 2 terminals are back.")));
    for id in ["terminal-spinner", "terminal-waiting-state", "terminal-waiting-count"] {
        assert!(new.shows(id, cx), "{id}");
    }
    let restart = &new.first_strip(cx).actions[0];
    assert!(restart.disabled);
    assert_eq!(restart.tooltip, "Restart Terminal: the terminal is starting");
    assert!(!new.shows("terminal-close", cx) && !new.shows("terminal-try-again", cx));

    drop(stopped);
    finish(&new, take, cx);
}

#[gpui_kit::test]
fn one_waiting_terminal_is_not_counted(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let old = old_window(&user, cx);
    let line = line_of(&old.app, cx);
    let stopped = Stopped::pid(old.host);
    let (new, take) = given(&old, &line, cx);
    new.wait_until("the kept tab", cx, |new, cx| new.tabs(cx) == ["sh 1"]);
    new.frame(cx);
    advance(cx, 1000);
    new.frame(cx);
    assert_eq!(new.bringing_back(cx), Some(bringing_back("sh 1", "")));
    drop(stopped);
    finish(&new, take, cx);
}

// Breaks (bug): a count that stays where it was when another terminal came back.
#[gpui_kit::test]
fn the_count_of_a_waiting_tab_holds_the_terminals_that_are_back(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let relay = Relay::new(&user, &line);
    relay.refuse_only(session_of(&line, "sh 2").0);
    let (new, take) = relay.given(&old, Duration::from_secs(20), cx);
    relay.hold_take(false);
    finish(&new, take, cx);
    beside(&new, Duration::from_millis(1500), cx);
    new.select_tab_that_waits("sh 2", cx);
    assert_eq!(new.bringing_back(cx), Some(bringing_back("sh 2", " 1 of 2 terminals are back.")));
}

pub(super) fn click(app: &Fixture, id: &'static str, cx: &mut TestAppContext) {
    app.frame(cx);
    press(app, id, cx);
    app.frame(cx);
}

/// Past the time in which a button that was just shown takes no press.
pub(super) fn after_the_first_second(app: &Fixture, cx: &mut TestAppContext) {
    app.frame(cx);
    advance(cx, 1000);
    app.frame(cx);
}

// Breaks (bug): a tab that says what to do and offers nothing; a press meant for what stood there before; a key for
// the shell that presses a button; a question before a shell is started where none lives.
#[gpui_kit::test]
fn a_lost_terminals_buttons_restart_and_close_it_and_take_no_press_in_their_first_second(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let (new, take) = given_alive(&old, &line.encode(), &[], cx);
    finish(&new, take, cx);
    assert_both_tabs_lost(&new, cx);

    let (restart, close) = (new.rect("terminal-restart", cx), new.rect("terminal-close", cx));
    let ways = new.rect("terminal-not-started-ways", cx);
    assert_eq!((restart.3, close.3, close.1), (28., 28., restart.1));
    assert_eq!(restart.1 - (ways.1 + ways.3), 14.);
    assert_eq!(close.0 - (restart.0 + restart.2), 12.);
    assert!(!new.shows("terminal-try-again", cx));

    click(&new, "terminal-close", cx);
    advance(cx, 990);
    click(&new, "terminal-restart", cx);
    assert_eq!(new.tabs(cx), ["sh 1", "sh 2"]);
    assert!(new.not_started(cx).is_some(), "taken in the first second");

    advance(cx, 10);
    new.frame(cx);
    new.press_enter(cx);
    assert!(new.not_started(cx).is_some(), "a button had the focus by itself");
    new.keys("tab", cx);
    new.press_enter(cx);
    new.wait_for_shell_view(cx);
    assert!(new.window_lines(cx).is_none() && new.tab_lines(cx).is_none(), "a question");
    assert_eq!(new.tabs(cx), ["sh 1", "sh 2"]);

    new.select_tab("sh 1", cx);
    after_the_first_second(&new, cx);
    click(&new, "terminal-close", cx);
    new.wait_until("the tab to close", cx, |new, cx| new.tabs(cx) == ["sh 2"]);
}

// Breaks (bug): a Try Again that does nothing or tries every terminal; keys of a given-up tab that reach the shell
// later; a Close Terminal that ends a program without its question.
#[gpui_kit::test]
fn a_given_up_terminals_buttons_try_it_again_and_ask_before_they_close_it(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let relay = Relay::new(&user, &line);
    relay.data(Data::Refuse);
    let (new, take) = relay.given(&old, Duration::from_secs(20), cx);
    relay.hold_take(false);
    finish(&new, take, cx);
    until_told(&new, BOTH, cx);
    assert_info(&new, cx);

    new.select_tab_that_waits("sh 1", cx);
    assert_eq!(new.not_started(cx), Some(not_back("sh 1")));
    assert!(!new.shows("terminal-restart", cx));
    new.run("touch typed", cx);
    click(&new, "terminal-try-again", cx);
    assert_eq!(new.not_started(cx), Some(not_back("sh 1")), "taken in the first second");
    after_the_first_second(&new, cx);
    new.keys("tab", cx);
    new.press_enter(cx);
    new.frame(cx);
    assert_eq!(new.not_started(cx), None);
    assert_eq!(new.bringing_back(cx), Some(bringing_back("sh 1", " 0 of 2 terminals are back.")));
    until_told(&new, ONE, cx);
    new.run("touch held", cx);

    new.select_tab_that_waits("sh 2", cx);
    after_the_first_second(&new, cx);
    click(&new, "terminal-close", cx);
    new.wait_until("the close's question", cx, |new, cx| new.tab_lines(cx).is_some());
    let shell = session_of(&line, "sh 2").1;
    signal("-0", shell);
    click(&new, "close-confirm-accept", cx);
    new.wait_until("the close", cx, |new, cx| new.tabs(cx) == ["sh 1"]);
    wait_until_gone(shell, Duration::from_secs(5));

    relay.data(Data::Pass);
    assert_attached(&new, &old, &line, &["sh 1"], cx);
    new.wait_until("what was typed", cx, |_, _| old.folder.join("held").exists());
    assert!(!old.folder.join("typed").exists());
}

/// A window whose tabs still wait when the next window takes their shells; `over` before the take, or after it.
fn a_waiting_tab_of_a_taken_window(over_first: bool, cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let relay = Relay::new(&user, &line);
    relay.data(Data::Refuse);
    let (new, take) = relay.given(&old, Duration::from_secs(20), cx);
    relay.hold_take(false);
    finish(&new, take, cx);
    let kept = line_of(&new, cx);
    let over = |cx: &mut TestAppContext| {
        cx.update(|cx| new.app.update(cx, |window, cx| (WINDOW_STATE.over)(window.parts(), Over::Ended, cx)))
    };
    if over_first {
        over(cx);
    }

    let (next, take) = relay.given_line(&kept, &old, Duration::from_secs(20), cx);
    relay.hold_take(false);
    finish(&next, take, cx);
    new.wait_until("the shells to be taken", cx, taken);
    beside(&new, Duration::from_millis(1500), cx);
    assert_eq!(new.toasts(cx), []);
    if !over_first {
        assert_eq!(starting(&new, cx), 2, "told while the shells are handed over");
        over(cx);
    }
    for tab in ["sh 1", "sh 2"] {
        new.select_tab_that_waits(tab, cx);
        assert_eq!(new.not_started(cx), Some(taken_lines(tab)));
    }
    assert_eq!(new.toasts(cx), []);
}

// Breaks (bug): "did not start" and its notice for a terminal another program took.
#[gpui_kit::test]
fn a_waiting_tab_of_a_taken_window_says_it_was_taken(cx: &mut TestAppContext) {
    a_waiting_tab_of_a_taken_window(true, cx);
}

// Breaks (bug): a window that is handing its shells over tells of them.
#[gpui_kit::test]
fn a_waiting_tab_says_nothing_until_the_hand_over_is_over(cx: &mut TestAppContext) {
    a_waiting_tab_of_a_taken_window(false, cx);
}

impl Fixture {
    /// `select_tab` waits for every terminal's shell, which these tabs do not get at once.
    fn select_tab_that_waits(&self, name: &str, cx: &mut TestAppContext) {
        let tab = self.numbered("tab", name, cx);
        cx.update_window(self.window.into(), |_, window, cx| window.click(tab, cx)).unwrap();
        cx.run_until_parked();
        self.frame(cx);
    }
}

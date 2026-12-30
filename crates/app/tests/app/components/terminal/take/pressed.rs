//! Try Again in the new window takes the terminals that wait for the old window.

use super::giving_up::{BOTH as NOT_BACK, NOT_SOONER, press_try_again, three_tabs, until_told};
use super::owners::{mark, owner, owners, set};
use super::slow::{Relay, assert_attached, close_waiting, session_of, wait_for_names};
use super::waits::{in_old_window, unreachable_line};
use super::words::{after_the_first_second, click};
use super::*;

/// Long enough for what a test does while the tabs still wait for the first take.
pub(super) const FIRST_TAKE: Duration = Duration::from_secs(6);
const BOTH: &str = "2 terminals are still in the old window: the terminals' background process did not answer.";

fn one(tab: &str) -> String {
    format!("{tab} is still in the old window: the terminals' background process did not answer.")
}

fn notice(title: &str) -> (String, String, Vec<String>) {
    let detail = "The computer may be overloaded, or that process may be stuck. Try Again moves them here, and the \
                  old window closes.";
    (title.into(), detail.into(), vec!["Try Again".into()])
}

pub(super) fn through(relay: &Relay) -> Adopted {
    adopted(&relay.line.encode(), &[std::process::id()], FIRST_TAKE)
}

/// A new window whose first take failed with nothing moved, as the host did not answer, while a later one can
/// succeed. `meanwhile` is done while the tabs still wait for the first one. Returns the tabs the takes added, which
/// no panel shows.
pub(super) fn waiting(
    old: &Old,
    given: Adopted,
    cx: &mut TestAppContext,
    meanwhile: impl FnOnce(&Fixture, &mut TestAppContext),
) -> (Fixture, Rc<Added>) {
    let names: &[&str] = if StateLine::decode(&given.text).expect("a line").sessions.len() == 2 {
        &["sh 1", "sh 2"]
    } else {
        &["sh 1", "sh 2", "sh 3"]
    };
    let stopped = Stopped::pid(old.host);
    let new = window_only(cx, None);
    let until = given.until;
    let added = Rc::new(Added::default());
    let (ports, placement) = (new.ports(cx), Placement::new(added.clone()));
    let take = cx.update(|cx| {
        new.app.update(cx, |window, cx| (WINDOW_STATE.adopt)(given, window.parts(), &ports, placement, cx))
    });
    open_folder(&new, &old.folder, cx);
    wait_for_names(&new, names, cx);
    meanwhile(&new, cx);
    std::thread::sleep(until.saturating_duration_since(Instant::now()));
    finish(&new, take, cx);
    new.wait_for_shells(cx);
    drop(stopped);
    (new, added)
}

/// The target of the terminal `label`, of those that have or wait for a shell.
fn target(app: &Fixture, label: &str, cx: &mut TestAppContext) -> contract::TerminalTarget {
    let terminals = app.ports(cx).terminals;
    let rows = cx.update(|cx| terminals.list(cx).unwrap());
    rows.into_iter().find(|row| row.label == label).expect(label).target
}

// Breaks (bug): terminals that can never be brought over; a take nobody asked for, or by a key that was meant for the
// shell; an agent that reads or types in what the user made their own in the old window; an old command run again.
#[gpui_kit::test]
fn try_again_in_a_tab_takes_every_waiting_terminal(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, mut line) = two_tabs(&user, cx);
    set(&mut line, 0, "codex", Hand::Agent);
    let relay = Relay::new(&user, &line);
    let (new, _added) = waiting(&old, through(&relay), cx, |new, cx| {
        press(new, "terminal-waiting", cx);
        new.run("touch typed", cx);
        let (terminals, agents) = (new.ports(cx).terminals, target(new, "sh 1", cx));
        cx.update(|cx| terminals.paste(&agents, "touch pasted", cx)).unwrap();
        cx.update(|cx| terminals.enter(&agents, cx)).unwrap();
    });
    assert_eq!(new.toasts(cx), [notice(BOTH)]);
    advance(cx, 60_000);
    let terminals = new.ports(cx).terminals;
    assert_eq!(cx.update(|cx| terminals.list(cx).unwrap()).len(), 0);
    assert_eq!(relay.takes(), 0, "a take without a press");

    // Shown anew: its button's first second starts now.
    new.select_tab("sh 1", cx);
    new.select_tab("sh 2", cx);
    assert_eq!(new.not_started(cx), Some(in_old_window("sh 2")));
    assert!(!new.shows("terminal-close", cx));
    click(&new, "terminal-try-again", cx);
    advance(cx, 990);
    new.keys("tab", cx);
    new.press_enter(cx);
    assert_eq!(new.not_started(cx), Some(in_old_window("sh 2")), "taken in the first second");

    relay.hold_take(true);
    after_the_first_second(&new, cx);
    click(&new, "terminal-try-again", cx);
    assert_eq!((starting(&new, cx), new.toasts(cx)), (2, vec![]));
    assert!(!new.shows("terminal-try-again", cx), "a button for a second take");
    let users = [owner("sh 1", "", false), owner("sh 2", "", false)];
    assert_eq!(owners(&new, cx), users, "from the press on, while the tabs still wait");
    new.wait_until("the take", cx, |_, _| relay.takes() == 1);

    relay.hold_take(false);
    new.wait_until("the attaches", cx, |new, cx| {
        advance(cx, 10);
        starting(new, cx) == 0
    });
    assert_eq!(owners(&new, cx), users);
    advance(cx, 1100);
    assert_eq!(mark(&new, "sh 1", cx), None);
    assert_attached(&new, &old, &line, &["sh 1", "sh 2"], cx);
    for file in ["typed", "pasted"] {
        assert!(!old.folder.join(file).exists(), "{file}");
    }
    assert_eq!(sessions(&line_of(&new, cx)), sessions(&line));
    assert_eq!((new.toasts(cx), relay.takes()), (vec![], 1));
    assert_eq!(user.hosts(), [old.host]);
    old.app.wait_until("the shells to be taken", cx, taken);
}

// Breaks (bug): a shell left on no tab; a tab closed before the take failed that ends its program at a later take, or
// that comes back as an agent's.
#[gpui_kit::test]
fn try_again_in_the_notice_brings_back_the_tabs_closed_before_it_too(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, mut line) = three_tabs(&user, cx);
    set(&mut line, 0, "codex", Hand::Agent);
    line.sessions[0].given = true;
    let relay = Relay::new(&user, &line);
    let (new, added) = waiting(&old, through(&relay), cx, |new, cx| {
        close_waiting(new, "sh 1", cx);
    });
    assert_eq!(new.toasts(cx), [notice(BOTH)]);
    new.close_tab("sh 2", cx);
    assert!(new.tab_lines(cx).is_none(), "a question for a tab without a shell");
    assert_eq!(new.toasts(cx), [notice(&one("sh 3"))]);

    press_try_again(&new, &one("sh 3"), cx);
    let terminals = new.ports(cx).terminals;
    let kept: Vec<_> = ["sh 1", "sh 2", "sh 3"].map(|tab| (tab.to_string(), Some(session_of(&line, tab).1))).into();
    new.wait_until("the three shells", cx, |_, cx| {
        advance(cx, 10);
        let rows = cx.update(|cx| terminals.list(cx).unwrap());
        let mut shells: Vec<_> = rows.into_iter().map(|row| (row.label, row.shell_pid)).collect();
        shells.sort();
        shells == kept
    });
    assert_eq!(added.0.borrow().len(), 2);
    assert_eq!(owners(&new, cx), ["sh 1", "sh 2", "sh 3"].map(|tab| owner(tab, "", false)));
    assert_eq!(sessions(&line_of(&new, cx)), sessions(&line));
    assert_eq!((new.toasts(cx), relay.takes()), (vec![], 1));
}

// Breaks (bug): a take that fails once more and leaves a spinner, or nothing that says so.
#[gpui_kit::test]
fn a_take_that_fails_again_keeps_every_tab_waiting_and_says_so_once(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let (new, take) = given_alive(&old, &unreachable_line(&user, &old, &line), &[old.host], cx);
    finish(&new, take, cx);
    new.wait_until("the kept tabs", cx, |new, cx| new.tabs(cx) == ["sh 1", "sh 2"]);
    new.wait_for_shells(cx);

    for by_the_notice in [true, false] {
        if by_the_notice {
            press_try_again(&new, BOTH, cx);
        } else {
            new.select_tab("sh 1", cx);
            after_the_first_second(&new, cx);
            new.keys("tab", cx);
            new.press_enter(cx);
        }
        new.wait_until("the take's failure", cx, |new, cx| {
            advance(cx, 10);
            starting(new, cx) == 0 && !new.toasts(cx).is_empty()
        });
        assert_eq!(new.toasts(cx), [notice(BOTH)]);
        for tab in ["sh 1", "sh 2"] {
            new.select_tab(tab, cx);
            assert_eq!(new.not_started(cx), Some(in_old_window(tab)));
        }
    }
    assert!(!taken(&old.app, cx));
    assert_eq!(sessions(&line_of(&old.app, cx)), sessions(&line));
    // Last: the close of one window of this process closes the parts of every other one too.
    new.system_close(cx);
    new.wait_closed(cx);
}

// Breaks (bug): a window closed during a take ending its programs without a question; a closed terminal that comes
// back; a shell ended, or left on no tab, because another folder was opened before the host answered.
#[gpui_kit::test]
fn closing_during_a_pressed_take_asks_and_a_session_no_question_named_gets_a_tab(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = three_tabs(&user, cx);
    let relay = Relay::new(&user, &line);
    let (new, added) = waiting(&old, through(&relay), cx, |_, _| {});
    new.close_tab("sh 1", cx);
    relay.hold_take(true);
    press_try_again(&new, BOTH, cx);
    new.wait_until("the take", cx, |_, _| relay.takes() == 1);
    close_waiting(&new, "sh 2", cx);

    new.system_close(cx);
    new.wait_until("the question", cx, |new, cx| new.window_lines(cx).is_some());
    let asked = format!("{:?}", new.window_lines(cx).unwrap());
    assert!(asked.contains("sh 3") && !asked.contains("sh 2"), "{asked}");
    press(&new, "close-dialog-cancel", cx);

    std::fs::remove_dir_all(&old.folder).unwrap();
    new.wait_until("the folder to be gone", cx, |new, cx| new.is_gone(cx));
    let (_guard, other) = dir();
    press(&new, "open-folder-gone", cx);
    new.choose(&other, cx);
    new.wait_until("the question", cx, |new, cx| new.window_lines(cx).is_some());
    let asked = format!("{:?}", new.window_lines(cx).unwrap());
    assert!(asked.contains("sh 3"), "{asked}");
    press(&new, "close-dialog-accept", cx);
    new.wait_until("the other folder", cx, |new, cx| new.folder(cx) == Some(other.clone()));

    relay.hold_take(false);
    let terminals = new.ports(cx).terminals;
    let unnamed = session_of(&line, "sh 1").1;
    new.wait_until("the session no question named", cx, |_, cx| {
        advance(cx, 10);
        let rows = cx.update(|cx| terminals.list(cx).unwrap());
        rows.iter().any(|row| row.shell_pid == Some(unnamed))
    });
    for tab in ["sh 2", "sh 3"] {
        wait_until_gone(session_of(&line, tab).1, Duration::from_secs(5));
    }
    assert_eq!((added.0.borrow().len(), relay.takes()), (1, 1));
    signal("-0", unnamed);
}

// Breaks (bug): terminals given up in the moment they are asked for, or never; two takes.
#[gpui_kit::test]
fn a_pressed_take_with_no_answer_gives_the_tabs_up_and_writes_no_second_take(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let relay = Relay::new(&user, &line);
    let (new, _added) = waiting(&old, through(&relay), cx, |_, _| {});

    relay.hold_take(true);
    let pressed = Instant::now();
    press_try_again(&new, BOTH, cx);
    until_told(&new, NOT_BACK, cx);
    assert!(pressed.elapsed() >= NOT_SOONER, "given up {:?} after the press", pressed.elapsed());
    press_try_again(&new, NOT_BACK, cx);
    assert_eq!((starting(&new, cx), new.toasts(cx)), (2, vec![]));

    relay.hold_take(false);
    assert_attached(&new, &old, &line, &["sh 1", "sh 2"], cx);
    assert_eq!(relay.takes(), 1);
}

// Breaks (bug): a take from another process that has the host's pid.
#[gpui_kit::test]
fn a_press_when_the_hosts_pid_is_another_process_says_the_host_is_gone(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let relay = Relay::new(&user, &line);
    let mut given = through(&relay);
    given.alive[0].start += 1;
    let (new, _added) = waiting(&old, given, cx, |_, _| {});

    new.select_tab("sh 1", cx);
    after_the_first_second(&new, cx);
    click(&new, "terminal-try-again", cx);
    new.wait_until("the look at the process", cx, |new, cx| new.not_started(cx) == Some(lost("sh 1")));
    new.select_tab("sh 2", cx);
    assert_eq!(new.not_started(cx), Some(lost("sh 2")));
    assert_eq!((new.toasts(cx), relay.takes()), (vec![], 0));
    assert!(!taken(&old.app, cx));
}

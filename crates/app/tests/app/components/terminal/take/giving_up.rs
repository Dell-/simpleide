//! A kept terminal that does not come back in time is told of, and its shell is not ended for that.

use gpui_kit::SharedString;

use super::slow::{Data, Relay, assert_attached, beside, close_waiting, session_of};
use super::*;

/// `ATTACH_GIVE_UP`, less what a loaded machine may put between the moment it counts from and the one seen here.
pub(super) const NOT_SOONER: Duration = Duration::from_secs(9);
const THREE: &str = "3 terminals are not back yet: the terminals' background process does not answer.";
pub(super) const BOTH: &str = "2 terminals are not back yet: the terminals' background process does not answer.";
pub(super) const ONE: &str = "sh 2 is not back yet: the terminals' background process does not answer.";

fn notice(title: &str) -> (String, String, Vec<String>) {
    let detail = "The computer may be overloaded, or that process may be stuck. Try Again tries now.";
    (title.into(), detail.into(), vec!["Try Again".into()])
}

pub(super) fn not_back(tab: &str) -> [String; 2] {
    [
        format!("{tab} is not back yet."),
        "simple-ide keeps trying and does not end its programs; Close Terminal ends them.".into(),
    ]
}

/// Lets the clocks run until the notice `title` is the only one.
pub(super) fn until_told(app: &Fixture, title: &str, cx: &mut TestAppContext) {
    let started = Instant::now();
    while app.toasts(cx) != [notice(title)] {
        assert!(started.elapsed() < Duration::from_secs(30), "no notice {title:?}: {:?}", app.toasts(cx));
        beside(app, Duration::from_millis(100), cx);
    }
}

fn assert_given_up(app: &Fixture, line: &StateLine, tabs: &[&str], cx: &mut TestAppContext) {
    assert_eq!(starting(app, cx), 0, "a spinner");
    for tab in tabs {
        app.select_tab(tab, cx);
        assert_eq!(app.not_started(cx), Some(not_back(tab)));
        assert!(!app.first_strip(cx).actions[0].disabled, "Restart Terminal of {tab}");
        // Fails for a shell that has ended.
        signal("-0", session_of(line, tab).1);
    }
}

/// `Fixture::try_again` waits for every terminal's shell, which these tabs do not get at once.
pub(super) fn press_try_again(app: &Fixture, title: &str, cx: &mut TestAppContext) {
    let shown = app.shown_notices(cx);
    let id = shown.iter().find(|notice| notice.title == title).expect(title).id;
    app.frame(cx);
    let button = SharedString::from(format!("toast-action-{id}-Try Again"));
    cx.update_window(app.window.into(), |_, window, cx| window.click(button, cx)).unwrap();
    cx.run_until_parked();
    app.frame(cx);
}

// Breaks (bug): a tab that spins for ever for a host that never answers; a shell ended for that; a second take; a
// give up that counts from before the press; a late answer that leaves the notice or an empty tab.
#[gpui_kit::test]
fn a_take_with_no_answer_gives_the_tabs_up_and_its_late_answer_still_fills_them(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let relay = Relay::new(&user, &line);
    relay.hold_take(true);
    let new = window_only(cx, None);
    let mut given = adopted(&relay.line.encode(), &[std::process::id()], Duration::from_secs(20));
    let give_up = Instant::now() + Duration::from_secs(2);
    given.give_up = give_up;
    let take = adopt(&new, given, cx);
    open_folder(&new, &old.folder, cx);

    until_told(&new, BOTH, cx);
    assert!(Instant::now() >= give_up, "given up early");
    assert_given_up(&new, &line, &["sh 1", "sh 2"], cx);

    let pressed = Instant::now();
    press_try_again(&new, BOTH, cx);
    assert_eq!((starting(&new, cx), new.toasts(cx)), (2, vec![]));
    until_told(&new, BOTH, cx);
    assert!(pressed.elapsed() >= NOT_SOONER, "given up {:?} after the press", pressed.elapsed());
    assert_eq!(relay.takes(), 1);

    relay.hold_take(false);
    finish(&new, take, cx);
    beside(&new, Duration::from_millis(1000), cx);
    assert_attached(&new, &old, &line, &["sh 1", "sh 2"], cx);
    assert_eq!((new.toasts(cx), relay.takes()), (vec![], 1));
}

/// Time for a try to reach the relay and for its failure to be read, on the real clock alone.
fn settle(app: &Fixture, span: Duration, cx: &mut TestAppContext) {
    std::thread::sleep(span);
    cx.run_until_parked();
    app.frame(cx);
}

fn tries(relay: &Relay, sessions: &[u32]) -> Vec<usize> {
    sessions.iter().map(|&session| relay.tried(session).len()).collect()
}

/// Advances the test clock alone, on which the pause after a quiet try runs, until a try begins; its session.
fn next_try(app: &Fixture, relay: &Relay, sessions: &[u32], cx: &mut TestAppContext) -> u32 {
    let before = tries(relay, sessions);
    let started = Instant::now();
    while tries(relay, sessions) == before {
        assert!(started.elapsed() < Duration::from_secs(30), "no quiet try");
        advance(cx, 500);
        settle(app, Duration::from_millis(100), cx);
    }
    let after = tries(relay, sessions);
    sessions[(0..sessions.len()).find(|&at| after[at] > before[at]).unwrap()]
}

pub(super) fn three_tabs(user: &User, cx: &mut TestAppContext) -> (Old, StateLine) {
    let (old, _) = two_tabs(user, cx);
    old.app.click("new-terminal", cx);
    old.app.wait_for_shells(cx);
    let line = line_of(&old.app, cx);
    (old, line)
}

// Breaks (bug): a terminal that never comes back unless the user presses; a window that wakes all the time; a session
// that is never tried because another one fails.
#[gpui_kit::test]
fn given_up_terminals_are_tried_one_at_a_time_and_all_come_back_without_a_press(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = three_tabs(&user, cx);
    let ids = ["sh 1", "sh 2", "sh 3"].map(|tab| session_of(&line, tab).0);
    let relay = Relay::new(&user, &line);
    relay.data(Data::Refuse);
    let (new, take) = relay.given(&old, Duration::from_secs(20), cx);
    relay.hold_take(false);
    finish(&new, take, cx);
    until_told(&new, THREE, cx);

    settle(&new, Duration::from_secs(1), cx);
    next_try(&new, &relay, &ids, cx);
    // For its failure to be read: the pause counts from there.
    settle(&new, Duration::from_secs(1), cx);
    let mut tried = Vec::new();
    for _ in 0..3 {
        let before = tries(&relay, &ids);
        advance(cx, 9500);
        settle(&new, Duration::from_secs(1), cx);
        assert_eq!(tries(&relay, &ids), before, "a quiet try before its time");
        tried.push(next_try(&new, &relay, &ids, cx));
        settle(&new, Duration::from_secs(1), cx);
        let begun = tries(&relay, &ids).iter().sum::<usize>() - before.iter().sum::<usize>();
        assert_eq!(begun, 1, "more than one quiet try");
    }
    tried.sort_unstable();
    let mut all = ids;
    all.sort_unstable();
    assert_eq!(tried, all, "each session in its turn");

    relay.data(Data::Pass);
    let before: usize = tries(&relay, &ids).iter().sum();
    // Once: the tries behind the one that succeeds need no further time.
    advance(cx, 10_500);
    let started = Instant::now();
    while !new.toasts(cx).is_empty() {
        assert!(started.elapsed() < Duration::from_secs(30), "not back: {:?}", new.toasts(cx));
        settle(&new, Duration::from_millis(100), cx);
    }
    assert_eq!(tries(&relay, &ids).iter().sum::<usize>(), before + 3);
    assert_attached(&new, &old, &line, &["sh 1", "sh 2", "sh 3"], cx);
    advance(cx, 30_000);
    settle(&new, Duration::from_secs(1), cx);
    assert_eq!(tries(&relay, &ids).iter().sum::<usize>(), before + 3, "a try with nothing given up");
}

fn impacts(app: &Fixture, cx: &mut TestAppContext) -> Vec<(&'static str, Impact)> {
    let restart = app.window_restart(cx);
    let facts = cx.update(|cx| restart.facts(&keeps(), cx));
    let answer = Rc::new(RefCell::new(None));
    let put = answer.clone();
    cx.update(|cx| cx.spawn(async move |_| *put.borrow_mut() = Some(facts.await)).detach());
    app.wait_until("the answer", cx, |_, cx| {
        advance(cx, 50);
        answer.borrow().is_some()
    });
    answer.take().unwrap().impacts
}

/// Each session with all that the line says of it, in no order.
fn entries(line: &StateLine) -> Vec<(u32, u32, String, String, bool, bool)> {
    let entry = |of: &::terminal_component::test_support::KeptSession| {
        (of.id, of.shell_pid, of.label.clone(), of.agent.clone(), of.hand == Hand::User, of.given)
    };
    let mut entries: Vec<_> = line.sessions.iter().map(entry).collect();
    entries.sort();
    entries
}

// Breaks (bug): a restart, the likely remedy for a terminal that does not come, ending its program.
#[gpui_kit::test]
fn a_restart_keeps_the_terminals_that_wait_and_those_given_up(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, mut line) = two_tabs(&user, cx);
    let at = line.sessions.iter().position(|session| session.label == "sh 1").unwrap();
    (line.sessions[at].agent, line.sessions[at].hand) = ("codex".into(), Hand::User);
    let relay = Relay::new(&user, &line);
    relay.data(Data::Refuse);
    let (new, take) = relay.given(&old, Duration::from_secs(20), cx);
    relay.hold_take(false);
    finish(&new, take, cx);

    assert_eq!(starting(&new, cx), 2, "precondition: both wait");
    assert_eq!(impacts(&new, cx), [("terminal", Impact::Kept)], "while they wait");
    assert_eq!(entries(&line_of(&new, cx)), entries(&line), "while they wait");
    assert!(!taken(&new, cx), "a session that waits is a living one");

    until_told(&new, BOTH, cx);
    assert_eq!(impacts(&new, cx), [("terminal", Impact::Kept)], "given up");
    let kept = line_of(&new, cx);
    assert_eq!(entries(&kept), entries(&line), "given up");
    assert!(!taken(&new, cx), "a given-up session is a living one");

    relay.data(Data::Pass);
    let (next, take) = relay.given_line(&kept, &old, Duration::from_secs(20), cx);
    relay.hold_take(false);
    finish(&next, take, cx);
    new.wait_until("the shells to be taken", cx, taken);
    assert_attached(&next, &old, &line, &["sh 1", "sh 2"], cx);
    assert_eq!(entries(&line_of(&next, cx)), entries(&line));
}

// Breaks (bug): a terminal given up at its first failed try; a notice for each tab, or a second one when their count
// changes; a Try Again that does not try; a shell ended because attaching was slow; a program left running behind a
// tab the user closed; two attaches of one shell, of which the dropped one ends the program.
#[gpui_kit::test]
fn tries_that_keep_failing_give_the_tabs_up_and_try_again_attaches_them(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = three_tabs(&user, cx);
    let relay = Relay::new(&user, &line);
    relay.data(Data::Refuse);
    let (new, take) = relay.given(&old, Duration::from_secs(20), cx);
    relay.hold_take(false);
    finish(&new, take, cx);

    until_told(&new, THREE, cx);
    let (session, shell) = session_of(&line, "sh 2");
    let first = relay.tried(session)[0];
    assert!(first.elapsed() >= NOT_SOONER, "given up {:?} after the first try", first.elapsed());
    assert_given_up(&new, &line, &["sh 1", "sh 2", "sh 3"], cx);

    close_waiting(&new, "sh 1", cx);
    until_told(&new, BOTH, cx);
    wait_until_gone(session_of(&line, "sh 1").1, Duration::from_secs(5));
    signal("-0", shell);

    new.select_tab("sh 3", cx);
    new.restart(cx);
    wait_until_gone(session_of(&line, "sh 3").1, Duration::from_secs(5));
    signal("-0", shell);
    until_told(&new, ONE, cx);

    relay.data(Data::Hold);
    settle(&new, Duration::from_secs(1), cx);
    next_try(&new, &relay, &[session], cx);
    let under_way = relay.tried(session).len();
    press_try_again(&new, ONE, cx);
    assert_eq!((starting(&new, cx), new.toasts(cx)), (1, vec![]));
    relay.data(Data::Pass);
    beside(&new, Duration::from_millis(1000), cx);
    assert_attached(&new, &old, &line, &["sh 2"], cx);
    assert_eq!((relay.tried(session).len(), new.toasts(cx)), (under_way, vec![]));
}

// Breaks (bug): a terminal given up while it waits for its turn behind the others.
#[gpui_kit::test]
fn thirty_terminals_of_a_host_that_stops_for_a_while_are_none_given_up(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let old = old_window(&user, cx);
    for _ in 1..30 {
        old.app.click("new-terminal", cx);
    }
    old.app.wait_for_shells(cx);
    let line = line_of(&old.app, cx);
    let new = window_only(cx, None);
    let take = adopt(&new, adopted(&line.encode(), &[old.host], Duration::from_secs(20)), cx);
    finish(&new, take, cx);
    let stopped = Stopped::pid(old.host);
    open_folder(&new, &old.folder, cx);
    new.wait_until("the kept tabs", cx, |new, cx| new.tabs(cx).len() == 30);

    beside(&new, Duration::from_secs(12), cx);
    assert_eq!((starting(&new, cx), new.toasts(cx)), (30, vec![]));
    drop(stopped);
    let resumed = Instant::now();
    while starting(&new, cx) > 0 {
        assert!(resumed.elapsed() < Duration::from_secs(30), "{} tabs wait", starting(&new, cx));
        beside(&new, Duration::from_millis(100), cx);
    }
    assert_eq!(new.toasts(cx), []);
    assert_eq!(sessions(&line_of(&new, cx)), sessions(&line));
}

// Breaks (bug): a shell that runs without a tab because the host answered the take after the wait for it was over.
#[gpui_kit::test]
fn a_take_answered_late_gives_a_tab_to_a_session_no_kept_tab_asked_for(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    std::fs::remove_file(tabs::layout(&old)).unwrap();
    let relay = Relay::new(&user, &line);
    relay.hold_take(true);
    let new = window_only(cx, None);
    let mut given = adopted(&relay.line.encode(), &[std::process::id()], Duration::from_secs(20));
    given.give_up = Instant::now() + Duration::from_secs(1);
    let added = Rc::new(Added::default());
    let (ports, placement) = (new.ports(cx), Placement::new(added.clone()));
    let take = cx.update(|cx| {
        new.app.update(cx, |window, cx| (WINDOW_STATE.adopt)(given, window.parts(), &ports, placement, cx))
    });
    open_folder(&new, &old.folder, cx);
    beside(&new, Duration::from_millis(1500), cx);
    finish(&new, take, cx);
    assert_eq!(added.0.borrow().len(), 0, "precondition: the take has no answer");

    relay.hold_take(false);
    new.wait_until("the other session's tab", cx, |_, cx| {
        advance(cx, 10);
        added.0.borrow().len() == 1
    });
}

// Breaks (bug): a fault inside one attach leaves a living shell on no tab, said not to have started.
#[gpui_kit::test]
fn a_tab_whose_attach_panicked_still_leads_to_its_shell(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let old = old_window(&user, cx);
    // A number that no other test's host gives, for the line to panic at.
    for _ in 0..40 {
        old.app.click("new-terminal", cx);
        old.app.wait_for_shells(cx);
        let tab = old.app.tabs(cx).pop().unwrap();
        old.app.close_tab(&tab, cx);
    }
    old.app.click("new-terminal", cx);
    old.app.wait_for_shells(cx);
    let line = line_of(&old.app, cx);
    let last = line.sessions.iter().max_by_key(|session| session.id).unwrap().clone();
    crate::warnings::panic_at(format!("terminal host: terminal {} attached,", last.id));

    let (new, take) = super::tabs::given_before_the_answer(&old, &line, cx);
    finish(&new, take, cx);
    new.wait_until("the panic", cx, |_, cx| {
        advance(cx, 100);
        !crate::warnings::panic_waits()
    });
    // The tries go on until the tab is given up, by the real clock.
    new.wait_within(Duration::from_secs(20), "the tab to be given up", cx, |new, cx| {
        advance(cx, 600);
        starting(new, cx) == 0
    });
    assert_eq!(new.not_started(cx), Some(not_back(&last.label)));
    // Fails for a shell that has ended.
    signal("-0", last.shell_pid);
    close_waiting(&new, &last.label, cx);
    wait_until_gone(last.shell_pid, Duration::from_secs(5));
}

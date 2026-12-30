//! A window that was killed leaves its host without an owner, and a later window takes it.

use ::terminal::host;
use contract::ItemEnded;
use contract::points::{ItemKind, RestoreItem};

use super::super::deliberate_end::{Kept, kept, run_into_the_write_limit};
use super::super::host_gone::lost;
use super::holds::held;
use super::owners::{owner, owners, set};
use super::slow::{assert_attached, session_of, wait_for_names};
use super::tabs::layout;
use super::words::{after_the_first_second, click};
use super::*;

const TAKE_WAIT: Duration = Duration::from_secs(20);

/// The window's link is cut as at its death: its host goes on without an owner. The line is what its record holds.
fn killed(cx: &mut TestAppContext) -> (Kept, StateLine) {
    let kept = kept(cx);
    // The `sleep` is in front: only the terminal shows this.
    kept.app.run("marker", cx);
    kept.app.wait_for_line("marker", cx);
    let line = StateLine::decode(&held(&kept.app, cx).expect("a state").text).expect("a line");
    run_into_the_write_limit(&kept, cx);
    let run = kept.user.root.join("run");
    let runtime = crate::frame::test_facts(&[("XDG_RUNTIME_DIR", run.as_os_str())]).runtime().unwrap();
    kept.app.wait_until("the mark", cx, |_, _| host::marked(&runtime).unwrap() == [kept.host]);
    (kept, line)
}

/// What a window is given of a record whose writer is gone.
fn of_a_gone_writer(line: &StateLine, host: u32, wait: Duration) -> Adopted {
    Adopted { writer_gone: true, ..adopted(&line.encode(), &[host], wait) }
}

/// The tabs that the take adds are kept in `added`, which no panel shows.
fn adopt_into(app: &Fixture, given: Adopted, added: &Rc<Added>, cx: &mut TestAppContext) -> Task<()> {
    let ports = app.ports(cx);
    let placement = Placement::new(added.clone());
    cx.update(|cx| app.app.update(cx, |window, cx| (WINDOW_STATE.adopt)(given, window.parts(), &ports, placement, cx)))
}

// Breaks (bug): a killed window's terminals that come back with a new shell, an empty screen or another owner.
#[gpui_kit::test]
fn the_tabs_of_a_killed_window_come_back_with_their_shells_and_screens(cx: &mut TestAppContext) {
    let (kept, mut line) = killed(cx);
    set(&mut line, 0, "codex", Hand::User);
    let stopped = Stopped::pid(kept.host);
    let new = window_only(cx, None);
    let take = adopt(&new, of_a_gone_writer(&line, kept.host, TAKE_WAIT), cx);
    open_folder(&new, &kept.folder, cx);
    drop(stopped);
    finish(&new, take, cx);
    new.wait_for_shells(cx);

    assert_eq!(new.tabs(cx), ["sh 1"]);
    new.wait_for_line("marker", cx);
    assert_eq!(sessions(&line_of(&new, cx)), sessions(&line));
    assert_eq!(owners(&new, cx), [owner("sh 1", "codex", true)]);
}

// Breaks (bug): a terminal that the kept layout does not know, left without a tab or taken for an agent's.
#[gpui_kit::test]
fn a_terminal_of_a_killed_window_that_the_layout_does_not_name_gets_a_tab(cx: &mut TestAppContext) {
    let (kept, mut line) = killed(cx);
    line.sessions[0].label = "notes".into();
    let stopped = Stopped::pid(kept.host);
    let new = window_only(cx, None);
    let added = Rc::new(Added::default());
    let take = adopt_into(&new, of_a_gone_writer(&line, kept.host, TAKE_WAIT), &added, cx);
    open_folder(&new, &kept.folder, cx);
    drop(stopped);
    finish(&new, take, cx);

    assert_eq!(added.0.borrow().len(), 1);
    let named = [owner("notes (sh 2)", "", false), owner("sh 1", "", false)];
    new.wait_until("the tab of the session", cx, |new, cx| owners(new, cx) == named);
}

/// A window with its own "sh 1", to which "sh 1" of a killed window comes, as a tab of the kept layout or as one the
/// layout does not name.
fn a_second_terminal_of_one_name(kept_item: bool, cx: &mut TestAppContext) {
    let (kept, line) = killed(cx);
    let new = window_only(cx, Some(&kept.folder));
    new.wait_for_shells(cx);
    assert_eq!(new.tabs(cx), ["sh 1"]);
    let stopped = Stopped::pid(kept.host);
    let added = Rc::new(Added::default());
    let take = adopt_into(&new, of_a_gone_writer(&line, kept.host, TAKE_WAIT), &added, cx);
    let restored = kept_item.then(|| {
        let ports = new.ports(cx);
        let kind = ports.contributions.of::<ItemKind>().iter().find(|kind| kind.name == "Terminal").expect("a kind");
        let restore = kind.restore.expect("a restore");
        let item = RestoreItem { label: "sh 1".into(), later_labels: Vec::new() };
        let ended = ItemEnded::new(|_| {});
        let made = cx.update(|cx| {
            new.app.update(cx, |window, cx| restore(&item, &kept.folder, window.parts(), ports.clone(), ended, cx))
        });
        let Ok(made) = made else { panic!("no tab") };
        made
    });
    drop(stopped);
    finish(&new, take, cx);

    let two = [owner("sh 1", "", false), owner("sh 2", "", false)];
    new.wait_until("two names", cx, |new, cx| owners(new, cx) == two);
    assert_eq!(added.0.borrow().len(), usize::from(!kept_item));
    let shell = line.sessions[0].shell_pid;
    new.wait_until("its shell under the free name", cx, |new, cx| {
        advance(cx, 10);
        held(new, cx).is_some_and(|held| {
            let line = StateLine::decode(&held.text).expect("a line");
            line.sessions.iter().any(|of| (of.shell_pid, of.label.as_str()) == (shell, "sh 2"))
        })
    });
    drop(restored);
}

// Breaks (bug): two tabs under one name.
#[gpui_kit::test]
fn a_kept_tab_whose_own_name_is_open_gets_the_next_one(cx: &mut TestAppContext) {
    a_second_terminal_of_one_name(true, cx);
}

#[gpui_kit::test]
fn a_session_without_a_kept_tab_whose_own_name_is_open_gets_the_next_one(cx: &mut TestAppContext) {
    a_second_terminal_of_one_name(false, cx);
}

// Breaks (bug): a tab that spins for a host that died while it was waited for.
#[gpui_kit::test]
fn a_tab_that_waits_for_a_host_that_dies_says_so(cx: &mut TestAppContext) {
    let (kept, line) = killed(cx);
    let _stopped = Stopped::pid(kept.host);
    let new = window_only(cx, None);
    let take = adopt(&new, of_a_gone_writer(&line, kept.host, TAKE_WAIT), cx);
    open_folder(&new, &kept.folder, cx);
    assert_eq!(starting(&new, cx), 1);
    signal("-KILL", kept.host);
    finish(&new, take, cx);
    new.wait_until("the tab to say so", cx, |new, cx| new.not_started(cx) == Some(lost("sh 1")));
}

/// Two kept tabs of a window that is gone, in `new`.
fn kept_tabs_of_a_gone_window(old: &Old, line: &StateLine, wait: Duration, cx: &mut TestAppContext) -> Fixture {
    let new = window_only(cx, None);
    // A press of Try Again gives a closed tab's session a tab again, which no panel shows here.
    let take = adopt_into(&new, of_a_gone_writer(line, old.host, wait), &Rc::default(), cx);
    open_folder(&new, &old.folder, cx);
    wait_for_names(&new, &["sh 1", "sh 2"], cx);
    finish(&new, take, cx);
    new.wait_for_shells(cx);
    new
}

pub(super) fn not_taken(tab: &str) -> [String; 2] {
    [
        format!("{tab} is not back yet."),
        "Try Again brings it back.".into(),
    ]
}

pub(super) fn not_taken_notice(which: &str, them: &str) -> (String, String, Vec<String>) {
    let title = format!("{which} not back yet: the terminals' background process did not answer.");
    let detail = format!(
        "The computer may be overloaded, or that process may be stuck. Try Again brings {them} back."
    );
    (title, detail, vec!["Try Again".into()])
}

// Breaks (bug): "still in the old window" said when there is none, and a promise that it closes.
#[gpui_kit::test]
fn a_take_with_no_answer_after_a_crash_names_no_old_window(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let stopped = Stopped::pid(old.host);
    let new = kept_tabs_of_a_gone_window(&old, &line, Duration::from_secs(4), cx);
    for tab in ["sh 1", "sh 2"] {
        new.select_tab(tab, cx);
        assert_eq!(new.not_started(cx), Some(not_taken(tab)));
    }
    assert!(new.shows("terminal-try-again", cx) && !new.shows("terminal-close", cx));
    assert_eq!(new.toasts(cx), [not_taken_notice("2 terminals are", "them")]);
    new.close_tab("sh 1", cx);
    assert_eq!(new.toasts(cx), [not_taken_notice("sh 2 is", "it")]);

    drop(stopped);
    after_the_first_second(&new, cx);
    click(&new, "terminal-try-again", cx);
    assert_attached(&new, &old, &line, &["sh 2"], cx);
}

// Breaks (bug): "during the restart" said after a crash, where there was none.
#[gpui_kit::test]
fn a_shell_that_ended_after_a_crash_is_not_said_to_have_ended_in_a_restart(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    // The old window drops the tab of an ended shell from the layout; the killed window had not.
    let mut kept_layout = String::new();
    old.app.wait_until("the kept layout", cx, |_, cx| {
        advance(cx, 100);
        kept_layout = std::fs::read_to_string(layout(&old)).unwrap_or_default();
        kept_layout.contains("sh 2")
    });
    signal("-KILL", session_of(&line, "sh 2").1);
    old.app.wait_until("the host to forget it", cx, |old_app, cx| {
        advance(cx, 10);
        let one = held(old_app, cx).is_some_and(|held| {
            StateLine::decode(&held.text).expect("a line").sessions.len() == 1
        });
        one && !std::fs::read_to_string(layout(&old)).unwrap_or_default().contains("sh 2")
    });
    std::fs::write(layout(&old), kept_layout).unwrap();
    let new = kept_tabs_of_a_gone_window(&old, &line, TAKE_WAIT, cx);
    new.select_tab("sh 2", cx);
    let ways = "Its programs have ended. Restart Terminal starts a new shell in this tab; Close Terminal closes it.";
    assert_eq!(new.not_started(cx), Some(["Cannot bring back sh 2: its shell has ended.".into(), ways.into()]));
}

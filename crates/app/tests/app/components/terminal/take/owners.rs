//! Each terminal comes back as whose it was; where that is not sure, it is the user's.

use contract::TerminalError;

use super::tabs::{given_before_the_answer, layout, restarted, wait_for_tabs};
use super::waits::{in_old_window, unreachable_line};
use super::*;
use crate::components::agent_tools::terminals::use_menu_row;

/// Each terminal that has or waits for a shell: its name, the agent that opened it, whether the user has it.
pub(super) fn owners(app: &Fixture, cx: &mut TestAppContext) -> Vec<(String, Option<String>, bool)> {
    let terminals = app.ports(cx).terminals;
    let rows = cx.update(|cx| terminals.list(cx).unwrap());
    let mut owners: Vec<_> = rows.into_iter().map(|row| (row.label, row.opened_by, row.user_has_it)).collect();
    owners.sort();
    owners
}

pub(super) fn owner(name: &str, agent: &str, user_has_it: bool) -> (String, Option<String>, bool) {
    (name.into(), (!agent.is_empty()).then(|| agent.into()), user_has_it)
}

/// The second line of a tab's tooltip: there for an agent's terminal alone, as its mark is. A user's terminal has no
/// tooltip at all.
pub(super) fn mark(app: &Fixture, name: &str, cx: &mut TestAppContext) -> Option<String> {
    let panels = app.panel_numbers(cx);
    let found = panels.into_iter().find_map(|at| app.strip(at, cx).tabs.into_iter().find(|tab| tab.label.text == name));
    found.expect("a tab").tooltip.1
}

pub(super) fn set(line: &mut StateLine, at: usize, agent: &str, hand: Hand) {
    line.sessions[at].agent = agent.into();
    line.sessions[at].hand = hand;
}

// Breaks (bug): an agent's terminal that comes back as the user's, a hand taken from the user, or a shell started
// again that stays the agent's.
#[gpui_kit::test]
fn a_kept_tab_comes_back_with_its_agent_and_hand_and_a_new_shell_is_the_users(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, mut line) = two_tabs(&user, cx);
    set(&mut line, 0, "codex", Hand::Agent);
    set(&mut line, 1, "codex", Hand::User);
    let stopped = Stopped::pid(old.host);
    let (new, take) = given(&old, &line, cx);
    new.wait_until("the kept tabs", cx, |new, cx| new.tabs(cx) == ["sh 1", "sh 2"]);
    let kept = [owner("sh 1", "codex", false), owner("sh 2", "codex", true)];
    assert_eq!(owners(&new, cx), kept, "while the tabs wait");
    let terminals = new.ports(cx).terminals;
    let targets: Vec<_> = cx.update(|cx| terminals.list(cx).unwrap()).into_iter().map(|row| row.target).collect();
    cx.update(|cx| assert_eq!(terminals.paste(&targets[1], "lost", cx), Err(TerminalError::Busy)));

    drop(stopped);
    finish(&new, take, cx);
    new.wait_for_shells(cx);
    assert_eq!(owners(&new, cx), kept);
    advance(cx, 1100);
    assert_eq!(mark(&new, "sh 1", cx).as_deref(), Some("Opened by codex"));
    assert_eq!(mark(&new, "sh 2", cx).as_deref(), Some("You have it now. Opened by codex"));

    new.select_tab("sh 1", cx);
    new.restart(cx);
    new.wait_for_shell_view(cx);
    assert_eq!(owners(&new, cx)[0], owner("sh 1", "", false));
    assert_eq!(mark(&new, "sh 1", cx), None);
}

// Breaks (bug): a terminal given to the agents that comes back as one an agent opened, or as not given after its
// return; a program that calls itself "the user" taken for the user's gift.
#[gpui_kit::test]
fn a_given_terminal_comes_back_given_and_stays_so_after_its_return(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, _) = two_tabs(&user, cx);
    old.app.click("new-terminal", cx);
    old.app.wait_for_shells(cx);
    use_menu_row("sh 1", "give-to-agent", &old.app, cx);
    use_menu_row("sh 3", "give-to-agent", &old.app, cx);
    let mut line = line_of(&old.app, cx);
    assert!(line.sessions[0].given && line.sessions[2].given && !line.sessions[1].given);
    line.sessions[0].hand = Hand::Agent;
    set(&mut line, 1, "the user", Hand::Agent);
    old.app.wait_until("the kept layout", cx, |_, cx| {
        advance(cx, 100);
        std::fs::read_to_string(layout(&old)).is_ok_and(|kept| kept.contains("sh 3"))
    });

    let (new, take) = given_before_the_answer(&old, &line, cx);
    finish(&new, take, cx);
    new.wait_until("the kept tabs", cx, |new, cx| new.tabs(cx) == ["sh 1", "sh 2", "sh 3"]);
    new.wait_for_shells(cx);
    let held = [owner("sh 1", "the user", false), owner("sh 2", "the user", false), owner("sh 3", "the user", true)];
    assert_eq!(owners(&new, cx), held);
    advance(cx, 1100);
    assert_eq!(mark(&new, "sh 1", cx).as_deref(), Some("You gave it to agents"));
    assert_eq!(mark(&new, "sh 2", cx).as_deref(), Some("Opened by the user"));
    assert_eq!(mark(&new, "sh 3", cx).as_deref(), Some("You have it now. You gave it to agents"));

    new.select_tab("sh 3", cx);
    advance(cx, 600);
    new.frame(cx);
    new.click("terminal-return", cx);
    new.frame(cx);
    assert_eq!(owners(&new, cx)[2], owner("sh 3", "the user", false));
    assert_eq!(mark(&new, "sh 3", cx).as_deref(), Some("You gave it to agents"));
    assert!(line_of(&new, cx).sessions.iter().any(|of| of.label == "sh 3" && of.given));
}

// Breaks (bug): a terminal the user kept that comes back as the agents'.
#[gpui_kit::test]
fn a_kept_terminal_comes_back_as_the_users(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, _) = two_tabs(&user, cx);
    use_menu_row("sh 1", "give-to-agent", &old.app, cx);
    use_menu_row("sh 1", "keep-as-mine", &old.app, cx);
    let line = line_of(&old.app, cx);

    let (new, take) = given_before_the_answer(&old, &line, cx);
    finish(&new, take, cx);
    new.wait_until("the kept tabs", cx, |new, cx| new.tabs(cx) == ["sh 1", "sh 2"]);
    new.wait_for_shells(cx);
    assert_eq!(owners(&new, cx), [owner("sh 1", "", false), owner("sh 2", "", false)]);
    assert_eq!(mark(&new, "sh 1", cx), None);
}

// Breaks (bug): the state line's older word coming back over what the user chose while the tab waited.
#[gpui_kit::test]
fn what_the_user_chooses_while_a_kept_tab_waits_holds_after_its_attach(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, mut line) = two_tabs(&user, cx);
    set(&mut line, 0, "codex", Hand::Agent);
    let stopped = Stopped::pid(old.host);
    let (new, take) = given(&old, &line, cx);
    new.wait_until("the kept tabs", cx, |new, cx| new.tabs(cx) == ["sh 1", "sh 2"]);
    use_menu_row("sh 1", "keep-as-mine", &new, cx);
    use_menu_row("sh 2", "give-to-agent", &new, cx);
    assert_eq!(starting(&new, cx), 2, "precondition: both tabs wait");

    drop(stopped);
    finish(&new, take, cx);
    new.wait_for_shells(cx);
    let rows: Vec<_> = owners(&new, cx).into_iter().map(|(name, by, _)| (name, by)).collect();
    assert_eq!(rows, [("sh 1".to_string(), None), ("sh 2".to_string(), Some("the user".to_string()))]);
    assert_eq!(mark(&new, "sh 1", cx), None);
    advance(cx, 1100);
    assert!(mark(&new, "sh 2", cx).is_some_and(|mark| mark.ends_with("You gave it to agents")));
    let after = line_of(&new, cx);
    let whose = |label: &str| after.sessions.iter().find(|of| of.label == label).map(|of| (&*of.agent, of.given));
    assert_eq!((whose("sh 1"), whose("sh 2")), (Some(("", false)), Some(("the user", true))));
}

// Breaks (bug): a terminal the layout did not name that loses its agent or the user's hand: the folder's own first
// terminal, or a tab the take adds.
#[gpui_kit::test]
fn a_session_the_layout_does_not_name_comes_back_as_whose_it_was(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, mut line) = two_tabs(&user, cx);
    set(&mut line, 0, "codex", Hand::User);
    set(&mut line, 1, "codex", Hand::Agent);
    std::fs::remove_file(layout(&old)).unwrap();

    let (new, _state) = restarted(&old, &line, cx);
    wait_for_tabs(&new, &["sh 1", "sh 2"], cx);
    assert_eq!(owners(&new, cx), [owner("sh 1", "codex", true), owner("sh 2", "codex", false)]);
    assert_eq!(sessions(&line_of(&new, cx)), sessions(&line));
}

// Breaks (bug): an agent's right given to a terminal of the user by a damaged file, or a hand taken from the user.
#[gpui_kit::test]
fn a_damaged_field_of_the_line_leaves_the_terminal_to_the_user(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, mut line) = two_tabs(&user, cx);
    set(&mut line, 0, "co\u{7}dex", Hand::Agent);
    set(&mut line, 1, "codex", Hand::Agent);
    let damaged = format!("{}x", line.encode().strip_suffix('a').unwrap());
    let stopped = Stopped::pid(old.host);
    let (new, take) = given_alive(&old, &damaged, &[old.host], cx);
    new.wait_until("the kept tabs", cx, |new, cx| new.tabs(cx) == ["sh 1", "sh 2"]);
    drop(stopped);
    finish(&new, take, cx);
    new.wait_for_shells(cx);

    assert_eq!(owners(&new, cx), [owner("sh 1", "", false), owner("sh 2", "codex", true)]);
    assert_eq!(mark(&new, "sh 1", cx), None);
    assert_eq!(sessions(&line_of(&new, cx)), sessions(&line));
}

// Breaks (bug): a terminal of the user read by agents because its id was used again.
#[gpui_kit::test]
fn a_session_of_another_shell_under_a_kept_id_is_the_users_and_the_kept_one_has_ended(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, mut line) = two_tabs(&user, cx);
    let second = shell_of_tab(&old.app, &old.folder, "second", cx);
    set(&mut line, 1, "codex", Hand::Agent);
    line.sessions[1].shell_pid += 1;

    let (new, _state) = restarted(&old, &line, cx);
    wait_for_tabs(&new, &["sh 1", "sh 2", "sh 3"], cx);
    assert_eq!(owners(&new, cx), [owner("sh 1", "", false), owner("sh 3", "", false)]);
    new.select_tab("sh 3", cx);
    assert_eq!(shell_of_tab(&new, &old.folder, "unnamed", cx), second);
    new.select_tab("sh 2", cx);
    let [state, _] = new.not_started(cx).expect("a tab without a shell");
    assert_eq!(state, "Cannot bring back sh 2: its shell ended during the restart.");

    new.click("restart-terminal", cx);
    new.wait_for_shell_view(cx);
    assert_eq!(owners(&new, cx)[1], owner("sh 2", "", false), "a new shell in an agent's kept tab");
    assert_eq!(mark(&new, "sh 2", cx), None);
}

// Breaks (bug): a mark lost while the old window has the terminal, or a shell an agent can use there.
#[gpui_kit::test]
fn a_tab_that_waits_for_the_old_window_keeps_the_mark_and_has_no_shell_for_an_agent(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, mut line) = two_tabs(&user, cx);
    set(&mut line, 0, "codex", Hand::Agent);
    let (new, take) = given_alive(&old, &unreachable_line(&user, &old, &line), &[old.host], cx);
    finish(&new, take, cx);
    new.wait_until("the kept tabs", cx, |new, cx| new.tabs(cx) == ["sh 1", "sh 2"]);
    new.wait_for_shells(cx);

    new.select_tab("sh 1", cx);
    assert_eq!(new.not_started(cx), Some(in_old_window("sh 1")));
    assert_eq!(mark(&new, "sh 1", cx).as_deref(), Some("Opened by codex"));
    assert_eq!(mark(&new, "sh 2", cx), None);
    assert_eq!(owners(&new, cx), []);
}

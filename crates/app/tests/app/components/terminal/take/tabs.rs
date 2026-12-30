//! No shell of the other window is left without a tab, or without its question at a close.

use contract::{TerminalInput, TerminalOpening, dispatch_pair};
use workbench::record::{self, Entry, WindowRecord};

use super::*;
use crate::frame::process_init::window_restarted;

/// A window launched by a restart of the old one, with `line` in its record.
pub(super) fn restarted(old: &Old, line: &StateLine, cx: &mut TestAppContext) -> (Fixture, tempfile::TempDir) {
    let state = tempfile::tempdir().unwrap();
    let start = record::process_start(old.host).unwrap();
    let head = vec![
        Entry::State { component: "terminal".into(), value: line.encode().into() },
        Entry::Process { component: "terminal".into(), pid: old.host, start },
    ];
    let written = WindowRecord { folder: Some(old.folder.clone()), head, layout: None };
    let pid = std::process::id();
    let start = record::process_start(pid).unwrap();
    let record = record::write(&state.path().join("windows"), pid, start, &written).unwrap();
    let restart_file = state.path().join("restart-file");
    std::fs::write(&restart_file, "").unwrap();
    (window_restarted(cx, &old.folder, &record, &restart_file), state)
}

/// `given` with the host stopped, so that the kept tabs have asked for their sessions before the take is answered, as
/// in a launch.
pub(super) fn given_before_the_answer(old: &Old, line: &StateLine, cx: &mut TestAppContext) -> (Fixture, Task<()>) {
    let _stopped = Stopped::pid(old.host);
    given(old, line, cx)
}

pub(super) fn layout(old: &Old) -> PathBuf {
    old.folder.join(".side/layout")
}

pub(super) fn wait_for_tabs(app: &Fixture, names: &[&str], cx: &mut TestAppContext) {
    app.wait_until("the tabs", cx, |app, cx| {
        advance(cx, 10);
        // A tab that was added without the focus stands beside the active one: the order says nothing.
        let mut tabs = app.tabs(cx);
        tabs.sort();
        tabs == names
    });
    app.wait_for_shells(cx);
}

// Breaks (bug): a shell ended, or left on no tab, because the layout did not know it.
#[gpui_kit::test]
fn every_session_gets_a_tab_when_the_layout_does_not_name_it(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    old.app.click("new-terminal", cx);
    old.app.wait_for_shells(cx);
    let all = line_of(&old.app, cx);
    std::fs::remove_file(layout(&old)).unwrap();

    let (new, _state) = restarted(&old, &line, cx);
    wait_for_tabs(&new, &["sh 1", "sh 2", "sh 3"], cx);
    assert_eq!(sessions(&line_of(&new, cx)), sessions(&all));
    assert_eq!(user.hosts(), [old.host]);
}

// Breaks (bug): a restart of a project nobody changed that leaves a second, new shell beside the kept one.
#[gpui_kit::test]
fn an_untouched_project_comes_back_as_one_tab_with_the_same_shell(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let old = old_window(&user, cx);
    let line = line_of(&old.app, cx);
    assert!(!layout(&old).exists(), "precondition");

    let (new, _state) = restarted(&old, &line, cx);
    wait_for_tabs(&new, &["sh 1"], cx);
    assert_eq!(sessions(&line_of(&new, cx)), sessions(&line));
}

// Breaks (bug): a terminal that ended before the restart said to have ended during it.
#[gpui_kit::test]
fn a_terminal_that_had_ended_is_not_in_the_line(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let old = old_window(&user, cx);
    let (issuer, permit) = dispatch_pair();
    let input = TerminalInput::Typed("true".into());
    let opening = TerminalOpening { folder: old.folder.clone(), input, by: Some("codex".into()) };
    let terminals = old.app.ports(cx).terminals;
    let _opened = cx.update(|cx| terminals.open(opening, permit, cx)).expect("a terminal");
    cx.run_until_parked();
    old.app.wait_for_shells(cx);
    cx.update_window(old.app.window.into(), |_, window, _| window.activate_window()).unwrap();
    old.app.select_tab("sh 2", cx);
    old.app.frame(cx);
    assert_eq!(line_of(&old.app, cx).sessions.len(), 2);

    // With the keys in it, the tab of an agent's terminal stays when its shell ends.
    old.app.run("exit", cx);
    old.app.wait_until("the ended terminal to leave the line", cx, |old_app, cx| {
        advance(cx, 10);
        old_app.tabs(cx) == ["sh 1", "sh 2"] && sessions(&line_of(old_app, cx)).len() == 1
    });
    drop(issuer);
}

// Breaks (bug): one lost shell taking the others' tabs with it, or a question for a shell that is gone.
#[gpui_kit::test]
fn a_session_that_ended_is_not_kept_and_the_others_attach(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let second = shell_of_tab(&old.app, &old.folder, "second", cx);
    let kept_layout = std::fs::read(layout(&old)).unwrap();
    old.app.select_tab("sh 1", cx);
    old.app.run("exit", cx);
    old.app.wait_until("the tab to go", cx, |app, cx| app.tabs(cx) == ["sh 2"]);
    std::fs::write(layout(&old), kept_layout).unwrap();

    let (new, _state) = restarted(&old, &line, cx);
    wait_for_tabs(&new, &["sh 1", "sh 2"], cx);
    new.select_tab("sh 2", cx);
    assert_eq!(shell_of_tab(&new, &old.folder, "attached", cx), second);
    new.select_tab("sh 1", cx);
    let lines = [
        "Cannot bring back sh 1: its shell ended during the restart.".to_string(),
        "Its programs have ended. Restart Terminal starts a new shell in this tab; Close Terminal closes it.".into(),
    ];
    assert_eq!(new.not_started(cx), Some(lines));
    new.click("restart-terminal", cx);
    assert!(new.window_lines(cx).is_none(), "a question for a shell that is gone");
    new.wait_for_shell_view(cx);
}

// Breaks (bug): a close right after the restart ending a program without a question.
#[gpui_kit::test]
fn a_close_while_the_tabs_wait_asks_and_names_them(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let (old, line) = two_tabs(&user, cx);
    let stopped = Stopped::pid(old.host);
    let (new, take) = given(&old, &line, cx);
    new.wait_until("the kept tabs", cx, |new, cx| new.tabs(cx) == ["sh 1", "sh 2"]);

    new.system_close(cx);
    new.wait_until("the question", cx, |new, cx| new.window_lines(cx).is_some());
    let asked = format!("{:?}", new.window_lines(cx).unwrap());
    assert!(asked.contains("sh 1") && asked.contains("sh 2"), "{asked}");
    drop(stopped);
    finish(&new, take, cx);
}

// Breaks (bug): a program ended by a close that found nothing, in a project with no kept layout.
#[gpui_kit::test]
fn a_close_right_after_a_restart_without_a_layout_names_the_busy_terminal(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let old = old_window(&user, cx);
    old.app.run("sleep 1000", cx);
    let line = line_of(&old.app, cx);
    let stopped = Stopped::pid(old.host);
    // The starts are held by nothing: this only keeps the launch from waiting for shells that cannot answer yet.
    cx.update(|cx| terminal_component::test_support::before_start(cx, |_| {}));
    let (new, _state) = restarted(&old, &line, cx);

    new.system_close(cx);
    drop(stopped);
    new.wait_until("the question", cx, |new, cx| {
        advance(cx, 10);
        new.window_lines(cx).is_some()
    });
    let asked = format!("{:?}", new.window_lines(cx).unwrap());
    assert!(asked.contains("sh 1"), "{asked}");
}

// Breaks (bug): a shell ended because its tab could not attach; one lost session taking the others with it.
#[gpui_kit::test]
fn a_tab_that_cannot_attach_is_not_kept_and_ends_no_shell(cx: &mut TestAppContext) {
    let user = User::new();
    user.init(cx);
    let old = old_window(&user, cx);
    let first = shell_of_tab(&old.app, &old.folder, "first", cx);
    old.app.click("new-terminal", cx);
    let second = shell_of_tab(&old.app, &old.folder, "second", cx);
    let mut line = line_of(&old.app, cx);
    // A number the host does not list.
    line.sessions[0].id = 999;

    let (new, _state) = restarted(&old, &line, cx);
    wait_for_tabs(&new, &["sh 1", "sh 2", "sh 3"], cx);
    new.select_tab("sh 1", cx);
    let [state, _] = new.not_started(cx).expect("a tab without a shell");
    assert_eq!(state, "Cannot bring back sh 1: its shell ended during the restart.");
    new.select_tab("sh 2", cx);
    assert_eq!(shell_of_tab(&new, &old.folder, "attached", cx), second);
    new.select_tab("sh 3", cx);
    assert_eq!(shell_of_tab(&new, &old.folder, "unnamed", cx), first);
    assert_eq!(user.hosts(), [old.host]);
}

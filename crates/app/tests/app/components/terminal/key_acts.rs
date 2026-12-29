//! A window act by key: a hidden terminal is shown for its new tab, and what is open over the window goes first.

use contract::Saved;
use workbench::shortcuts::System;

use super::*;
use crate::frame::process_init::{init_on_once, window_only};
use crate::frame::test_kind::{ItemPlan, TKIND, opened_items, plan_items};

static TERMINAL: &[contract::Component] = &[terminal_component::COMPONENT];
static TERMINAL_AND_ITEMS: &[contract::Component] = &[terminal_component::COMPONENT, TKIND];

/// A shell that runs a program, so that closing its tab asks.
fn busy(cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture) {
    let (guard, folder) = dir();
    std::fs::write(folder.join("busy"), "printf READY\nsleep 100\n").unwrap();
    let app = open(cx, Some(&folder));
    app.run("sh busy", cx);
    app.wait_for_text("READY", cx);
    (guard, app)
}

fn ask_to_close(app: &Fixture, cx: &mut TestAppContext) {
    app.close_tab("sh 1", cx);
    app.wait_until("the tab's question", cx, |app, cx| app.tab_lines(cx).is_some());
}

fn press(app: &Fixture, key: &str, cx: &mut TestAppContext) {
    app.keys(key, cx);
    app.wait_for_shells(cx);
    app.frame(cx);
}

fn terminal_menu_open(app: &Fixture, cx: &mut TestAppContext) -> bool {
    app.frame(cx);
    cx.update(|cx| app.shell(cx).is_some_and(|view| view.read(cx).menu_shown(cx).is_some()))
}

// Break (bug): the key starts a shell in the hidden panel, where nobody sees it.
#[gpui_kit::test]
fn ctrl_tilde_shows_the_hidden_terminal_for_its_new_tab(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    press(&app, "ctrl-`", cx);
    assert!(app.shown_panels(cx).is_empty());
    press(&app, "ctrl-~", cx);
    assert_eq!(app.shown_panels(cx).len(), 1);
    assert_eq!(app.tabs(cx), ["sh 1", "sh 2"]);
    assert_eq!(app.active_tab(cx).as_deref(), Some("sh 2"));
    assert!(app.terminal_focused(cx));
}

// Break (bug): in a window too small for a terminal the key opens one all the same, where its icon is disabled.
#[gpui_kit::test]
fn ctrl_tilde_does_nothing_where_there_is_no_room_for_the_terminal(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    press(&app, "ctrl-`", cx);
    app.resize(400., 150., cx);
    press(&app, "ctrl-~", cx);
    assert!(app.shown_panels(cx).is_empty());
    assert_eq!(app.badge(cx), 1, "a hidden panel gets no unseen tab");

    app.resize(1280., 800., cx);
    press(&app, "ctrl-`", cx);
    app.close_tab("sh 1", cx);
    app.wait_until("the tab to close", cx, |app, cx| app.panels(cx).is_empty());
    app.resize(400., 150., cx);
    press(&app, "ctrl-~", cx);
    assert!(app.panels(cx).is_empty(), "no panel where none fits");
}

// Break (bug): the question stays open while the terminal takes the typing, or it is answered by the key.
#[gpui_kit::test]
fn a_key_cancels_the_tabs_question_and_acts(cx: &mut TestAppContext) {
    let (_guard, app) = busy(cx);
    ask_to_close(&app, cx);
    press(&app, "ctrl-`", cx);
    assert_eq!(app.tab_lines(cx), None);
    assert!(app.shown_panels(cx).is_empty(), "as after Escape: the focused terminal is hidden");
    assert_eq!(app.badge(cx), 1, "nothing is closed");

    press(&app, "ctrl-`", cx);
    ask_to_close(&app, cx);
    press(&app, "ctrl-~", cx);
    assert_eq!(app.tab_lines(cx), None);
    assert_eq!(app.tabs(cx), ["sh 1", "sh 2"]);
    assert!(app.terminal_focused(cx));
}

// Break (bug): the Restart question stays open beside the act, or the key restarts the terminal.
#[gpui_kit::test]
fn a_key_cancels_the_restart_question_and_acts(cx: &mut TestAppContext) {
    let (_guard, app) = Fixture::marked(cx);
    app.click("restart-terminal", cx);
    press(&app, "ctrl-`", cx);
    assert_eq!(app.restart_confirm(cx), None);
    assert!(app.shown_panels(cx).is_empty());

    press(&app, "ctrl-`", cx);
    assert!(app.terminal_text(cx).contains("marker"), "not restarted");
    app.click("restart-terminal", cx);
    press(&app, "ctrl-~", cx);
    assert_eq!(app.restart_confirm(cx), None);
    assert_eq!(app.tabs(cx), ["sh 1", "sh 2"]);
}

// Break (bug): a menu stays open over a terminal that is hidden or behind another tab, and takes its keys later.
#[gpui_kit::test]
fn a_key_closes_the_menu_of_the_tab_strip_and_of_the_terminal(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let panel = app.panels(cx)[0].id;
    app.right_click_in(panel, "strip-empty", cx);
    assert!(app.split_menu(cx).is_some());
    press(&app, "ctrl-`", cx);
    assert_eq!(app.split_menu(cx), None);
    assert!(app.shown_panels(cx).is_empty());

    press(&app, "ctrl-`", cx);
    app.right_click((700., 400.), cx);
    assert!(terminal_menu_open(&app, cx));
    press(&app, "ctrl-`", cx);
    assert!(app.shown_panels(cx).is_empty());
    press(&app, "ctrl-`", cx);
    assert!(!terminal_menu_open(&app, cx));

    app.right_click((700., 400.), cx);
    press(&app, "ctrl-~", cx);
    app.select_tab("sh 1", cx);
    assert!(!terminal_menu_open(&app, cx));
}

// Break (bug): the popup stays over the terminal, which takes what is typed for the popup's field.
#[gpui_kit::test]
fn a_key_closes_the_open_project_popup_and_acts(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    app.click("open-project", cx);
    assert!(app.popup_open(cx));
    press(&app, "ctrl-`", cx);
    assert!(!app.popup_open(cx));
    assert!(app.terminal_focused(cx));

    app.click("open-project", cx);
    press(&app, "ctrl-~", cx);
    assert!(!app.popup_open(cx));
    assert_eq!(app.tabs(cx), ["sh 1", "sh 2"]);
}

// Break (bug): the list of panels stays open with its rows stale and the focus gone to the new terminal.
#[gpui_kit::test]
fn ctrl_tilde_closes_the_panel_list(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    app.split(app.panels(cx)[0].id, cx);
    app.click("kind-terminal", cx);
    assert!(app.list(cx).is_some());
    press(&app, "ctrl-~", cx);
    assert!(app.list(cx).is_none());
    assert_eq!(app.badge(cx), 3);
}

// Break (bug, data loss): a key cancels a question whose save is running, or acts beside it.
#[gpui_kit::test]
fn a_key_does_nothing_while_the_question_saves(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, TERMINAL_AND_ITEMS, Some(&folder));
    plan_items(vec![ItemPlan::named("t1").held()]);
    app.add_items(1, cx);
    app.close_tab("t1", cx);
    app.click("close-confirm-accept", cx);
    press(&app, "ctrl-~", cx);
    assert!(app.tab_lines(cx).is_some());
    assert_eq!(app.badge(cx), 1, "no new terminal");
    opened_items()[0].finish_save(Saved::Done);
}

// Break (bug): Cmd+W acts behind the popup, or a second Cmd+W asks again where it cancelled the tab's question.
#[gpui_kit::test]
fn cmd_w_closes_the_popup_first_and_still_cancels_its_own_question(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("busy"), "printf READY\nsleep 100\n").unwrap();
    let _home = init_on_once(cx, TERMINAL, System::Macos);
    let app = window_only(cx, Some(&folder));
    app.run("sh busy", cx);
    app.wait_for_text("READY", cx);
    ask_to_close(&app, cx);
    press(&app, "cmd-w", cx);
    assert_eq!(app.tab_lines(cx), None);
    assert_eq!(app.tabs(cx), ["sh 1"]);

    press(&app, "ctrl-~", cx);
    app.click("open-project", cx);
    press(&app, "cmd-w", cx);
    assert!(!app.popup_open(cx));
    app.wait_until("the tab to close", cx, |app, cx| app.tabs(cx) == ["sh 1"]);
}

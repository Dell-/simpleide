//! The frame's keys for its own buttons and menu entries: tabs, splits and the two ways to open a folder.

use contract::Component;
use contract::Saved;
use contract::points::Running;
use workbench::shortcuts::System;

use super::process_init::{init_on_once, window_only};
use super::test_kind::EDITOR_ONLY;
use super::*;

static TABS_AND_TREE: &[Component] = &[TKIND, UKIND, TREE];
static TERMINAL: &[Component] = &[terminal_component::COMPONENT];

impl Fixture {
    /// Adds one tab per plan to the panel of the test kind `kind`, the last one active.
    fn add_planned(&self, kind: &str, plans: Vec<ItemPlan>, cx: &mut TestAppContext) {
        let count = plans.len();
        plan_items(plans);
        for _ in 0..count {
            let plus = format!("new-{kind}");
            let id =
                if self.shows(gpui_kit::SharedString::from(plus.clone()), cx) { plus } else { format!("kind-{kind}") };
            self.click(gpui_kit::SharedString::from(id), cx);
            self.frame(cx);
        }
    }

    /// (tabs, active tab, shown) of each panel.
    fn strips(&self, cx: &mut TestAppContext) -> Vec<(Vec<String>, String, bool)> {
        self.panels(cx).into_iter().map(|panel| (panel.tabs, panel.active, panel.shown)).collect()
    }

    /// Hides the panel holding `tab` by its kind's icon.
    fn hide_panel_of(&self, tab: &str, kind: &'static str, cx: &mut TestAppContext) {
        self.select_tab(tab, cx);
        self.frame(cx);
        self.click(kind, cx);
        self.frame(cx);
    }

    fn focus_side_view(&self, cx: &mut TestAppContext) {
        let tree = side_view_focus().last().cloned().expect("the side view was made");
        cx.update_window(self.window.into(), |_, window, cx| window.focus(&tree, cx)).unwrap();
        cx.run_until_parked();
        self.frame(cx);
    }

    fn side_view_has_focus(&self, cx: &mut TestAppContext) -> bool {
        let tree = side_view_focus().last().cloned().expect("the side view was made");
        cx.update_window(self.window.into(), |_, window, _| tree.is_focused(window)).unwrap()
    }

    fn opened_has_focus(&self, number: usize, cx: &mut TestAppContext) -> bool {
        let focus = opened_items()[number].focus.clone();
        cx.update_window(self.window.into(), |_, window, _| focus.is_focused(window)).unwrap()
    }
}

fn named(names: &[&str]) -> Vec<ItemPlan> {
    names.iter().map(|name| ItemPlan::named(name)).collect()
}

struct TabKeys {
    close: &'static [&'static str],
    next: &'static str,
    previous: &'static str,
    split: &'static str,
    folder: &'static str,
}

const MAC: TabKeys = TabKeys { close: &["cmd-w"], next: "cmd-}", previous: "cmd-{", split: "cmd-\\", folder: "cmd-o" };
const PC: TabKeys = TabKeys {
    close: &["ctrl-w", "ctrl-f4"],
    next: "ctrl-pagedown",
    previous: "ctrl-pageup",
    split: "ctrl-\\",
    folder: "ctrl-o",
};

fn tab_keys_act_once(cx: &mut TestAppContext, system: System, own: &TabKeys, other: &TabKeys) {
    let (_guard, folder) = dir();
    let _home = init_on_once(cx, TKIND_ALONE, system);
    let app = window_only(cx, Some(&folder));
    app.add_planned("tkind", named(&["t1", "t2", "t3", "t4"]), cx);
    let state = |cx: &mut TestAppContext| (app.tabs(cx), app.active_tab(cx).unwrap_or_default());
    let start = state(cx);
    for key in other.close.iter().chain([&other.next, &other.previous, &other.split, &other.folder]) {
        app.keys(key, cx);
        app.frame(cx);
        assert_eq!(state(cx), start, "{key} is another system's");
        assert_eq!(app.panels(cx).len(), 1, "{key} is another system's");
        assert!(!cx.did_prompt_for_paths(), "{key} is another system's");
    }
    app.keys(own.next, cx);
    assert_eq!(state(cx).1, "t1", "{}", own.next);
    app.keys(own.previous, cx);
    assert_eq!(state(cx).1, "t4", "{}", own.previous);
    for (key, left) in own.close.iter().zip([3, 2]) {
        app.keys(key, cx);
        app.wait_until(key, cx, |app, cx| app.tabs(cx).len() == left);
    }

    app.keys(own.folder, cx);
    assert!(cx.did_prompt_for_paths(), "{}", own.folder);
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();

    app.keys(own.split, cx);
    app.frame(cx);
    assert_eq!(app.panels(cx).len(), 2, "{}", own.split);

    app.keys("ctrl-r", cx);
    app.frame(cx);
    assert!(app.popup_open(cx), "ctrl-r");
}

// Break (bug): a default that never matches, a key that acts twice, or a Cmd key left on Linux.
#[gpui_kit::test]
fn macos_has_its_own_tab_keys(cx: &mut TestAppContext) {
    tab_keys_act_once(cx, System::Macos, &MAC, &PC);
}

#[gpui_kit::test]
fn windows_has_its_own_tab_keys(cx: &mut TestAppContext) {
    tab_keys_act_once(cx, System::Windows, &PC, &MAC);
}

#[gpui_kit::test]
fn linux_has_its_own_tab_keys(cx: &mut TestAppContext) {
    tab_keys_act_once(cx, System::Linux, &PC, &MAC);
}

// Break (bug): the app takes a program's key, or a terminal keeps a key the app has there.
#[gpui_kit::test]
fn in_a_terminal_the_programs_keys_stay_its_own_and_the_other_tab_keys_are_the_apps(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("raw"), "stty raw -echo\nprintf READY\ncat -v\n").unwrap();
    let _home = init_on_once(cx, TERMINAL, System::Linux);
    let app = window_only(cx, Some(&folder));
    app.click("new-terminal", cx);
    app.wait_for_shells(cx);
    app.run("sh raw", cx);
    app.wait_for_text("READY", cx);
    app.keys("ctrl-w ctrl-r ctrl-o ctrl-\\ z", cx);
    app.wait_for_text("READY^W^R^O^\\z", cx);
    assert_eq!(app.tabs(cx), ["sh 1", "sh 2"]);
    assert_eq!(app.panels(cx).len(), 1);
    assert!(!app.popup_open(cx) && !cx.did_prompt_for_paths());
    for key in ["ctrl-pagedown", "ctrl-pageup"] {
        let other = if app.active_tab(cx).as_deref() == Some("sh 1") { "sh 2" } else { "sh 1" };
        app.keys(key, cx);
        app.frame(cx);
        assert_eq!(app.active_tab(cx).as_deref(), Some(other), "{key}");
    }
    app.keys("ctrl-pagedown", cx);
    app.frame(cx);
    app.keys("ctrl-f4", cx);
    app.wait_until("the idle tab to close", cx, |app, cx| app.tabs(cx) == ["sh 2"]);
}

// Break (bug): a Mac program loses Ctrl+R, or Cmd+O is left to the terminal.
#[gpui_kit::test]
fn in_a_mac_terminal_ctrl_r_is_the_programs_and_cmd_o_opens_a_folder(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("raw"), "stty raw -echo\nprintf READY\ncat -v\n").unwrap();
    let _home = init_on_once(cx, TERMINAL, System::Macos);
    let app = window_only(cx, Some(&folder));
    app.click("new-terminal", cx);
    app.wait_for_shells(cx);
    app.run("sh raw", cx);
    app.wait_for_text("READY", cx);
    app.keys("ctrl-r z", cx);
    app.wait_for_text("READY^Rz", cx);
    assert!(!app.popup_open(cx));
    app.keys("cmd-o", cx);
    assert!(cx.did_prompt_for_paths());
}

// Break (bug): a question skipped or asked twice, or off macOS the window closing for want of a tab.
#[gpui_kit::test]
fn the_close_key_asks_as_the_x_does_and_takes_the_question_away_at_the_second_press(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let _home = init_on_once(cx, TKIND_ALONE, System::Linux);
    let app = window_only(cx, Some(&folder));
    app.keys("ctrl-w", cx);
    app.keys("ctrl-f4", cx);
    app.frame(cx);
    assert!(app.alive(cx) && app.window_lines(cx).is_none(), "without a tab the window stays");

    app.add_planned(
        "tkind",
        vec![
            ItemPlan::named("busy").running(Running::Front(Some("vim".into()))),
            ItemPlan::named("unsaved").unsaved(Saved::Done),
        ],
        cx,
    );
    for tab in ["unsaved", "busy"] {
        app.select_tab(tab, cx);
        app.close_tab(tab, cx);
        let by_x = app.wait_tab_question(cx);
        app.close_tab(tab, cx);
        assert_eq!(app.tab_lines(cx), None, "{tab}: the x again");

        app.keys("ctrl-w", cx);
        assert_eq!(app.wait_tab_question(cx), by_x, "{tab}");
        app.keys("ctrl-w", cx);
        app.frame(cx);
        assert_eq!(app.tab_lines(cx), None, "{tab}: the key again");
        assert_eq!(app.tabs(cx), ["busy", "unsaved"], "{tab}");
    }
}

// Break (bug): the key closes a tab of a hidden panel, or none with the focus outside the panels.
#[gpui_kit::test]
fn the_close_key_closes_in_the_panel_in_use_and_never_a_hidden_tab(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let _home = init_on_once(cx, TABS_AND_TREE, System::Macos);
    let app = window_only(cx, Some(&folder));
    app.add_planned("tkind", named(&["t1", "t2"]), cx);
    app.add_planned("ukind", named(&["u1", "u2", "u3"]), cx);

    app.focus_side_view(cx);
    app.keys("cmd-w", cx);
    app.wait_until("u3 to close", cx, |app, cx| !app.shows(app.numbered("tab", "u3", cx), cx));
    assert!(app.shows(app.numbered("tab", "t2", cx), cx));

    app.hide_panel_of("u2", "kind-ukind", cx);
    app.focus_side_view(cx);
    app.keys("cmd-w", cx);
    app.wait_until("t2 to close", cx, |app, cx| !app.shows(app.numbered("tab", "t2", cx), cx));

    app.hide_panel_of("t1", "kind-tkind", cx);
    let hidden = app.strips(cx);
    assert!(hidden.iter().all(|(.., shown)| !shown), "the setup: {hidden:?}");
    app.keys("cmd-w", cx);
    app.frame(cx);
    assert!(app.alive(cx) && app.window_lines(cx).is_none(), "the window stays");
    assert_eq!(app.strips(cx), hidden);
}

// Break (bug): the tabs stop at the ends, the keyboard stays behind, or the key acts in another panel.
#[gpui_kit::test]
fn the_tabs_of_the_panel_in_use_are_a_ring(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let _home = init_on_once(cx, TABS_AND_TREE, System::Linux);
    let app = window_only(cx, Some(&folder));
    app.add_planned("ukind", named(&["u1"]), cx);
    app.add_planned("tkind", named(&["t1", "t2", "t3"]), cx);
    let active = |tab: &str, app: &Fixture, cx: &mut TestAppContext| {
        app.strips(cx).into_iter().find(|(tabs, ..)| tabs.iter().any(|t| t == tab)).unwrap().1
    };

    app.keys("ctrl-pagedown", cx);
    app.frame(cx);
    assert_eq!((active("t1", &app, cx), active("u1", &app, cx)), ("t1".into(), "u1".into()));
    assert!(app.opened_has_focus(1, cx), "t1 has the keyboard");
    app.keys("ctrl-pageup", cx);
    app.frame(cx);
    assert_eq!(active("t1", &app, cx), "t3");
    assert!(app.opened_has_focus(3, cx), "t3 has the keyboard");

    app.select_tab("u1", cx);
    app.focus_side_view(cx);
    app.keys("ctrl-pagedown", cx);
    app.frame(cx);
    assert!(app.side_view_has_focus(cx), "one tab: nothing");

    app.hide_panel_of("u1", "kind-ukind", cx);
    app.hide_panel_of("t1", "kind-tkind", cx);
    let hidden = app.strips(cx);
    assert!(hidden.iter().all(|(.., shown)| !shown), "the setup: {hidden:?}");
    app.keys("ctrl-pagedown", cx);
    app.frame(cx);
    assert_eq!(app.strips(cx), hidden);
}

// Break (bug): a tab key leaves the question, the menu or the popup open over the tab it goes to.
#[gpui_kit::test]
fn a_tab_key_closes_what_is_open_and_then_acts(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let _home = init_on_once(cx, TKIND_ALONE, System::Linux);
    let app = window_only(cx, Some(&folder));
    let busy = ItemPlan::named("busy").running(Running::Front(Some("vim".into())));
    app.add_planned("tkind", vec![ItemPlan::named("idle"), busy], cx);

    app.keys("ctrl-w", cx);
    app.wait_tab_question(cx);
    app.keys("ctrl-pagedown", cx);
    app.frame(cx);
    assert_eq!((app.tab_lines(cx), app.active_tab(cx).as_deref()), (None, Some("idle")), "the question");

    let panel = app.panel_numbers(cx)[0];
    app.right_click_in(panel, "strip-empty", cx);
    app.keys("ctrl-pageup", cx);
    app.frame(cx);
    assert!(app.split_menu(cx).is_none(), "the menu");
    assert_eq!(app.active_tab(cx).as_deref(), Some("busy"));

    app.click("open-project", cx);
    assert!(app.popup_open(cx), "the setup: the popup");
    app.keys("ctrl-pagedown", cx);
    app.frame(cx);
    assert!(!app.popup_open(cx), "the popup");
    assert_eq!(app.active_tab(cx).as_deref(), Some("idle"));
}

// Break (bug): the key makes another panel than the menu's Split Right, or acts where that entry is disabled.
#[gpui_kit::test]
fn split_right_makes_the_menus_panel_and_nothing_where_the_menu_cannot(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let _home = init_on_once(cx, TKIND_ALONE, System::Linux);
    let app = window_only(cx, Some(&folder));
    app.add_planned("tkind", named(&["t1"]), cx);
    let first = app.panel_numbers(cx)[0];

    app.click("open-project", cx);
    app.keys("ctrl-\\", cx);
    app.frame(cx);
    assert!(!app.popup_open(cx), "the popup goes first");
    let numbers = app.panel_numbers(cx);
    assert_eq!(numbers.len(), 2);
    let (left, right) = (app.panel_rect(first, cx), app.panel_rect(numbers[1], cx));
    assert!(right.0 > left.0 && right.1 == left.1, "beside, not below: {left:?} {right:?}");

    app.resize(640., 400., cx);
    let disabled = |app: &Fixture, cx: &mut TestAppContext| {
        let panel = app.panel_numbers(cx)[0];
        app.right_click_in(panel, "strip-empty", cx);
        let row = app.menu(cx).into_iter().find(|(text, ..)| text == "Split Right").unwrap();
        app.keys("escape", cx);
        app.frame(cx);
        !row.2
    };
    assert!(disabled(&app, cx), "the setup: no room");
    let before = app.strips(cx);
    app.keys("ctrl-\\", cx);
    app.frame(cx);
    assert_eq!(app.strips(cx), before, "no room");

    app.resize(1280., 800., cx);
    let ports = app.ports(cx);
    cx.update(|cx| ports.folder_gone.report(cx));
    app.frame(cx);
    assert!(disabled(&app, cx), "the setup: gone");
    app.keys("ctrl-\\", cx);
    app.frame(cx);
    assert_eq!(app.strips(cx), before, "the folder is gone");
}

// Break (bug): the key splits a panel of files, which has nothing to put in a second one.
#[gpui_kit::test]
fn split_right_does_nothing_on_a_hint_panel(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let _home = init_on_once(cx, EDITOR_ONLY, System::Linux);
    let app = window_only(cx, Some(&folder));
    app.open_keep("/proj/a.rs", cx);
    let before = app.strips(cx);
    app.keys("ctrl-\\", cx);
    app.frame(cx);
    assert_eq!(app.strips(cx), before);
}

// Break (bug): a second popup over the first, or the start screen's window getting one.
#[gpui_kit::test]
fn open_project_needs_a_folder_and_no_popup_while_open_folder_needs_neither(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let _home = init_on_once(cx, TKIND_ALONE, System::Linux);
    let none = window_only(cx, None);
    none.keys("ctrl-r", cx);
    none.frame(cx);
    assert!(!none.popup_open(cx), "no folder");
    none.keys("ctrl-o", cx);
    assert!(cx.did_prompt_for_paths(), "no folder");
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();

    let app = window_only(cx, Some(&folder));
    app.keys("ctrl-r", cx);
    app.frame(cx);
    app.keys("a b", cx);
    app.keys("ctrl-r", cx);
    app.frame(cx);
    assert_eq!(app.popup(cx).map(|popup| popup.search).as_deref(), Some("ab"), "the same popup");

    app.keys("ctrl-o", cx);
    app.frame(cx);
    assert!(!app.popup_open(cx), "the popup goes first");
    assert!(cx.did_prompt_for_paths());
}

// Break (bug): a key acts behind a dialog.
#[gpui_kit::test]
fn under_a_dialog_none_of_the_keys_acts(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let _home = init_on_once(cx, TKIND_ALONE, System::Macos);
    let app = window_only(cx, Some(&folder));
    let busy = ItemPlan::named("busy").running(Running::Front(Some("vim".into())));
    app.add_planned("tkind", vec![ItemPlan::named("idle"), busy], cx);
    app.keys("cmd-q", cx);
    app.wait_until("Cmd+Q to ask", cx, |app, cx| app.window_lines(cx).is_some());
    let before = app.strips(cx);
    for key in ["cmd-w", "cmd-}", "cmd-{", "cmd-\\", "cmd-o", "ctrl-r"] {
        app.keys(key, cx);
        app.frame(cx);
        assert_eq!(app.strips(cx), before, "{key}");
        assert!(app.window_lines(cx).is_some() && app.tab_lines(cx).is_none(), "{key}");
        assert!(!app.popup_open(cx) && !cx.did_prompt_for_paths(), "{key}");
    }
}

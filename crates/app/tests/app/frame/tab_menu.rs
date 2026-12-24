//! The closing items of a tab's menu: which rows the menu has, what each closes and which
//! tab is active then. The questions are in `tab_menu_close`.

use gpui_kit::SharedString;

use super::close_support::*;
use super::look_kind::*;
use super::*;

pub(super) const CLOSING: [&str; 5] = ["Close", "Close Others", "Close to the Right", "Close to the Left", "Close All"];
const PANEL_ROWS: [&str; 6] = ["Split Right", "Split Down", "Move Left", "Move Right", "Move Up", "Move Down"];

impl Fixture {
    pub(super) fn right_click_tab(&self, panel: u32, name: &str, cx: &mut TestAppContext) {
        let tab = self.numbered("tab", name, cx);
        self.right_click_in(panel, tab, cx);
    }

    pub(super) fn use_menu(&self, row: &'static str, cx: &mut TestAppContext) {
        cx.update_window(self.window.into(), |_, window, cx| window.within("split-menu").click(row, cx)).unwrap();
        cx.run_until_parked();
        self.frame(cx);
    }

    pub(crate) fn close_from(&self, name: &str, row: &'static str, cx: &mut TestAppContext) {
        let panel = self.panel_numbers(cx)[0];
        self.right_click_tab(panel, name, cx);
        self.use_menu(row, cx);
    }

    fn texts(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.menu(cx).into_iter().map(|row| row.0).collect()
    }

    fn disabled_closing(&self, cx: &mut TestAppContext) -> Vec<String> {
        let rows = self.menu(cx);
        rows.into_iter()
            .take(5)
            .filter(|row| !row.2)
            .map(|row| {
                assert_eq!(row.1, "nothing to close", "{}", row.0);
                row.0
            })
            .collect()
    }
}

fn all_rows() -> Vec<String> {
    CLOSING.iter().chain(&PANEL_ROWS).map(|row| row.to_string()).collect()
}

fn three(cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture, u32) {
    let (guard, _folder, app) = open_items(3, cx);
    // Without a probe an item closes at once, on the test's own thread.
    for number in 1..=3 {
        script(number).no_probe();
    }
    let panel = app.panel_numbers(cx)[0];
    (guard, app, panel)
}

// Breaks: rows missing or out of order, the menu acting on the active tab, the tab under the pointer activated
// or not marked, or closing items on the strip outside a tab.
#[gpui_kit::test]
fn a_tabs_menu_holds_the_closing_items_first_and_the_rest_of_the_strip_does_not(cx: &mut TestAppContext) {
    let (_guard, app, panel) = three(cx);
    app.right_click_tab(panel, "script 2", cx);
    assert_eq!(app.texts(cx), all_rows());
    assert_eq!(app.disabled_closing(cx), Vec::<String>::new());
    assert_eq!(app.active_tab(cx).as_deref(), Some("script 3"));
    app.hover("split-menu", cx);
    app.frame(cx);
    assert!(app.shows(app.numbered("close", "script 2", cx), cx), "the menu's tab is drawn hovered");
    assert!(!app.shows(app.numbered("close", "script 1", cx), cx), "no other one");
    app.keys("escape", cx);
    for id in ["strip-empty", "new-script"] {
        app.right_click_in(panel, id, cx);
        assert_eq!(app.texts(cx), PANEL_ROWS, "{id}");
        app.keys("escape", cx);
    }
    app.right_click_in(panel, "strip-empty", cx);
    app.right_click_tab(panel, "script 1", cx);
    assert_eq!(app.texts(cx), all_rows());
    assert_eq!(app.disabled_closing(cx), ["Close to the Left"]);
}

// Breaks: an item that would close nothing stays enabled, or a disabled one does something.
#[gpui_kit::test]
fn the_items_with_nothing_to_close_are_disabled_with_the_reason(cx: &mut TestAppContext) {
    let (_guard, app, panel) = three(cx);
    app.right_click_tab(panel, "script 3", cx);
    assert_eq!(app.disabled_closing(cx), ["Close to the Right"]);
    app.use_menu("close-to-the-right", cx);
    assert!(app.split_menu(cx).is_some(), "a disabled item keeps the menu");
    assert_eq!(app.tabs(cx).len(), 3);
    app.keys("escape", cx);
    app.close_from("script 2", "close-others", cx);
    assert_eq!(app.tabs(cx), ["script 2"]);
    app.right_click_tab(panel, "script 2", cx);
    assert_eq!(app.disabled_closing(cx), ["Close Others", "Close to the Right", "Close to the Left"]);
}

// Breaks: Shift+F10 on a focused tab acting on another tab, not highlighting the first row, or the keyboard
// lost with the closed tab.
#[gpui_kit::test]
fn shift_f10_on_a_focused_tab_means_that_tab(cx: &mut TestAppContext) {
    let (_guard, app, _panel) = three(cx);
    let focus = app.numbered("focus-tab", "script 1", cx);
    app.tab_to(cx, |app, cx| app.shows(focus.clone(), cx));
    app.keys("shift-f10", cx);
    app.frame(cx);
    let rows = app.menu(cx);
    assert_eq!((rows[0].0.as_str(), rows[0].3), ("Close", true));
    assert!(!rows[3].2, "nothing left of the first tab");
    app.press_enter(cx);
    app.frame(cx);
    assert_eq!(app.tabs(cx), ["script 2", "script 3"]);
    assert!(app.item_has_focus(3, cx), "the keys go to the active item");
}

// Breaks: a pinned tab offered the items, closed by one, or counted as something to close.
#[gpui_kit::test]
fn a_pinned_tab_gets_no_closing_item_and_none_closes_it(cx: &mut TestAppContext) {
    let (_guard, app, panel) = three(cx);
    let number: u32 = app.numbered("tab", "script 1", cx)["tab-".len()..].parse().unwrap();
    assert!(cx.update(|cx| app.app.update(cx, |window, cx| window.make_pinned(number, cx))));
    cx.run_until_parked();
    app.frame(cx);
    assert_eq!(app.tabs(cx), ["script 1", "script 2", "script 3"]);
    app.right_click_tab(panel, "script 1", cx);
    assert_eq!(app.texts(cx), PANEL_ROWS);
    app.keys("escape", cx);
    app.right_click_tab(panel, "script 2", cx);
    assert_eq!(app.disabled_closing(cx), ["Close to the Left"]);
    app.use_menu("close-all", cx);
    app.wait_until("the others to close", cx, |app, cx| app.tabs(cx) == ["script 1"]);
}

// Breaks: the tab's tooltip comes up over the menu's rows.
#[gpui_kit::test]
fn no_tab_has_a_tooltip_while_a_menu_is_open(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, LKIND_ALONE, Some(&folder));
    let item = app.add_look("lkind", look("a.rs"), cx);
    app.add_look("lkind", look("b.rs"), cx);
    let panel = app.panel_numbers(cx)[0];
    let tooltip = ("/proj/a.rs".to_string(), None);
    assert_eq!(app.drawn_tab(&item, cx).tooltip, tooltip);
    app.hover(Fixture::tab_el(&item), cx);
    for id in [Fixture::tab_el(&item), "strip-empty".to_string()] {
        app.right_click_in(panel, id, cx);
        app.advance(Duration::from_secs(2), cx);
        assert_eq!(app.drawn_tab(&item, cx).tooltip, (String::new(), None), "none is handed to draw");
        app.keys("escape", cx);
        app.frame(cx);
    }
    assert_eq!(app.drawn_tab(&item, cx).tooltip, tooltip, "back once the menu closed");
}

// Breaks: the tab's tooltip, shown while the pointer stays on the x, lies over the question's title.
#[gpui_kit::test]
fn no_tooltip_comes_up_on_a_tab_while_its_close_question_is_open(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, LKIND_ALONE, Some(&folder));
    let item = app.add_look("lkind", look("a.rs"), cx);
    let unsaved = contract::Unsaved { name: "a.rs".into(), path: "/proj/a.rs".into(), deleted: false, can_save: true };
    item.change(true, cx, |model| model.unsaved = Some(unsaved));
    app.frame(cx);
    app.click(SharedString::from(Fixture::close_el(&item)), cx);
    assert!(app.tab_lines(cx).is_some(), "the setup: the question is open");
    app.hover(SharedString::from(Fixture::close_el(&item)), cx);
    app.advance(Duration::from_secs(2), cx);
    assert_eq!(app.drawn_tab(&item, cx).tooltip, (String::new(), None), "none is handed to draw");
}

/// Five tabs "t1".."t5", the first a preview tab, which stands first, and a second panel with "t6".
fn five(cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture, u32) {
    let (guard, folder) = dir();
    let app = open_list(cx, TKIND_ALONE, Some(&folder));
    plan_items((1..=6).map(|n| ItemPlan::named(&format!("t{n}"))).collect());
    app.add_items(5, cx);
    let panel = app.panel_numbers(cx)[0];
    app.split(panel, cx);
    let preview: u32 = app.numbered("tab", "t1", cx)["tab-".len()..].parse().unwrap();
    assert!(cx.update(|cx| app.app.update(cx, |window, cx| window.make_preview(preview, cx))));
    cx.run_until_parked();
    app.frame(cx);
    (guard, app, panel)
}

fn tabs_of(app: &Fixture, panel: u32, cx: &mut TestAppContext) -> (Vec<String>, String) {
    let found = app.panels(cx).into_iter().find(|p| p.id == panel).expect("the panel is there");
    (found.tabs, found.active)
}

fn names(numbers: &[u32]) -> Vec<String> {
    numbers.iter().map(|n| format!("t{n}")).collect()
}

// Breaks: an item closes the wrong tabs, another panel's, or leaves the wrong tab active (the active one when it
// stays, else the menu's).
#[gpui_kit::test]
fn each_item_closes_exactly_its_tabs_and_leaves_the_right_one_active(cx: &mut TestAppContext) {
    // (the active tab, the menu's tab, the item, what stays, the active one then)
    let cases: [(&str, &str, &'static str, &[u32], u32); 8] = [
        ("t3", "t3", "close", &[1, 2, 4, 5], 4),
        ("t1", "t3", "close", &[1, 2, 4, 5], 1),
        ("t5", "t2", "close-others", &[2], 2),
        ("t5", "t2", "close-to-the-right", &[1, 2], 2),
        ("t1", "t2", "close-to-the-right", &[1, 2], 1),
        ("t1", "t4", "close-to-the-left", &[4, 5], 4),
        ("t5", "t4", "close-to-the-left", &[4, 5], 5),
        ("t2", "t2", "close-others", &[2], 2),
    ];
    for (active, anchor, row, stays, then) in cases {
        let (_guard, app, panel) = five(cx);
        app.select_tab(active, cx);
        app.frame(cx);
        app.right_click_tab(panel, anchor, cx);
        app.use_menu(row, cx);
        assert_eq!(tabs_of(&app, panel, cx), (names(stays), format!("t{then}")), "{active} {anchor} {row}");
        assert_eq!(app.panels(cx).len(), 2, "{row}: the other panel is untouched");
        assert!(app.window_lines(cx).is_none() && app.tab_lines(cx).is_none(), "{row}: nothing to ask");
        cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
    }
    let (_guard, app, panel) = five(cx);
    app.right_click_tab(panel, "t3", cx);
    app.use_menu("close-all", cx);
    let panels = app.panels(cx);
    assert_eq!(panels.iter().map(|p| p.tabs.clone()).collect::<Vec<_>>(), [names(&[6])], "the panel goes with its tabs");
}

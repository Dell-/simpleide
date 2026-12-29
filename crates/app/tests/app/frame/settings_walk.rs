//! Walking the page of keyboard shortcuts: the left list, the rows and the keys that move between them.

use ::frame::test_support::settings_lines;
use component_set::Choices;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, ElementId, ScrollDelta, TestAppContext, VisualTestContext, point, px};
use workbench::shortcuts::System;

use super::settings_page::{DRAWN, opened};
use super::settings_search::NOTHING;
use super::support::Fixture;

const GROUPS: [&str; 8] = ["long", "general", "tabs", "text", "terminal", "command-line", "lists", "window"];

impl Fixture {
    fn assert_focus_seen(&self, cx: &mut TestAppContext) {
        let outline = self.placed(&["settings-row-focus".into()], cx).expect("a focused row");
        let rows = self.placed(&["settings-rows".into()], cx).expect("the rows");
        assert!(outline.top() >= rows.top() - px(1.) && outline.bottom() <= rows.bottom() + px(1.), "{outline:?}");
    }

    /// The group whose entry of the left list is the chosen one; none: the page's own entry.
    fn chosen(&self, cx: &mut TestAppContext) -> Option<&'static str> {
        cx.update_window(self.window.into(), |_, window, _| {
            GROUPS.into_iter().find(|group| {
                let entry =
                    window.try_find(ElementId::from(gpui_kit::SharedString::from(format!("settings-nav-{group}"))));
                entry.is_some_and(|entry| entry.selected() == Some(true))
            })
        })
        .unwrap()
    }

    /// Whether the focused row is `row`, and seen whole.
    pub(super) fn row_has_focus(&self, row: &'static str, cx: &mut TestAppContext) -> bool {
        let outline = self.placed(&["settings-row-focus".into()], cx);
        let outline = outline.unwrap_or_else(|| panic!("no focused row, looked for {row}"));
        let rows = self.placed(&["settings-rows".into()], cx).expect("the rows");
        let row = self.placed(&[row.into()], cx).expect("the row");
        row.contains(&outline.center()) && row.top() >= rows.top() - px(1.) && row.bottom() <= rows.bottom() + px(1.)
    }
}

// Break (bug): the left list and the page disagree about where the page is.
#[gpui_kit::test]
fn the_left_list_scrolls_the_page_and_follows_it(cx: &mut TestAppContext) {
    let (_home, app) = opened(cx, DRAWN, System::Linux, &Choices::all_on());
    assert_eq!(app.chosen(cx), None);
    let at_top = app.placed(&["settings-row-kept".into()], cx).expect("a row");

    app.clicked("settings-nav-terminal", cx);
    assert_eq!(app.chosen(cx), Some("terminal"));
    let rows = app.placed(&["settings-rows".into()], cx).expect("the rows");
    let kept = app.placed(&["settings-row-kept".into()], cx).expect("a row");
    assert!(kept.top() > rows.top() && kept.top() - rows.top() < px(100.), "{kept:?} in {rows:?}");

    app.clicked("settings-nav-page-shortcuts", cx);
    assert_eq!(app.chosen(cx), None);
    assert_eq!(app.placed(&["settings-row-kept".into()], cx), Some(at_top));

    let down = ScrollDelta::Pixels(point(px(0.), px(-200.)));
    cx.update_window(app.window.into(), |_, window, cx| window.scroll("settings-rows", down, cx)).unwrap();
    app.frame(cx);
    assert!(app.chosen(cx).is_some(), "scrolled");

    app.clicked("settings-nav-tabs", cx);
    for (key, chosen) in [
        ("down", Some("text")),
        ("up", Some("tabs")),
        ("up", Some("general")),
        ("up", Some("long")),
        ("up", None),
        ("up", None),
    ] {
        app.pressed(key, cx);
        assert_eq!(app.chosen(cx), chosen, "after {key}");
    }
    // The last group cannot come to the top, and is the chosen one all the same.
    app.clicked("settings-nav-window", cx);
    assert_eq!(app.chosen(cx), Some("window"));

    app.clicked("settings-nav-page-shortcuts", cx);
    app.clicked("settings-search", cx);
    app.typed("f7", cx);
    assert_eq!(app.chosen(cx), None);
}

// Break (bug): the rows are not walked by the keyboard, the focused row is out of sight, or a key leaves the rows.
#[gpui_kit::test]
fn the_rows_are_one_tab_stop_walked_by_keys(cx: &mut TestAppContext) {
    let (_home, app) = opened(cx, DRAWN, System::Linux, &Choices::all_on());
    app.pressed("tab", cx);
    app.pressed("down", cx);
    assert_eq!(app.chosen(cx), Some("long"), "the first Tab reaches the left list");
    app.pressed("up", cx);
    app.pressed("tab", cx);
    app.pressed("tab", cx);
    assert!(app.row_has_focus("settings-row-many", cx));
    let line = app.placed(&["settings-row-focus".into()], cx).expect("a focused row");
    let row = app.placed(&["settings-row-many".into()], cx).expect("the row");
    assert_eq!((line.left(), line.right()), (row.left() - px(5.), row.right() + px(5.)), "clear of the text");
    app.pressed("down", cx);
    assert!(!app.row_has_focus("settings-row-many", cx));
    app.pressed("up", cx);
    assert!(app.row_has_focus("settings-row-many", cx));
    app.pressed("end", cx);
    assert!(app.row_has_focus("settings-row-quit", cx));
    app.pressed("home", cx);
    assert!(app.row_has_focus("settings-row-many", cx));
    app.pressed("pagedown", cx);
    let after = app.placed(&["settings-row-focus".into()], cx).expect("a focused row");
    let rows = app.placed(&["settings-rows".into()], cx).expect("the rows");
    assert!(after.top() >= rows.top() && after.bottom() <= rows.bottom(), "{after:?} in {rows:?}");
    app.pressed("pagedown", cx);
    app.pressed("pageup", cx);
    app.pressed("pageup", cx);
    assert!(app.row_has_focus("settings-row-many", cx));
    app.press_enter(cx);
    app.pressed("space", cx);
    // Enter opened the row: the first Escape stops it, the second closes it.
    app.pressed("escape escape", cx);
    assert!(app.row_has_focus("settings-row-many", cx));
}

// Break (bug): a real Enter closes Settings, or takes the focus from where it was.
#[gpui_kit::test]
fn enter_leaves_the_window_open_wherever_the_focus_is(cx: &mut TestAppContext) {
    let (_home, app) = opened(cx, DRAWN, System::Linux, &Choices::all_on());
    let all = app.found(cx);
    let enter = |cx: &mut TestAppContext, place: &str| {
        app.press_enter(cx);
        app.frame(cx);
        let open = cx.update_window(app.window.into(), |_, window, cx| settings_lines(window, cx).is_some()).unwrap();
        assert!(open, "Enter in {place}");
    };

    enter(cx, "the empty search field");
    app.typed("f7", cx);
    assert_ne!(app.found(cx), all, "the field kept the focus");
    enter(cx, "the search field with a text");
    app.typed("9", cx);
    assert_eq!(app.found(cx), ["Action", NOTHING], "the field kept the focus");
    app.pressed("escape", cx);

    app.pressed("tab", cx);
    enter(cx, "the left list");
    app.pressed("down", cx);
    assert_eq!(app.chosen(cx), Some(GROUPS[0]), "the left list kept the focus");

    app.pressed("tab", cx);
    app.pressed("tab", cx);
    enter(cx, "a row");
    app.pressed("escape escape", cx);
    app.pressed("down", cx);
    assert!(app.row_has_focus("settings-row-open-project", cx), "the rows kept the focus");

    app.clicked("settings-header", cx);
    enter(cx, "the header");
    app.blur(cx);
    enter(cx, "nothing");
}

// Break (bug): Tab reaches the x before the page, leaves the window, or Escape on the x closes it over a search.
#[gpui_kit::test]
fn tab_goes_round_the_field_the_list_the_rows_and_the_x(cx: &mut TestAppContext) {
    const OUTLINES: [&str; 4] =
        ["settings-nav-focus", "focus-settings-side-global", "settings-row-focus", "focus-settings-close"];
    let (_home, app) = opened(cx, DRAWN, System::Linux, &Choices::all_on());
    let all = app.found(cx);
    let outlined = |cx: &mut TestAppContext| {
        OUTLINES.into_iter().filter(|id| app.placed(&[(*id).into()], cx).is_some()).collect::<Vec<_>>()
    };
    let field_has_focus = |cx: &mut TestAppContext| {
        app.typed("f7", cx);
        let typed = app.found(cx) != all;
        app.pressed("escape", cx);
        typed && app.found(cx) == all
    };

    assert!(field_has_focus(cx), "it opens in the field");
    for outline in OUTLINES {
        app.pressed("tab", cx);
        assert_eq!(outlined(cx), [outline]);
    }
    app.pressed("tab", cx);
    assert!(outlined(cx).is_empty() && field_has_focus(cx), "round to the field");
    for outline in OUTLINES.into_iter().rev() {
        app.pressed("shift-tab", cx);
        assert_eq!(outlined(cx), [outline]);
    }
    app.pressed("shift-tab", cx);
    assert!(outlined(cx).is_empty() && field_has_focus(cx), "back to the field");

    app.typed("f7", cx);
    app.pressed("shift-tab", cx);
    assert_eq!(outlined(cx), ["focus-settings-close"]);
    app.pressed("escape", cx);
    assert_eq!(app.found(cx), all, "Escape on the x clears the search");
    assert!(field_has_focus(cx), "and the focus is in the field");
}

// Break (bug): after the left list, the wheel or a click the focused row is one that is not seen, and the next key
// throws the page back to it.
#[gpui_kit::test]
fn the_focused_row_is_the_one_the_page_was_brought_to(cx: &mut TestAppContext) {
    let (_home, app) = opened(cx, DRAWN, System::Linux, &Choices::all_on());
    // Only an active window reports that the focus arrived somewhere.
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    cx.run_until_parked();

    app.pressed("tab", cx);
    for _ in 0..5 {
        app.pressed("down", cx);
    }
    assert_eq!(app.chosen(cx), Some("terminal"), "the setup");
    app.pressed("tab", cx);
    app.pressed("tab", cx);
    assert!(app.row_has_focus("settings-row-kept", cx), "the left list's group");
    app.pressed("down", cx);
    assert!(app.row_has_focus("settings-row-free", cx));

    app.clicked("settings-nav-page-shortcuts", cx);
    app.clicked("settings-search", cx);
    let down = ScrollDelta::Pixels(point(px(0.), px(-600.)));
    cx.update_window(app.window.into(), |_, window, cx| window.scroll("settings-rows", down, cx)).unwrap();
    app.frame(cx);
    let seen = app.placed(&["settings-row-kept".into()], cx).expect("a row");
    app.pressed("tab", cx);
    app.pressed("tab", cx);
    app.pressed("tab", cx);
    app.assert_focus_seen(cx);
    let after = app.placed(&["settings-row-kept".into()], cx).expect("a row");
    assert!((after.top() - seen.top()).abs() < px(60.), "the page stays: {seen:?} {after:?}");

    cx.update_window(app.window.into(), |_, window, cx| window.scroll("settings-rows", down, cx)).unwrap();
    app.frame(cx);
    let seen = app.placed(&["settings-row-kept".into()], cx).expect("a row");
    app.pressed("down", cx);
    app.assert_focus_seen(cx);
    let after = app.placed(&["settings-row-kept".into()], cx).expect("a row");
    assert!((after.top() - seen.top()).abs() < px(60.), "Down after the wheel: {seen:?} {after:?}");

    app.clicked("settings-nav-terminal", cx);
    app.pressed("down", cx);
    assert!(app.placed(&["settings-nav-focus".into()], cx).is_some(), "a key after a click shows the focus");
    app.clicked("settings-nav-terminal", cx);
    // On the name: a click on this computer's cell would open the row.
    let name = app.placed(&["settings-row-free".into(), "settings-name".into()], cx).expect("the name");
    VisualTestContext::from_window(app.window.into(), cx).simulate_click(name.center(), Default::default());
    app.frame(cx);
    app.pressed("down", cx);
    assert!(app.row_has_focus("settings-row-noted", cx), "from the row that was clicked");
}

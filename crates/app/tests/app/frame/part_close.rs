//! A tab its own part takes back through `Placement::close` changes no focus and no active tab.

use contract::{FileRequest, Opening};
use gpui_kit::FocusHandle;

use super::test_kind::*;
use super::*;

/// Two kept tabs with the first one active, and the focus on the tree.
fn two_tabs_and_the_tree(cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture, FocusHandle) {
    let (guard, folder) = dir();
    let app = open_list(cx, EDITOR_TERMINAL_TREE, Some(&folder));
    app.open_keep("/proj/a.rs", cx);
    app.open_keep("/proj/b.rs", cx);
    app.select_tab("a.rs", cx);
    let tree = side_view_focus().first().cloned().expect("the side view was made");
    cx.update_window(app.window.into(), |_, window, cx| window.focus(&tree, cx)).unwrap();
    app.frame(cx);
    (guard, app, tree)
}

impl Fixture {
    fn take_back(&self, n: usize, cx: &mut TestAppContext) {
        cx.update(|cx| placement().close(key(n), cx));
        cx.run_until_parked();
        self.frame(cx);
    }

    fn holds_focus(&self, handle: &FocusHandle, cx: &mut TestAppContext) -> bool {
        cx.update_window(self.window.into(), |_, window, _| handle.is_focused(window)).unwrap()
    }
}

// Breaks (bug): closing a tab that never had the focus moves it from the tree into a neighbour, so the next keys edit
// another file or reach a shell.
#[gpui_kit::test]
fn a_part_closing_a_tab_that_never_had_the_focus_leaves_it_where_it_is(cx: &mut TestAppContext) {
    let (_guard, app, tree) = two_tabs_and_the_tree(cx);
    set_focus_on_add(false);
    app.open_preview("/proj/p.rs", cx);
    app.take_back(2, cx);
    assert!(app.holds_focus(&tree, cx), "the focus stays on the tree");
    assert_eq!(app.panel_with("a.rs", cx).tabs, ["a.rs", "b.rs"]);
    assert_eq!(app.active_tab(cx).as_deref(), Some("a.rs"), "the tab shown before is shown again");
}

// Breaks (bug): a tab that took the focus and goes again leaves the focus in a neighbour, not where it was.
#[gpui_kit::test]
fn a_part_closing_a_tab_that_took_the_focus_gives_it_back(cx: &mut TestAppContext) {
    let (_guard, app, tree) = two_tabs_and_the_tree(cx);
    app.open_keep("/proj/c.rs", cx);
    assert!(app.holds_focus(&opened_items()[2].focus, cx), "precondition: the new tab has the focus");
    app.take_back(2, cx);
    assert!(app.holds_focus(&tree, cx), "the focus is back on the tree");
    assert_eq!(app.active_tab(cx).as_deref(), Some("a.rs"));
}

// Breaks (bug): a tab closed before the window drew it moves the focus at the next frame.
#[gpui_kit::test]
fn a_part_closing_a_tab_before_it_was_drawn_leaves_the_focus(cx: &mut TestAppContext) {
    let (_guard, app, tree) = two_tabs_and_the_tree(cx);
    let ports = app.ports(cx);
    cx.update(|cx| {
        (ports.open_file)(FileRequest { path: "/proj/c.rs".into(), at: None, opening: Opening::Keep }, cx);
        cx.defer(|cx| placement().close(key(2), cx));
    });
    cx.run_until_parked();
    app.frame(cx);
    assert!(app.holds_focus(&tree, cx));
    assert_eq!(app.panel_with("a.rs", cx).tabs, ["a.rs", "b.rs"]);
}

// Breaks (bug): the frame moves the focus while it draws, and the window keeps the old picture until the next input: the
// tree's row still outlined, no cursor in the text.
#[gpui_kit::test]
fn a_moved_focus_is_drawn_without_an_input(cx: &mut TestAppContext) {
    let (_guard, app, tree) = two_tabs_and_the_tree(cx);
    assert_eq!(drawn_with_focus(&tree), Some(true));
    let ports = app.ports(cx);
    cx.update(|cx| (ports.open_file)(FileRequest { path: "/proj/c.rs".into(), at: None, opening: Opening::Keep }, cx));
    cx.run_until_parked();
    // No `frame` here: it draws whether the window asked for it or not.
    assert_eq!((drawn_with_focus(&tree), drawn_with_focus(&opened_items()[2].focus)), (Some(false), Some(true)));
}

// Breaks (bug): the focus goes back to a tab that was closed meanwhile, and the keys go nowhere.
#[gpui_kit::test]
fn a_focus_whose_place_is_gone_goes_to_the_shown_tab(cx: &mut TestAppContext) {
    let (_guard, app, _) = two_tabs_and_the_tree(cx);
    let items = opened_items();
    cx.update_window(app.window.into(), |_, window, cx| window.focus(&items[0].focus, cx)).unwrap();
    app.frame(cx);
    app.open_keep("/proj/c.rs", cx);
    app.take_back(0, cx);
    assert!(app.holds_focus(&opened_items()[2].focus, cx), "precondition: the new tab has the focus");
    app.take_back(2, cx);
    assert!(app.holds_focus(&items[1].focus, cx), "the focus is on the tab left");
}

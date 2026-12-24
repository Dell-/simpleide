//! The file kind's icon, its hint popover, the preview tab's double click and the empty state.
//! The kind is the test one of `test_kind` ("Editor"); its hint phrases are the test kind's own data.

use contract::Opening;

use super::test_kind::*;
use super::*;

impl Fixture {
    fn tip(&self, key: &str, cx: &mut TestAppContext) -> String {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).kind_tooltip(key, window, cx)).unwrap()
    }

    fn state_of(&self, key: &str, cx: &mut TestAppContext) -> KindState {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).kind_icon(key, window, cx)).unwrap()
    }

    fn hint(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| self.app.read(cx).hint_text(cx))
    }

    fn previews(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.update(|cx| self.app.read(cx).preview_tabs(cx))
    }

    fn double_click(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) {
        cx.update_window(self.window.into(), |_, window, cx| window.double_click(id, cx)).unwrap();
        cx.run_until_parked();
        self.frame(cx);
    }

    fn tree_focused(&self, cx: &mut TestAppContext) -> bool {
        let tree = side_view_focus().first().cloned().expect("the side view was made");
        cx.update_window(self.window.into(), |_, window, _| tree.is_focused(window)).unwrap()
    }
}

// Breaks: a state's tooltip or click wrong in an icon state (a "Show" that does not focus, a hide that
// keeps the panel, the badge not counting a hidden panel's files). A bug.
#[gpui_kit::test]
fn the_file_icon_walks_its_states_hidden_shown_focused_with_its_count(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, EDITOR_TERMINAL_TREE, Some(&folder));
    assert_eq!(app.tip("editor", cx), "Editor - no file is open");
    assert_eq!(app.state_of("editor", cx), KindState::Absent);
    app.open_keep("/proj/a.rs", cx);
    app.open_keep("/proj/b.rs", cx);
    assert_eq!(app.tip("editor", cx), "Hide Editor", "the opened file has the focus");
    app.click("kind-editor", cx);
    app.frame(cx);
    assert_eq!(app.tip("editor", cx), "Show Editor - 2 open");
    assert_eq!(cx.update(|cx| app.app.read(cx).kind_badge_label("editor", cx)).as_deref(), Some("2"), "a hidden panel's files count");
    app.click("kind-editor", cx);
    app.frame(cx);
    assert_eq!(app.state_of("editor", cx), KindState::Focused, "show also focuses the active tab");
    app.select_tab("sh 1", cx);
    assert_eq!(app.tip("editor", cx), "Focus Editor");
    app.click("kind-editor", cx);
    app.frame(cx);
    assert_eq!(app.tip("editor", cx), "Hide Editor");
    // The Terminal's icon: "Hide Terminal" while focused, and its click still makes tabs.
    app.select_tab("sh 1", cx);
    assert_eq!(app.tip("terminal", cx), "Hide Terminal");
}

// Breaks: an icon that works with no room (a panel squeezed under its minimum), or one that says nothing about
// why. A bug ("Show Editor: not enough room", the click does nothing).
#[gpui_kit::test]
fn with_no_room_the_file_icon_says_so_and_a_click_does_nothing(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, EDITOR_TERMINAL_TREE, Some(&folder));
    app.resize(640., 400., cx);
    let upper = app.panel_with("sh 1", cx).id;
    app.split_down(upper, cx);
    app.frame(cx);
    let before = app.panels(cx);
    assert_eq!(app.tip("editor", cx), "Show Editor: not enough room", "absent, no room");
    app.click("kind-editor", cx);
    app.frame(cx);
    assert_eq!((app.panels(cx), app.hint(cx)), (before, None), "nothing happened");
}

// Breaks: a hint that does not open, the tree not focused, a wrong phrase for the side view, a second
// popover on the second click. A bug.
#[gpui_kit::test]
fn the_absent_icon_focuses_the_tree_and_toggles_the_hint(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, EDITOR_TERMINAL_TREE, Some(&folder));
    let before = (app.panels(cx), std::fs::read_dir(&folder).unwrap().count(), opened_items().len());
    app.click("kind-editor", cx);
    app.frame(cx);
    let after = (app.panels(cx), std::fs::read_dir(&folder).unwrap().count(), opened_items().len());
    assert_eq!(after, before, "the absent file icon creates no tab and no file");
    assert_eq!(app.hint(cx).as_deref(), Some(HINT_WITH_TREE));
    assert!(app.tree_focused(cx), "the side view's focus handle is focused");
    app.click("kind-editor", cx);
    app.frame(cx);
    assert_eq!(app.hint(cx), None, "a second click on the icon closes the hint and opens no second one");
    app.click("kind-editor", cx);
    assert_eq!(app.hint(cx).as_deref(), Some(HINT_WITH_TREE), "a third click opens it again");
}

// Breaks: a hint that stays after the next click anywhere, after Escape, or after the focus left the tree.
// A bug.
#[gpui_kit::test]
fn the_hint_closes_at_the_next_click_on_escape_and_when_the_focus_leaves_the_tree(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, EDITOR_TERMINAL_TREE, Some(&folder));
    app.click("kind-editor", cx);
    app.frame(cx);
    assert!(app.hint(cx).is_some(), "precondition: the hint is open");
    app.click("title-app", cx);
    app.frame(cx);
    assert_eq!(app.hint(cx), None, "the next click anywhere");
    app.click("kind-editor", cx);
    app.frame(cx);
    assert!(app.hint(cx).is_some());
    app.press_key("escape", cx);
    app.frame(cx);
    assert_eq!(app.hint(cx), None, "Escape");
    app.click("kind-editor", cx);
    app.frame(cx);
    assert!(app.hint(cx).is_some());
    app.blur(cx);
    assert_eq!(app.hint(cx), None, "the focus left the tree");
}

// Breaks: the "with a side view" phrase shown when none is registered (or the focus step failing without a
// tree). A bug.
#[gpui_kit::test]
fn without_a_side_view_the_hint_has_the_other_phrase(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, EDITOR_TERMINAL, Some(&folder));
    app.click("kind-editor", cx);
    app.frame(cx);
    assert_eq!(app.hint(cx).as_deref(), Some(HINT_WITHOUT_TREE));
}

// Breaks: a preview that never becomes a real tab, or a single click that keeps it. A bug.
#[gpui_kit::test]
fn a_double_click_keeps_a_preview_tab_and_a_single_click_only_activates(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, EDITOR_TERMINAL_TREE, Some(&folder));
    app.open_keep("/proj/a.rs", cx);
    app.open_file("/proj/p.rs", Opening::Preview, cx);
    app.select_tab("a.rs", cx);
    app.select_tab("p.rs", cx);
    assert_eq!(app.active_tab(cx).as_deref(), Some("p.rs"));
    assert_eq!(app.previews(cx), ["p.rs"], "a single click leaves the preview a preview");
    app.double_click(app.numbered("tab", "p.rs", cx), cx);
    assert!(app.previews(cx).is_empty(), "a double click keeps it");
    app.open_file("/proj/q.rs", Opening::Preview, cx);
    assert_eq!(app.panel_with("a.rs", cx).tabs, ["q.rs", "p.rs", "a.rs"], "the next preview is a new tab");
}

// Breaks: a "New Editor" button for an absent file kind (there is nothing to create), a wrong last line, a
// tree-off line used with a tree, no count for a hidden kind. A bug.
#[gpui_kit::test]
fn the_empty_state_of_a_file_kind_has_no_button_and_a_hidden_one_shows_its_count(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, EDITOR_TREE, Some(&folder));
    assert!(app.shows_empty_state(cx));
    assert_eq!(
        app.empty_lines(cx),
        ["Nothing is open.", "Open a file from the tree, or use the icons in the strip below."]
    );
    assert!(!app.shows("new-editor-empty", cx) && !app.shows("show-editor-empty", cx), "no button");
    let (_other, two) = dir();
    let no_tree = open_list(cx, EDITOR_ONLY, Some(&two));
    assert_eq!(no_tree.empty_lines(cx), ["Nothing is open.", "Or use the icons in the strip below."], "tree off: the shorter line");
    for name in ["a.rs", "b.rs", "c.rs"] {
        app.open_keep(&format!("/proj/{name}"), cx);
    }
    app.click("kind-editor", cx);
    app.frame(cx);
    assert!(app.shows_empty_state(cx));
    assert_eq!(app.empty_lines(cx), ["All panels are hidden.", "Show Editor", "3 open", "Or use the icons in the strip below."]);
    assert!(app.shows("show-editor-empty", cx));
}

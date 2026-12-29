//! The frame places the tabs of a file kind through `Placement`. The file
//! kind is the test one of `test_kind` ("Editor", home Above); no test names a real Editor.

use contract::{Opening, Routed};

use super::test_kind::*;
use super::*;

/// GPUI snaps read-back rects to device pixels (0.5 logical px at scale 2); layout::geometry pins the exact values.
const EPS: f32 = 0.5;

pub(crate) fn near(got: panels::Rect, want: panels::Rect) -> bool {
    [got.0 - want.0, got.1 - want.1, got.2 - want.2, got.3 - want.3].iter().all(|d| d.abs() <= EPS)
}

impl Fixture {
    /// The panel that holds the tab `name`.
    pub(crate) fn panel_with(&self, name: &str, cx: &mut TestAppContext) -> PanelSummary {
        self.panels(cx).into_iter().find(|p| p.tabs.iter().any(|t| t == name)).unwrap_or_else(|| panic!("no panel has a tab {name:?}"))
    }

    pub(crate) fn open_keep(&self, path: &str, cx: &mut TestAppContext) {
        assert_eq!(self.open_file(path, Opening::Keep, cx), Routed::Editor);
    }

    pub(crate) fn open_preview(&self, path: &str, cx: &mut TestAppContext) {
        assert_eq!(self.open_file(path, Opening::Preview, cx), Routed::Editor);
    }

    /// The rectangles of the two panels: the one with the tab `upper` and the Terminal's.
    pub(crate) fn two_rects(&self, upper: &str, cx: &mut TestAppContext) -> (panels::Rect, panels::Rect) {
        let (editor, terminal) = (self.panel_with(upper, cx).id, self.panel_with("sh 1", cx).id);
        (self.panel_rect(editor, cx), self.panel_rect(terminal, cx))
    }
}

// Breaks: the new panel at Terminal's `Below` home (the file panel under the Terminal), or a rounded third
// (490 / 245). A bug (the heights are 2/3 and 1/3 of 736 less the divider).
#[gpui_kit::test]
fn the_first_file_opens_a_panel_above_the_terminal_at_two_thirds(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, EDITOR_TERMINAL_TREE, Some(&folder));
    assert!(near(app.panel_rect(app.panel_with("sh 1", cx).id, cx), (280., 30., 996., 736.)), "precondition: the Terminal fills the field");
    app.open_keep("/proj/a.rs", cx);
    assert_eq!(app.panels(cx).len(), 2);
    let (editor, terminal) = app.two_rects("a.rs", cx);
    assert!(near(editor, (280., 30., 996., 490.)), "Editor panel: {editor:?}");
    assert!(near(terminal, (280., 521., 996., 245.)), "Terminal panel: {terminal:?}");
}

#[gpui_kit::test]
fn the_work_area_and_sidebar_share_rounded_edges_with_a_gap(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, EDITOR_TERMINAL_TREE, Some(&folder));
    app.open_keep("/proj/a.rs", cx);
    app.frame(cx);
    let editor = app.bounds_of(("panel", app.panel_with("a.rs", cx).id), cx);
    let header = app.bounds_of("header-name", cx);
    let radius = px(10.);
    let terminal = app.bounds_of(("panel", app.panel_with("sh 1", cx).id), cx);
    let masks = app.paths(gpui_kit::rgb(theme::BG_WINDOW_BAR), cx);
    let has_rounded_bottom = |bounds: gpui_kit::Bounds<gpui_kit::Pixels>, masks: &[_]| {
        [bounds.left(), bounds.right() - radius].map(|left| {
            let corner = gpui_kit::Bounds::new(point(left, bounds.bottom() - radius), size(radius, radius));
            masks.contains(&corner)
        })
    };
    assert_eq!(has_rounded_bottom(editor, &masks), [true; 2], "the editor ends above a divider");
    assert_eq!(has_rounded_bottom(terminal, &masks), [false; 2], "the terminal meets the bottom strip");
    cx.update_window(app.window.into(), |_, window, _| {
        let scale = window.scale_factor();
        assert_eq!(window.viewport_size().width - editor.right(), px(4.));
        let editor = editor.scale(scale);
        let header = header.scale(scale);
        let quads = window.painted_quads();
        // GPUI paints the interior of a rounded surface as a separate rectangular quad.
        let chrome = |quad: &&gpui_kit::Quad| {
            quad.background == gpui_kit::rgb(theme::BG_CHROME).into()
                && quad.corner_radii.top_left > gpui_kit::px(0.).scale(scale)
        };
        let sidebar = quads.iter().filter(chrome).find(|quad| quad.bounds.contains(&header.center())).unwrap();
        let tabs = quads.iter().filter(chrome).find(|quad| quad.bounds.origin == editor.origin).unwrap();
        assert_eq!(tabs.bounds.top(), sidebar.bounds.top());
        assert_eq!(tabs.bounds.left() - sidebar.bounds.right(), gpui_kit::px(5.).scale(scale));
        assert_eq!(tabs.corner_radii.top_left, sidebar.corner_radii.top_right);
        assert_eq!(tabs.corner_radii.top_left, gpui_kit::px(10.).scale(scale));
        let strip = quads.iter().find(|quad| {
            quad.background == gpui_kit::rgb(theme::BG_CHROME).into()
                && quad.bounds.left() == editor.left()
                && quad.bounds.top() > tabs.bounds.bottom()
                && quad.corner_radii.bottom_left > gpui_kit::px(0.).scale(scale)
        }).expect("the rounded bottom strip");
        assert_eq!(strip.bounds.bottom(), sidebar.bounds.bottom());
        assert_eq!(strip.corner_radii.bottom_left, sidebar.corner_radii.bottom_right);
        assert_eq!(strip.corner_radii.bottom_right, strip.corner_radii.bottom_left);
    }).unwrap();
    cx.update(|cx| {
        let theme = gpui_kit::component::Theme::global(cx);
        assert_eq!(theme.title_bar_border, theme.title_bar);
    });
    app.select_tab("sh 1", cx);
    app.click("kind-terminal", cx);
    assert_eq!(app.shown_panels(cx).len(), 1);
    let editor = app.bounds_of(("panel", app.panel_with("a.rs", cx).id), cx);
    let masks = app.paths(gpui_kit::rgb(theme::BG_WINDOW_BAR), cx);
    assert_eq!(has_rounded_bottom(editor, &masks), [false; 2], "the editor now meets the bottom strip");
}

// Breaks: a new panel per file, or the tab appended at the end. A bug (a tab right of the active tab of
// the active Editor panel).
#[gpui_kit::test]
fn a_file_goes_into_the_active_editor_panel_right_of_the_active_tab(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, EDITOR_TERMINAL_TREE, Some(&folder));
    app.open_keep("/proj/a.rs", cx);
    app.open_keep("/proj/b.rs", cx);
    app.select_tab("a.rs", cx);
    app.open_keep("/proj/c.rs", cx);
    assert_eq!(app.panels(cx).len(), 2, "one Editor panel and the Terminal's");
    assert_eq!(app.panel_with("a.rs", cx).tabs, ["a.rs", "c.rs", "b.rs"]);
}

// Breaks: the target taken from the focused panel whatever its kind (the file lands among the shells), or a
// second Editor panel made while the first one is only unfocused. A bug (else the Editor panel active last).
#[gpui_kit::test]
fn with_the_terminal_focused_a_file_goes_to_the_editor_panel_active_last(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, EDITOR_TERMINAL_TREE, Some(&folder));
    app.open_keep("/proj/a.rs", cx);
    app.select_tab("sh 1", cx);
    assert_eq!(app.focused_panel(cx), Some(app.panel_with("sh 1", cx).id), "precondition: the Terminal has the focus");
    app.open_keep("/proj/b.rs", cx);
    assert_eq!(app.panels(cx).len(), 2);
    assert_eq!(app.panel_with("b.rs", cx).tabs, ["a.rs", "b.rs"]);
    assert_eq!(app.panel_with("sh 1", cx).tabs, ["sh 1"], "no file among the shells");
}

// Breaks: a hidden Editor panel left hidden with its file in a new panel, or shown elsewhere. A bug
// (a hidden one is shown where it was).
#[gpui_kit::test]
fn a_hidden_editor_panel_is_shown_where_it_was_by_the_next_file(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, EDITOR_TERMINAL_TREE, Some(&folder));
    app.open_keep("/proj/a.rs", cx);
    let id = app.panel_with("a.rs", cx).id;
    app.click("kind-editor", cx); // focused: hides
    app.frame(cx);
    assert!(!app.panel_with("a.rs", cx).shown, "precondition: the panel is hidden");
    app.open_keep("/proj/b.rs", cx);
    let panel = app.panel_with("b.rs", cx);
    assert_eq!((panel.id, panel.shown, panel.tabs.clone()), (id, true, vec!["a.rs".to_string(), "b.rs".to_string()]));
    assert_eq!(app.panels(cx).len(), 2);
    let (editor, terminal) = app.two_rects("a.rs", cx);
    assert!(near(editor, (280., 30., 996., 490.)) && near(terminal, (280., 521., 996., 245.)), "{editor:?} {terminal:?}");
}

// Breaks: the Editor's home taken as `Below`, or the field left split with nothing to split. A bug (with
// no Terminal shown the new panel is alone in the field).
#[gpui_kit::test]
fn with_no_terminal_the_first_file_panel_fills_the_field(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, EDITOR_TERMINAL_TREE, Some(&folder));
    app.close_tab("sh 1", cx);
    app.wait_until("the terminal to close", cx, |this, cx| this.panels(cx).is_empty());
    app.open_keep("/proj/a.rs", cx);
    assert_eq!(app.panels(cx).len(), 1);
    let rect = app.panel_rect(app.panel_with("a.rs", cx).id, cx);
    assert!(near(rect, (280., 30., 996., 736.)), "{rect:?}");
}

// Breaks: a second preview tab in a panel; the replaced item not closed (a leaked watcher); a preview index
// that goes stale after `keep` or `close`. A bug (at most one preview tab, closed once).
#[gpui_kit::test]
fn a_new_preview_replaces_the_old_one_in_place_and_keep_and_close_clear_it(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, EDITOR_TERMINAL_TREE, Some(&folder));
    app.open_keep("/proj/a.rs", cx);
    app.open_preview("/proj/p1.rs", cx);
    app.open_preview("/proj/p2.rs", cx);
    assert_eq!(app.panel_with("a.rs", cx).tabs, ["p2.rs", "a.rs"], "p2 took p1's place");
    assert_eq!(cx.update(|cx| app.app.read(cx).preview_tabs(cx)), ["p2.rs"]);
    let items = opened_items();
    assert_eq!((items[1].closes.get(), items[2].closes.get()), (1, 0), "the replaced item closed once, the new one not");
    // `keep` makes it ordinary: the next preview is a new tab and p2 stays open.
    cx.update(|cx| placement().keep(key(2), cx));
    app.frame(cx);
    assert!(cx.update(|cx| app.app.read(cx).preview_tabs(cx)).is_empty());
    app.open_preview("/proj/p3.rs", cx);
    assert_eq!(app.panel_with("a.rs", cx).tabs, ["p3.rs", "p2.rs", "a.rs"]);
    assert_eq!(opened_items()[2].closes.get(), 0);
    // Closing the preview clears the mark: the next preview is again a new tab.
    cx.update(|cx| placement().close(key(3), cx));
    app.frame(cx);
    assert!(cx.update(|cx| app.app.read(cx).preview_tabs(cx)).is_empty());
    app.open_preview("/proj/p4.rs", cx);
    assert_eq!(app.panel_with("a.rs", cx).tabs, ["p4.rs", "p2.rs", "a.rs"]);
    assert_eq!(opened_items()[3].closes.get(), 1, "closed once by the placement's close");
    assert_eq!(opened_items()[2].closes.get(), 0, "p2 was kept and never closed");
}

// Breaks (data loss): a preview whose item has unsaved text, and which nothing asked to keep, goes with the next one.
#[gpui_kit::test]
fn a_preview_with_unsaved_text_is_not_replaced(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, EDITOR_TERMINAL_TREE, Some(&folder));
    app.open_preview("/proj/p1.rs", cx);
    let unsaved = contract::Unsaved { name: "p1.rs".into(), path: "/proj/p1.rs".into(), deleted: false, can_save: true };
    opened_items().last().unwrap().unsaved.replace(Some(unsaved));
    app.open_preview("/proj/p2.rs", cx);
    assert_eq!(app.panel_with("p1.rs", cx).tabs, ["p2.rs", "p1.rs"]);
    assert_eq!(cx.update(|cx| app.app.read(cx).preview_tabs(cx)), ["p2.rs"]);
}

// Breaks: a preview that steals the focus from the tree, or `focus: true` that leaves the focus where
// it was. A bug.
#[gpui_kit::test]
fn focus_false_leaves_the_focus_on_the_tree_and_focus_true_moves_it_to_the_item(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, EDITOR_TERMINAL_TREE, Some(&folder));
    let tree = side_view_focus().first().cloned().expect("the side view was made");
    cx.update_window(app.window.into(), |_, window, cx| window.focus(&tree, cx)).unwrap();
    app.frame(cx);
    set_focus_on_add(false);
    app.open_preview("/proj/p.rs", cx);
    let on_tree = cx.update_window(app.window.into(), |_, window, _| tree.is_focused(window)).unwrap();
    assert!(on_tree, "the preview opened with focus: false leaves the focus on the tree");
    assert_eq!(app.panel_with("p.rs", cx).tabs, ["p.rs"], "precondition: the file is open");
    set_focus_on_add(true);
    app.open_keep("/proj/q.rs", cx);
    let item = opened_items().last().cloned().unwrap();
    let on_item = cx.update_window(app.window.into(), |_, window, _| item.focus.is_focused(window)).unwrap();
    assert!(on_item, "focus: true puts the focus on the new item's handle after the next frame");
}

// Breaks: a panel squeezed under the minimum; an item added that the caller was told failed. A bug.
#[gpui_kit::test]
fn with_no_room_add_answers_no_room_and_the_layout_is_as_it_was(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, EDITOR_TERMINAL_TREE, Some(&folder));
    app.resize(640., 400., cx);
    let upper = app.panel_with("sh 1", cx).id;
    let lower = app.split_down(upper, cx);
    app.frame(cx);
    let before = (app.panels(cx), app.panel_rect(upper, cx), app.panel_rect(lower, cx));
    assert_eq!(before.0.len(), 2, "precondition: two stacked Terminal panels, no room for a third");
    assert_eq!(app.open_file("/proj/a.rs", Opening::Keep, cx), Routed::Editor, "the opener ran");
    assert_eq!(added(), [Err(contract::NoRoom)]);
    assert_eq!((app.panels(cx), app.panel_rect(upper, cx), app.panel_rect(lower, cx)), before, "nothing changed");
    assert!(app.panels(cx).iter().all(|p| !p.tabs.iter().any(|t| t == "a.rs")), "no tab for the file");
    // Room again: a Terminal panel closes and the next file is placed.
    app.close_tab("sh 2", cx);
    app.wait_until("the second terminal to close", cx, |this, cx| this.panels(cx).len() == 1);
    app.open_keep("/proj/b.rs", cx);
    assert!(added()[1].is_ok(), "{:?}", added());
    assert_eq!(app.panel_with("b.rs", cx).tabs, ["b.rs"]);
}

// Breaks: either panel under 220 x 140 at 640 x 400, or the panel's action slot pushed out of the strip.
// A bug.
#[gpui_kit::test]
fn at_640_by_400_the_stacked_panels_keep_their_least_size_and_the_action_slot(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, EDITOR_TERMINAL_TREE, Some(&folder));
    app.resize(640., 400., cx);
    app.open_keep("/proj/a.rs", cx);
    assert_eq!(app.panels(cx).len(), 2);
    let (editor, terminal) = app.two_rects("a.rs", cx);
    for (name, rect) in [("Editor", editor), ("Terminal", terminal)] {
        assert!(rect.2 >= 220. - EPS && rect.3 >= 140. - EPS, "{name} panel {rect:?} is under 220 x 140");
    }
    assert!(app.shows("act-editor", cx), "the Editor panel's action slot is visible");
}

// Breaks: a key that outlives its tab (`exists` true after the x), `show` on a closed key doing something or
// panicking, `close` running the item twice. A bug.
#[gpui_kit::test]
fn a_key_dies_with_its_tab_and_show_on_it_does_nothing(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, EDITOR_TERMINAL_TREE, Some(&folder));
    app.open_keep("/proj/a.rs", cx);
    app.open_keep("/proj/b.rs", cx);
    let (a, b) = (key(0), key(1));
    assert!(cx.update(|cx| placement().exists(a, cx) && placement().exists(b, cx)));
    app.close_tab("a.rs", cx);
    app.frame(cx);
    assert!(cx.update(|cx| !placement().exists(a, cx)), "closed by the user's x");
    assert!(cx.update(|cx| placement().exists(b, cx)));
    let before = (app.panels(cx), app.active_tab(cx));
    cx.update(|cx| {
        placement().show(a, true, cx);
        placement().keep(a, cx);
        placement().close(a, cx);
    });
    app.frame(cx);
    assert_eq!((app.panels(cx), app.active_tab(cx)), before, "a stale key changes nothing");
    assert_eq!(opened_items()[0].closes.get(), 1, "the item closed once");
    // `show` on a live key activates its tab.
    cx.update(|cx| placement().show(b, true, cx));
    app.frame(cx);
    assert_eq!(app.active_tab(cx).as_deref(), Some("b.rs"));
}

// Breaks: the Editor branch shadowing the tree's reveal when the Editor is off; the opener given a
// Placement of the wrong kind (its item among the shells). A bug.
#[gpui_kit::test]
fn the_router_answers_editor_with_an_opener_and_the_tables_answers_without(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, EDITOR_TERMINAL_TREE, Some(&folder));
    assert_eq!(app.open_file("/proj/a.rs", Opening::Keep, cx), Routed::Editor);
    assert_eq!(opened_items().len(), 1, "the opener ran once");
    assert_eq!(app.panel_with("a.rs", cx).tabs, ["a.rs"]);
    assert_eq!(app.panel_with("sh 1", cx).tabs, ["sh 1"], "a Placement of the opener's own kind");
    let (_other, other) = dir();
    let off = open_list(cx, TERMINAL_TREE, Some(&other));
    let inside = other.join("x.rs");
    assert_eq!(off.open_file(inside.to_str().unwrap(), Opening::Keep, cx), Routed::Tree, "Editor off: the tree reveals");
    assert_eq!(off.open_file("/elsewhere/y.rs", Opening::Keep, cx), Routed::Nowhere);
}

// Breaks: Terminal's panel placement changing (the Terminal opening above or beside a shown Editor). A bug
// (the Terminal's home stays `Below`).
#[gpui_kit::test]
fn a_terminal_still_opens_below_a_shown_editor(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, EDITOR_TERMINAL_TREE, Some(&folder));
    app.close_tab("sh 1", cx);
    app.wait_until("the terminal to close", cx, |this, cx| this.panels(cx).is_empty());
    app.open_keep("/proj/a.rs", cx);
    app.click("kind-terminal", cx);
    app.frame(cx);
    let (editor, terminal) = app.two_rects("a.rs", cx);
    assert!((terminal.0 - editor.0).abs() < EPS && (terminal.2 - editor.2).abs() < EPS, "same column: {editor:?} {terminal:?}");
    assert!(terminal.1 >= editor.1 + editor.3, "the Terminal is under the Editor: {editor:?} {terminal:?}");
}

// Breaks: a preview opened into a NEW panel not marked as the preview (the `mark_preview` call in
// place.rs dropped): the first file clicked in the tree becomes an ordinary tab and the next preview is added beside
// it instead of replacing it. A bug (at most one preview tab).
#[gpui_kit::test]
fn a_preview_opened_into_a_new_panel_is_replaced_by_the_next_preview(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, EDITOR_TERMINAL_TREE, Some(&folder));
    assert_eq!(app.panels(cx).len(), 1, "precondition: no Editor panel yet");
    app.open_preview("/proj/p1.rs", cx);
    assert_eq!(cx.update(|cx| app.app.read(cx).preview_tabs(cx)), ["p1.rs"], "the first tab is a preview");
    app.open_preview("/proj/p2.rs", cx);
    assert_eq!(app.panels(cx).len(), 2, "the Terminal's panel and one file panel");
    assert_eq!(app.panel_with("p2.rs", cx).tabs, ["p2.rs"]);
    assert_eq!(cx.update(|cx| app.app.read(cx).preview_tabs(cx)), ["p2.rs"]);
}

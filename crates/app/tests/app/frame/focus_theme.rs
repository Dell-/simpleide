//! The outline of the focus, and the kit's colours.

use super::*;
use gpui_kit::Bounds;
use terminal_component::test_support::{CursorLook, cursor_look};
use terminal::CursorShape;

impl Fixture {
    pub(crate) fn open_folder_button_has_focus(&self, cx: &mut TestAppContext) -> bool {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).open_folder_button_has_focus(window))
            .unwrap()
    }
}

#[test]
fn a_block_cursor_without_the_focus_is_a_one_pixel_outline_and_with_it_a_filled_block() {
    let cell = Bounds::new(point(px(16.), px(34.)), size(px(8.), px(17.)));
    assert_eq!(cursor_look(CursorShape::Block, true, cell), CursorLook::Filled(cell));
    assert_eq!(cursor_look(CursorShape::Block, false, cell), CursorLook::Outline(cell));
}

#[test]
fn a_beam_or_an_underline_stays_a_filled_bar_without_the_focus() {
    let cell = Bounds::new(point(px(16.), px(34.)), size(px(8.), px(17.)));
    for shape in [CursorShape::Beam, CursorShape::Underline] {
        for focused in [true, false] {
            assert!(matches!(cursor_look(shape, focused, cell), CursorLook::Filled(bar) if bar != cell));
        }
    }
}

#[gpui_kit::test]
fn a_focused_tree_with_no_rows_outlines_its_area_and_with_rows_the_row_does(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.wait_for_files("empty text", cx, |a, cx| a.tree(cx, TreeView::empty_lines).len() == 2);
    assert!(!app.shows("focus-tree", cx), "the terminal has the focus");
    app.tab_to(cx, |a, cx| a.tree_has_focus(cx));
    assert!(app.shows("focus-tree", cx), "an empty folder still shows where the focus is");
    app.blur(cx);
    assert!(!app.shows("focus-tree", cx), "no focus, no outline");
    std::fs::write(folder.join("a.txt"), "").unwrap();
    app.wait_for_files("a.txt", cx, |a, cx| a.tree_names(cx) == ["a.txt"]);
    app.tab_to(cx, |a, cx| a.tree_has_focus(cx));
    assert!(app.shows(("focus-row", 0usize), cx));
    assert!(!app.shows("focus-tree", cx), "with rows the first row carries it");
}

#[gpui_kit::test]
fn the_empty_states_button_shows_our_outline_whenever_it_has_the_focus(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    app.click("kind-terminal", cx);
    app.frame(cx);
    assert!(app.empty_button_has_focus(cx), "hiding the panel puts the focus on the button");
    assert!(app.shows("focus-empty-button", cx), "the focus is always visible, also after a click");
    app.tab_to(cx, |a, cx| a.empty_button_has_focus(cx));
    assert!(app.shows("focus-empty-button", cx));
}

#[gpui_kit::test]
fn the_headers_open_folder_button_shows_our_outline_after_tab(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.tab_to(cx, |a, cx| a.open_folder_button_has_focus(cx));
    assert!(app.shows("focus-open-project", cx));
}

#[gpui_kit::test]
fn the_primary_buttons_outline_lies_outside_the_accent_button(cx: &mut TestAppContext) {
    let app = open(cx, None);
    app.tab_to(cx, |a, cx| a.open_folder_button_has_focus(cx));
    let button = app.bounds_of("open-folder-primary", cx);
    let ring = app.bounds_of("focus-open-folder-primary", cx);
    assert!(ring.left() < button.left() - px(1.) && ring.top() < button.top() - px(1.), "{ring:?} {button:?}");
    assert!(ring.right() > button.right() + px(1.) && ring.bottom() > button.bottom() + px(1.), "{ring:?} {button:?}");
}

#[gpui_kit::test]
fn moving_the_pointer_keeps_the_focus_outline_and_a_press_hides_it(cx: &mut TestAppContext) {
    let app = open(cx, None);
    app.tab_to(cx, |a, cx| a.open_folder_button_has_focus(cx));
    assert!(app.shows("focus-open-folder-primary", cx));
    cx.update_window(app.window.into(), |_, window, cx| window.simulate_mouse_move(point(px(900.), px(500.)), cx))
        .unwrap();
    app.frame(cx);
    assert!(app.shows("focus-open-folder-primary", cx), "only a press hides the outline");
    app.click("open-folder-primary", cx);
    app.frame(cx);
    assert!(!app.shows("focus-open-folder-primary", cx), "focus by a press shows no outline");
}

#[gpui_kit::test]
fn a_toast_has_the_error_icon_and_a_28_px_close_target(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder.join("projcet")));
    app.frame(cx);
    assert!(app.shows(("toast-icon", 0usize), cx), "the error icon before the title");
    let close = app.bounds_of(("toast-close", 0usize), cx);
    assert!(close.size.width >= px(28.) && close.size.height >= px(28.), "{close:?}");
}

#[gpui_kit::test]
fn a_toasts_close_button_is_not_a_tab_stop_and_has_no_focus_ring(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder.join("projcet")));
    app.frame(cx);
    assert!(app.open_folder_button_has_focus(cx));
    app.keys("tab", cx);
    app.frame(cx);
    assert!(app.shows("focus-settings-gear", cx), "the toast close is never focused");
    app.keys("tab", cx);
    app.frame(cx);
    assert!(app.open_folder_button_has_focus(cx), "and the two buttons are the only stops");
}

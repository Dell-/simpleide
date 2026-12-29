//! Ctrl+F and a selection, where a new query starts, the keys and the focus of the bar, and the view.

use gpui_kit::{SharedString, px};

use super::*;

/// 6,100 lines with `needle` in lines 100, 200, ... 6,000: 60 matches.
fn numbered_needles() -> String {
    let line = |n| if n % 100 == 0 && n <= 6000 { format!("needle {n}\n") } else { format!("line {n}\n") };
    (1..=6100).map(line).collect()
}

impl Fixture {
    /// Scrolls so that `line`, 1-based, is at the top, without moving the cursor.
    fn scroll_to_line(&self, line: usize, cx: &mut TestAppContext) {
        let editor = self.text_view(cx, |view, _| view.editor_state()).flatten().expect("a text");
        let offset = -((line - 1) as f64 * f64::from(theme::EDITOR_LINE_HEIGHT));
        cx.update(|cx| editor.update(cx, |state, cx| state.set_scroll_y_f64(offset, cx)));
        self.frame(cx);
    }
}

// Breaks (bug): a selection read as an expression; a text of two lines, or of more than 4 KiB, put into a field of one
// line; a field whose text is not selected, so that typing adds to the old query.
#[gpui_kit::test]
fn ctrl_f_takes_a_short_selection_of_one_line_into_the_field(cx: &mut TestAppContext) {
    let long = "l".repeat(4097);
    let (_guard, _, app) = active_text(&format!("x a.b aXb\nsecond\n{long}\n"), cx);
    app.type_key("ctrl-f", None, cx);
    app.click("find-expression", cx);
    app.type_key("escape", None, cx);
    app.type_key("ctrl-home", None, cx);
    app.type_key("right", None, cx);
    app.type_key("right", None, cx);
    for _ in 0..3 {
        app.type_key("shift-right", None, cx);
    }
    assert_eq!(app.selection_string(cx), "a.b", "precondition");
    app.type_key("ctrl-f", None, cx);
    assert_eq!(app.field(cx), r"a\.b");
    assert_eq!(app.find_marks(cx), (vec![2..5], vec![]), "it finds itself and not `aXb`");

    app.type_key("escape", None, cx);
    app.type_key("ctrl-home", None, cx);
    app.type_key("shift-down", None, cx);
    app.type_key("shift-end", None, cx);
    assert!(app.selection_string(cx).contains('\n'), "precondition: two lines");
    app.type_key("ctrl-f", None, cx);
    assert_eq!(app.field(cx), r"a\.b", "two lines leave the field");

    app.type_key("escape", None, cx);
    app.type_key("ctrl-home", None, cx);
    app.type_key("down", None, cx);
    app.type_key("down", None, cx);
    app.type_key("shift-end", None, cx);
    assert_eq!(app.selection_string(cx).len(), 4097, "precondition: one line over 4 KiB");
    app.type_key("ctrl-f", None, cx);
    assert_eq!(app.field(cx), r"a\.b", "a long line leaves the field");

    app.type_key("escape", None, cx);
    app.type_key("ctrl-home", None, cx);
    app.type_key("ctrl-f", None, cx);
    app.type_key("z", Some("z"), cx);
    assert_eq!(app.field(cx), "z", "the field's text was selected");
}

// Breaks (bug): a search that starts at the cursor, so that the view jumps back to the top of the file.
#[gpui_kit::test]
fn a_new_query_starts_at_the_top_of_the_view_and_not_at_the_cursor(cx: &mut TestAppContext) {
    let text = numbered_needles();
    let (_guard, _, app) = active_text(&text, cx);
    let line_of = |range: &Range<usize>| text[..range.start].matches('\n').count() + 1;
    app.scroll_to_line(4950, cx);
    assert_eq!(app.cursor_at(cx), Some((0, 0)), "precondition: the cursor stays in line 1");
    app.type_key("ctrl-f", None, cx);
    app.paste("needle", cx);
    app.frame(cx);
    assert_eq!(app.status(cx), "50/60");
    assert_eq!(app.find_marks(cx).0.iter().map(line_of).collect::<Vec<_>>(), [5000]);
    assert_eq!((app.selection_string(cx).as_str(), app.cursor_at(cx).map(|at| at.0)), ("needle", Some(4999)));
    assert!(
        app.scrolled(cx) < -4900. * f64::from(theme::EDITOR_LINE_HEIGHT),
        "the view has not gone back: {}",
        app.scrolled(cx)
    );

    app.scroll_to_line(4950, cx);
    app.click("find-case", cx);
    app.run_and_draw(cx);
    assert_eq!(app.status(cx), "50/60", "the same after a toggle");

    app.scroll_to_line(6050, cx);
    app.click("find-case", cx);
    app.run_and_draw(cx);
    assert_eq!(app.status(cx), "60/60", "none at or after the top: the last one");
}

// Breaks (bug): a key meant for the bar typed into the text, or the focus left in a closed bar.
#[gpui_kit::test]
fn the_keys_of_the_bar_move_between_its_fields_and_close_it(cx: &mut TestAppContext) {
    let (_guard, _, app) = active_text("needle\n", cx);
    app.type_key("ctrl-h", None, cx);
    app.paste("needle", cx);
    app.type_key("tab", None, cx);
    app.type_key("q", Some("q"), cx);
    assert_eq!(app.field(cx), "q", "Tab goes to the replacement");
    app.type_key("shift-tab", None, cx);
    assert_eq!(app.field(cx), "needle", "and Shift+Tab back");

    app.type_key("ctrl-h", None, cx);
    assert_eq!((app.find_bar(cx), app.shows("find-replace-one", cx)), ((true, false), false));
    app.type_key("ctrl-h", None, cx);
    assert_eq!((app.find_bar(cx), app.shows("find-replace-one", cx)), ((true, true), true));
    app.type_key("tab", None, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("needle\n"), "no Tab in the text");

    app.type_key("escape", None, cx);
    assert!(!app.find_bar(cx).0);
    assert!(!app.shows("find-bar", cx));
    app.type_key("x", Some("x"), cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("x\n"), "the next letter goes into the text, over the match");
}

// Breaks (bug): Ctrl+Home in a field of the bar, which goes to the field's start, takes the match out of view.
#[gpui_kit::test]
fn ctrl_home_in_a_field_leaves_the_text_where_it_is(cx: &mut TestAppContext) {
    let (_guard, _, app) = active_text(&numbered_needles(), cx);
    app.scroll_to_line(4950, cx);
    app.type_key("ctrl-h", None, cx);
    app.paste("needle", cx);
    app.frame(cx);
    let scrolled = app.scrolled(cx);
    assert!(scrolled < -4900. * f64::from(theme::EDITOR_LINE_HEIGHT), "precondition: far down, {scrolled}");
    for field in ["needle", "thread"] {
        if field == "thread" {
            app.type_key("tab", None, cx);
            app.paste(field, cx);
        }
        app.type_key("ctrl-home", None, cx);
        app.frame(cx);
        assert_eq!(app.scrolled(cx), scrolled, "in the field with {field:?}");
        app.type_key("x", Some("x"), cx);
        assert_eq!(app.field(cx), format!("x{field}"), "the key goes to the field's start");
        app.type_key("backspace", None, cx);
    }
}

// Breaks (bug): the bar left over a view that has taken the text's place, where its Replace writes into a hidden text.
#[gpui_kit::test]
fn the_bar_closes_when_compare_or_the_preview_takes_the_texts_place(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("a.md"), "one\n").unwrap();
    let app = opened(cx, &folder);
    app.open_file(folder.join("a.md").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("one\n", cx);
    app.type_key("ctrl-f", None, cx);
    assert!(app.shows("find-bar", cx), "precondition");
    app.click("markdown-toggle", cx);
    app.run_and_draw(cx);
    assert!(!app.shows("find-bar", cx), "the preview");
    app.type_key("ctrl-f", None, cx);
    assert!(!app.shows("find-bar", cx), "Ctrl+F does nothing there");

    let (_guard, _, app) = conflict(cx);
    app.save_and_wait_for_toast(cx);
    app.type_key("ctrl-f", None, cx);
    assert!(app.shows("find-bar", cx), "precondition");
    let toast = app.shown_notices(cx).remove(0);
    app.click(SharedString::from(format!("toast-action-{}-Compare", toast.id)), cx);
    app.wait_until("Compare in the text's place", cx, |app, cx| !app.shows("find-bar", cx));
    app.type_key("ctrl-f", None, cx);
    assert!(!app.shows("find-bar", cx), "Ctrl+F does nothing there");
}

// Breaks (bug): a match out of view to the side; a step that takes an only match as already shown, so that Escape
// leaves the cursor elsewhere.
#[gpui_kit::test]
fn a_match_far_to_the_right_is_shown_and_enter_on_an_only_match_selects_it(cx: &mut TestAppContext) {
    let (_guard, _, app) = active_text(&format!("top\n{}needle\n", "a".repeat(600)), cx);
    app.type_key("ctrl-f", None, cx);
    app.paste("needle", cx);
    app.frame(cx);
    let at = app.drawn_at(&(604..610), cx);
    let area = app.text_view(cx, |view, cx| view.text_bounds(cx)).flatten().expect("a text");
    assert!(at.left() >= area.left() && at.right() <= area.right(), "{at:?} in {area:?}");

    app.type_key("escape", None, cx);
    app.type_key("ctrl-home", None, cx);
    app.type_key("ctrl-f", None, cx);
    assert_eq!(app.cursor_at(cx), Some((0, 0)), "opening with the query it had selects nothing");
    app.type_key("enter", None, cx);
    app.type_key("escape", None, cx);
    assert_eq!((app.cursor_at(cx).map(|at| at.0), app.selection_string(cx).as_str()), (Some(1), "needle"));
}

// Breaks (bug): the keys lost with the bar's field when Compare takes the text's place, so that "Back to Editing" leaves
// the typing nowhere.
#[gpui_kit::test]
fn compare_takes_the_keys_from_the_bar_and_gives_them_back_to_the_text(cx: &mut TestAppContext) {
    let (_guard, _, app) = conflict(cx);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.save_and_wait_for_toast(cx);
    app.type_key("ctrl-f", None, cx);
    let toast = app.shown_notices(cx).remove(0);
    app.click(SharedString::from(format!("toast-action-{}-Compare", toast.id)), cx);
    app.wait_until("Compare in the text's place", cx, |app, cx| app.shows("compare-back", cx));
    app.frame(cx);
    app.click("compare-back", cx);
    app.run_and_draw(cx);
    let before = app.editor_text(cx).expect("the text");
    app.type_key("z", Some("z"), cx);
    assert_eq!(app.editor_text(cx).map(|text| text.len()), Some(before.len() + 1), "{before:?}");
}

// Breaks (bug): a match wider than the view scrolled to its end, so that its start is past the left edge.
#[gpui_kit::test]
fn a_match_wider_than_the_view_shows_its_start(cx: &mut TestAppContext) {
    let text = format!("top\n{}ERROR{}\n", "a".repeat(300), "b".repeat(300));
    let (_guard, _, app) = active_text(&text, cx);
    let text_left = app.drawn_at(&(0..1), cx).left();
    app.type_key("ctrl-f", None, cx);
    app.click("find-expression", cx);
    app.type_key("ctrl-f", None, cx);
    app.paste("ERROR.*", cx);
    app.frame(cx);
    app.frame(cx);
    let start = app.drawn_at(&(304..309), cx);
    let area = app.text_view(cx, |view, cx| view.text_bounds(cx)).flatten().expect("a text");
    assert!(start.left() >= text_left - px(1.) && start.right() <= area.right(), "{start:?}, text from {text_left:?}");
}

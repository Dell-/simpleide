//! Matches in rows wider than the view.

use super::*;

// Breaks (bug): a mark built for every match of a long row, also far beside the window.
#[gpui_kit::test]
fn only_the_marks_in_the_window_are_painted(cx: &mut TestAppContext) {
    let long = format!("needle{}needle\n", " ".repeat(600));
    let (_guard, app, _) = large_tab(cx, &(long + &ten_byte_lines(10, &[])), BLOCK, None);
    app.open_bar(cx);
    app.paste("needle", cx);
    app.wait_for_current("1/2", 1, cx);
    assert_eq!(app.found_marks(cx), [(1, 0, 6, true)]);
    app.type_key("enter", None, cx);
    app.wait_for_current("2/2", 1, cx);
    assert_eq!(app.found_marks(cx), [(1, 606, 612, true)]);
}

// Breaks (bug): a close that selects half of a match cut over two rows, after the view has left its first row.
#[gpui_kit::test]
fn a_match_cut_over_two_rows_is_selected_whole_with_one_part_on_screen(cx: &mut TestAppContext) {
    let long = "a".repeat(4_091) + "needlefish" + &"a".repeat(20) + "\n";
    let (_guard, app, _) = large_tab(cx, &(long + &ten_byte_lines(100, &[])), BLOCK, None);
    app.open_bar(cx);
    app.paste("needlefish", cx);
    app.wait_for_status("1/1", cx);
    app.wait_within(CAP, "the first part marked", cx, |app, cx| {
        app.large_drawn(cx).rows.first().is_some_and(|row| row.marks.len() == 1)
    });
    let view = app.large(cx).unwrap();
    cx.update(|cx| view.update(cx, |view, cx| view.show_from(4_096, cx)));
    app.wait_within(CAP, "the second part alone", cx, |app, cx| {
        app.large_drawn(cx).rows.first().is_some_and(|row| row.text.starts_with("efish"))
    });
    app.type_key("escape", None, cx);
    app.frame(cx);
    assert_eq!(app.copied_text(cx), "needlefish");
}

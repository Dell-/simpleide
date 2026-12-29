//! Soft wrap is off for an ordinary file and on for a long line in a short one.

use contract::Opening;
use gpui_kit::{ClipboardItem, Modifiers, ScrollDelta, ScrollEvent, TouchPhase, VisualTestContext, point, px};

use super::*;

impl Fixture {
    /// Whether the first of the two lines takes more than one row: the second then starts below the second row.
    fn first_line_wraps(&self, cx: &mut TestAppContext) -> bool {
        self.type_key("ctrl-end", None, cx);
        let (row, area) = self.cursor_and_area(cx).unwrap();
        let from_top = f64::from(f32::from(row.top() - area.top())) - self.scrolled(cx);
        from_top > 1.5 * f64::from(f32::from(row.size.height))
    }
}

fn open_text(cx: &mut TestAppContext, text: &str) -> (tempfile::TempDir, PathBuf, Fixture) {
    let (guard, folder) = dir();
    let path = folder.join("a.txt");
    std::fs::write(&path, text).unwrap();
    let app = opened(cx, &folder);
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text(text, cx);
    (guard, path, app)
}

fn line_of(bytes: usize) -> String {
    "a ".repeat(bytes / 2) + if bytes % 2 == 1 { "a" } else { "" }
}

fn two_lines(first: usize) -> String {
    format!("{}\nshort", line_of(first))
}

// Breaks (bug): every file wraps (the kit's default), so a large file freezes the window, or a line just over 16 KiB
// does not.
#[gpui_kit::test]
fn only_a_line_over_16_kib_is_wrapped(cx: &mut TestAppContext) {
    for (bytes, wraps) in [(800, false), (16 * 1024, false), (16 * 1024 + 1, true)] {
        let (_guard, _, app) = open_text(cx, &two_lines(bytes));
        assert_eq!(app.first_line_wraps(cx), wraps, "{bytes} bytes");
        assert_eq!(app.cursor_at(cx), Some((1, 5)), "Ctrl+End reaches the end");
        if !wraps {
            app.type_key("ctrl-home", None, cx);
            app.type_key("end", None, cx);
            let (end, area) = app.cursor_and_area(cx).unwrap();
            assert_eq!(app.cursor_at(cx), Some((0, bytes as u32)));
            assert!(end.right() <= area.right(), "the end of the line is in view: {end:?} {area:?}");
        }
    }
}

// Breaks (bug): the end of an unwrapped long line cannot be reached with the pointer.
#[gpui_kit::test]
fn the_end_of_an_unwrapped_line_is_reached_with_the_pointer(cx: &mut TestAppContext) {
    let (_guard, _, app) = open_text(cx, &two_lines(2000));
    let (row, area) = app.cursor_and_area(cx).unwrap();
    let mut window = VisualTestContext::from_window(app.window.into(), cx);
    window.simulate_event(ScrollEvent {
        position: point(area.center().x, row.center().y),
        delta: ScrollDelta::Pixels(point(px(-100_000.), px(0.))),
        modifiers: Modifiers::default(),
        touch_phase: TouchPhase::Moved,
        ..Default::default()
    });
    window.run_until_parked();
    app.frame(cx);
    let mut window = VisualTestContext::from_window(app.window.into(), cx);
    window.simulate_click(point(area.right() - px(4.), row.center().y), Modifiers::default());
    window.run_until_parked();
    app.frame(cx);
    assert_eq!(app.cursor_at(cx), Some((0, 2000)));
}

// Breaks (bug): a file rewritten on disk keeps the wrap of the text it replaced.
#[gpui_kit::test]
fn a_reload_decides_the_wrap_anew(cx: &mut TestAppContext) {
    let (short, long) = (two_lines(800), two_lines(20_000));
    let (_guard, path, app) = open_text(cx, &short);
    for (text, wraps) in [(&long, true), (&short, false), (&long, true)] {
        std::fs::write(&path, text).unwrap();
        app.wait_for_editor_text(text, cx);
        app.frame(cx);
        assert_eq!(app.first_line_wraps(cx), wraps, "{} bytes", text.len());
    }
}

// Breaks (bug): a long line pasted into an ordinary file stays unwrapped, so every key on it is slow; or any edit
// turns wrap on.
#[gpui_kit::test]
fn a_long_line_pasted_into_a_file_wraps(cx: &mut TestAppContext) {
    let (_guard, _, app) = open_text(cx, "\nshort");
    cx.write_to_clipboard(ClipboardItem::new_string(line_of(800)));
    app.type_key("ctrl-v", None, cx);
    assert!(!app.first_line_wraps(cx), "an ordinary line");
    cx.write_to_clipboard(ClipboardItem::new_string(line_of(16 * 1024)));
    app.type_key("ctrl-v", None, cx);
    assert!(app.first_line_wraps(cx));
}

// Breaks (bug): a whole line copied with its line ending leaves the cursor on the next line, so wrap stays off.
#[gpui_kit::test]
fn a_long_line_pasted_with_its_line_ending_wraps(cx: &mut TestAppContext) {
    for paste in [line_of(20_000) + "\n", format!("x\n{}\ny", line_of(20_000))] {
        let (_guard, _, app) = open_text(cx, "\nshort");
        cx.write_to_clipboard(ClipboardItem::new_string(paste.clone()));
        app.type_key("ctrl-v", None, cx);
        app.type_key("ctrl-end", None, cx);
        let (row, area) = app.cursor_and_area(cx).unwrap();
        let distance = f64::from(f32::from(row.top() - area.top())) - app.scrolled(cx);
        let row_number = distance / f64::from(f32::from(row.size.height));
        let lines = app.editor_text(cx).unwrap().split('\n').count();
        assert!(row_number > lines as f64, "{lines} lines, the last on row {row_number}");
    }
}

// Breaks (bug): a file of one 5 MB line is shown unwrapped, or its end cannot be typed at.
#[gpui_kit::test]
fn a_5_mib_line_is_wrapped_and_typed_at_its_end(cx: &mut TestAppContext) {
    let (_guard, _, app) = open_text(cx, &line_of(5 * 1024 * 1024));
    app.type_key("ctrl-end", None, cx);
    let (row, area) = app.cursor_and_area(cx).unwrap();
    assert!(app.scrolled(cx) < -10_000. && row.right() <= area.right(), "{row:?} {area:?}");
    app.type_key("z", Some("z"), cx);
    assert!(app.editor_text(cx).unwrap().ends_with("a z"));
}

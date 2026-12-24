//! The keys, the rows and colours, hidden tabs, failed reads and wide rows of the large file view.

use std::collections::HashSet;
use std::sync::atomic::Ordering;

use gpui_kit::{Keystroke, px};

use super::large::{BLOCK, CAP, Release, folder_with, large_setup, numbered_lines, numbers, size_limit};
use super::large_support::{NOTCH_DOWN, SMALL_BLOCK, in_the_middle, right_end};
use super::*;
use crate::frame::app_setup::{init_once, window_only};

const WITH_TERMINAL: &[contract::Component] =
    &[file_tree_component::COMPONENT, editor_component::COMPONENT, terminal_component::COMPONENT];

// Breaks (bug): a place lost for a file that is large by its size, keys that stay where they were after a request
// that takes the focus, also after a tab switch.
#[gpui_kit::test]
fn a_reveal_of_a_new_tab_leaves_the_views_keys_working(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with(&[("big.log", numbered_lines(2_000).as_bytes()), ("a.txt", b"a\n")]);
    let path = folder.join("big.log");
    let app = opened(cx, &folder);
    large_setup(cx, size_limit(100), BLOCK);
    app.reveal(&path, (1_000, 1), Opening::Reveal, cx);
    let drawn = app.wait_for_row("line 1000", cx, |row| row.number == Some(1_000));
    in_the_middle(&drawn, 1_000);
    let first = drawn.rows[0].number.unwrap();
    app.view_key("down", cx);
    app.wait_for_first(first + 1, cx);

    app.open_kept(&folder.join("a.txt"), cx);
    app.wait_for_editor_text("a\n", cx);
    app.reveal(&path, (first as u32 + 1, 1), Opening::Reveal, cx);
    app.view_key("down", cx);
    app.wait_for_first(first + 2, cx);
    app.select_tab("a.txt", cx);
    app.select_tab("big.log", cx);
    app.view_key("up", cx);
    app.wait_for_first(first + 1, cx);
}

// Breaks (bug, MC-24): a key that moves the wrong pane or does nothing.
#[gpui_kit::test]
fn the_navigation_keys_move_the_large_view_and_nothing_else(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with(&[("big.log", numbered_lines(2_000).as_bytes())]);
    std::fs::create_dir(folder.join("sub")).unwrap();
    std::fs::write(folder.join("sub").join("x.txt"), "x\n").unwrap();
    let app = open_list(cx, WITH_TERMINAL, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| !a.tree_names(cx).is_empty());
    large_setup(cx, size_limit(100), BLOCK);
    app.open_kept(&folder.join("big.log"), cx);
    app.wait_for_rows(cx);
    app.wait_for_scan(cx);
    app.frame(cx);
    let full = app.full(cx);
    let end = 2_001 - full + 1;
    for (key, first) in [
        ("down", 2),
        ("down", 3),
        ("up", 2),
        ("pagedown", 2 + full - 1),
        ("pageup", 2),
        ("ctrl-end", end),
        ("down", end),
        ("ctrl-home", 1),
        ("up", 1),
        ("cmd-down", end),
        ("cmd-up", 1),
    ] {
        app.view_key(key, cx);
        app.wait_for_first(first, cx);
    }
    // Keys the view does not have.
    for key in ["left", "right", "home", "end", "ctrl-g"] {
        app.view_key(key, cx);
    }
    app.wait_for_first(1, cx);
    app.view_key("down", cx);
    app.wait_for_first(2, cx);

    let view = app.large(cx).unwrap();
    let row = app.tree_names(cx).iter().position(|name| name == "sub").unwrap();
    app.tree_row(row, cx);
    for key in ["down", "up", "pagedown", "pageup", "ctrl-end", "ctrl-home"] {
        app.view_key(key, cx);
    }
    assert_eq!(cx.update(|cx| view.read(cx).top()), 10, "the tree's keys are the tree's");
    app.select_tab("sh 1", cx);
    for key in ["down", "pagedown", "ctrl-end"] {
        app.view_key(key, cx);
    }
    assert_eq!(cx.update(|cx| view.read(cx).top()), 10, "the terminal's keys are the terminal's");
}

// Breaks (bug, MC-24): a binding at the app's level, per window, or a key more than the view has.
#[gpui_kit::test]
fn the_large_views_keys_are_bound_once_per_process_in_its_own_context(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let _home = init_once(cx, TREE_AND_EDITOR, &Choices::all_on());
    let _first = window_only(cx, Some(&folder));
    let _second = window_only(cx, Some(&folder));
    let mut found: Vec<(Vec<Keystroke>, String, String)> = cx.update(|cx| {
        cx.key_bindings()
            .borrow()
            .bindings()
            .filter(|binding| binding.action().name().starts_with("editor_large::"))
            .map(|binding| {
                let keys = binding.keystrokes().iter().map(|key| key.inner().clone()).collect();
                let context = binding.predicate().map(|predicate| predicate.to_string()).unwrap_or_default();
                (keys, binding.action().name().to_string(), context)
            })
            .collect()
    });
    let mut expected: Vec<(Vec<Keystroke>, String, String)> = [
        ("up", "LineUp"),
        ("down", "LineDown"),
        ("pageup", "PageUp"),
        ("pagedown", "PageDown"),
        ("ctrl-home", "First"),
        ("ctrl-end", "Last"),
        ("cmd-up", "First"),
        ("cmd-down", "Last"),
        ("ctrl-a", "SelectAll"),
        ("cmd-a", "SelectAll"),
        ("ctrl-c", "Copy"),
        ("ctrl-insert", "Copy"),
        ("cmd-c", "Copy"),
        ("shift-up", "SelectUp"),
        ("shift-down", "SelectDown"),
        ("shift-pageup", "SelectPageUp"),
        ("shift-pagedown", "SelectPageDown"),
        ("shift-home", "SelectHome"),
        ("shift-end", "SelectEnd"),
        ("ctrl-shift-home", "SelectFirst"),
        ("ctrl-shift-end", "SelectLast"),
        ("cmd-shift-up", "SelectFirst"),
        ("cmd-shift-down", "SelectLast"),
    ]
    .map(|(keys, action)| {
        let keys = vec![Keystroke::parse(keys).unwrap()];
        (keys, format!("editor_large::{action}"), "LargeText".to_string())
    })
    .into();
    for bindings in [&mut found, &mut expected] {
        bindings.sort_by_key(|(keys, ..)| format!("{keys:?}"));
    }
    assert_eq!(found, expected);
}

// Breaks (bug, AR-24): a row list that grows with the scroll, rows kept after the tab closed.
#[gpui_kit::test]
fn only_one_viewport_of_rows_is_held_and_the_tab_takes_them_with_it(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with(&[("big.log", numbered_lines(5_000).as_bytes())]);
    let app = opened(cx, &folder);
    let probe = large_setup(cx, size_limit(100), SMALL_BLOCK);
    app.open_kept(&folder.join("big.log"), cx);
    app.wait_for_rows(cx);
    app.wait_for_scan(cx);
    app.frame(cx);
    let full = app.full(cx);
    let mut tops = vec![app.large_top(cx)];
    for key in ["pagedown", "pagedown", "ctrl-end", "pageup", "ctrl-home", "pagedown"] {
        let top = app.large_top(cx);
        app.view_key(key, cx);
        app.wait_within(CAP, key, cx, |app, cx| app.large_top(cx) != top);
        app.frame(cx);
        tops.push(app.large_top(cx));
        let rows = app.large_drawn(cx).rows.len() as u64;
        assert!((full..=full + 1).contains(&rows), "{rows} rows of {full}");
    }
    assert!(tops.iter().collect::<HashSet<_>>().len() > 3, "{tops:?}");
    app.close_tab("big.log", cx);
    app.wait_within(CAP, "the thread to end", cx, |_, _| probe.live.load(Ordering::SeqCst) == 0);
}

// Breaks (bug): colours that differ from the text tab's, a continuation row coloured, colours in a file of no language.
#[gpui_kit::test]
fn the_rows_of_a_large_file_are_coloured_as_in_a_text_tab(cx: &mut TestAppContext) {
    let code = "// a comment\nfn main() {\n\tlet x = \"s\"; /* opens\n\tand closes */ return 42;\n}\n";
    let many = code.repeat(100);
    let long = format!("let x = 1; {}\nfn after() {{}}\n", "x".repeat(9_989));
    let (_guard, folder) = folder_with(&[
        ("small.rs", code.as_bytes()),
        ("big.rs", many.as_bytes()),
        ("long.rs", long.as_bytes()),
        ("big.log", many.as_bytes()),
    ]);
    let app = opened(cx, &folder);
    large_setup(cx, size_limit(code.len() as u64 + 1), BLOCK);
    app.open_kept(&folder.join("small.rs"), cx);
    app.wait_for_editor_text(code, cx);
    let text_tab = app.text_view(cx, |view, cx| view.line_colors(5, cx)).unwrap();
    assert!(text_tab.iter().filter(|line| !line.is_empty()).count() >= 4, "{text_tab:?}");

    app.open_kept(&folder.join("big.rs"), cx);
    let rows = app.wait_for_rows(cx);
    let large: Vec<_> = rows[..5].iter().map(|row| row.colors.clone()).collect();
    assert_eq!(large, text_tab);

    app.open_kept(&folder.join("long.rs"), cx);
    // The first rows come without numbers, and again with them once the scan has passed their block.
    app.wait_for_row("the long line", cx, |row| row.text == "fn after() {}" && row.number.is_some());
    let rows = app.large_drawn(cx).rows;
    assert!(!rows[0].colors.is_empty());
    assert_eq!(numbers(&rows[1..4]), [None, None, Some(2)]);
    assert!(rows[1].colors.is_empty() && rows[2].colors.is_empty());
    assert!(!rows[3].colors.is_empty());

    app.open_kept(&folder.join("big.log"), cx);
    app.wait_for_row("the plain file", cx, |row| row.text == "// a comment");
    assert!(app.large_drawn(cx).rows.iter().all(|row| row.colors.is_empty()));
}

// Breaks (bug): a scroll place lost on switching tabs, a scan stopped in a hidden tab or a panel without the focus.
#[gpui_kit::test]
fn a_hidden_large_tab_keeps_its_place_and_goes_on_scanning(cx: &mut TestAppContext) {
    let text = numbered_lines(2_000);
    let (_guard, folder) =
        folder_with(&[("big.log", text.as_bytes()), ("other.log", text.as_bytes()), ("a.txt", b"a\n")]);
    let app = open_list(cx, WITH_TERMINAL, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| !a.tree_names(cx).is_empty());
    let probe = large_setup(cx, size_limit(100), SMALL_BLOCK);
    let _release = Release(probe.clone());
    app.open_kept(&folder.join("a.txt"), cx);
    app.wait_for_editor_text("a\n", cx);
    probe.hold(8_192, 0);
    app.open_kept(&folder.join("big.log"), cx);
    app.wait_for_rows(cx);
    app.wait_within(CAP, "the held scan", cx, |_, _| probe.reads().contains(&8_192));
    app.wheel(NOTCH_DOWN, cx);
    let view = app.large(cx).unwrap();
    app.select_tab("a.txt", cx);
    app.wait_for_editor_text("a\n", cx);
    probe.release_all();
    app.wait_within(CAP, "the scan of the hidden tab", cx, |_, cx| cx.update(|cx| view.read(cx).lines()).is_some());
    app.select_tab("big.log", cx);
    app.wait_for_first(4, cx);
    app.select_tab("a.txt", cx);
    app.select_tab("big.log", cx);
    app.frame(cx);
    assert_eq!(app.large_drawn(cx).rows[0].number, Some(4));

    // A panel without the focus reaches its final state without a click.
    probe.hold(8_192, 0);
    app.open_kept(&folder.join("other.log"), cx);
    app.wait_for_rows(cx);
    let view = app.large(cx).unwrap();
    app.select_tab("sh 1", cx);
    probe.release_all();
    app.wait_within(CAP, "the scan behind", cx, |_, cx| cx.update(|cx| view.read(cx).lines()).is_some());
}

// Breaks (bug): one failed read that ends the view for good, a loading bar left running after it.
#[gpui_kit::test]
fn after_a_failed_read_a_later_jump_works_again(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with(&[("big.log", numbered_lines(2_000).as_bytes())]);
    let app = opened(cx, &folder);
    let probe = large_setup(cx, size_limit(100), SMALL_BLOCK);
    app.open_kept(&folder.join("big.log"), cx);
    app.wait_for_rows(cx);
    app.wait_for_scan(cx);
    *probe.fail_from.lock().unwrap() = Some(10 * 1024);
    app.view_key("ctrl-end", cx);
    app.wait_for_toast(cx);
    app.wait_within(CAP, "the bar to go", cx, |app, cx| !app.shows("large-loading", cx));
    assert_eq!(app.large_drawn(cx).rows[0].number, Some(1), "the rows shown stay");
    // The keys go on from what is shown.
    app.view_key("down", cx);
    app.wait_for_first(2, cx);
    *probe.fail_from.lock().unwrap() = None;
    app.view_key("ctrl-end", cx);
    app.wait_for_row("the end", cx, |row| row.number == Some(2_001));
    assert_eq!(app.notices(cx).len(), 1);
}

// Breaks (bug): a thread that died and a loading bar that runs for good.
#[gpui_kit::test]
fn a_thread_that_dies_ends_the_loading_bar_with_the_toast(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with(&[("big.log", numbered_lines(2_000).as_bytes())]);
    let app = opened(cx, &folder);
    let probe = large_setup(cx, size_limit(100), SMALL_BLOCK);
    probe.broken.store(true, Ordering::SeqCst);
    app.open_kept(&folder.join("big.log"), cx);
    app.wait_for_toast(cx);
    app.wait_within(CAP, "the bar to go", cx, |app, cx| !app.shows("large-loading", cx));
}

// Breaks (bug): the rest of a row wider than the panel cannot be seen; a gutter that leaves with the text; a column
// revealed out of sight.
#[gpui_kit::test]
fn every_part_of_a_wide_row_can_be_reached(cx: &mut TestAppContext) {
    let text = "a".repeat(3_000) + "END\n" + &numbered_lines(200);
    let (_guard, folder) = folder_with(&[("big.log", text.as_bytes())]);
    let path = folder.join("big.log");
    let app = opened(cx, &folder);
    large_setup(cx, size_limit(100), BLOCK);
    app.open_kept(&path, cx);
    app.wait_for_rows(cx);
    app.wait_for_scan(cx);
    app.frame(cx);
    let drawn = app.large_drawn(cx);
    assert_eq!(drawn.scroll_x, px(0.));
    assert!(right_end(&drawn, 0) > drawn.area.right(), "the row is wider than the view");
    let gutter = drawn.gutter_right;

    // Sideways, as a trackpad or Shift and the wheel give it.
    app.wheel((-10_000., 0.), cx);
    let drawn = app.large_drawn(cx);
    assert!(drawn.scroll_x > px(0.));
    let right = right_end(&drawn, 0);
    assert!(right <= drawn.area.right() && right > drawn.area.right() - px(60.), "{right:?} {:?}", drawn.area);
    assert_eq!(drawn.gutter_right, gutter, "the gutter stays");
    assert_eq!(drawn.rows[1].number, Some(2));
    app.wheel((10_000., 0.), cx);
    assert_eq!(app.large_drawn(cx).scroll_x, px(0.));

    // A column out of sight is brought into view.
    for column in [2_500u32, 1] {
        app.reveal(&path, (1, column), Opening::Reveal, cx);
        app.frame(cx);
        let drawn = app.large_drawn(cx);
        let cell = drawn.rows[0].width / drawn.rows[0].text.len() as f32;
        let x = drawn.text_x - drawn.scroll_x + cell * (column - 1) as f32;
        assert!(x >= drawn.text_x - px(1.) && x + cell <= drawn.area.right() + px(1.), "column {column}: {x:?}");
    }
}

// Breaks (bug): the sideways place jumping while the user scrolls down past the wide row; Ctrl+Home or Ctrl+End
// leaving a view that looks empty.
#[gpui_kit::test]
fn the_sideways_place_stays_on_the_way_down_and_a_jump_starts_at_the_left(cx: &mut TestAppContext) {
    let text = "a".repeat(3_000) + "\n" + &numbered_lines(200);
    let (_guard, folder) = folder_with(&[("big.log", text.as_bytes())]);
    let app = opened(cx, &folder);
    large_setup(cx, size_limit(100), BLOCK);
    app.open_kept(&folder.join("big.log"), cx);
    app.wait_for_rows(cx);
    app.wait_for_scan(cx);
    app.frame(cx);
    app.wheel((-50., 0.), cx);
    let place = app.large_drawn(cx).scroll_x;
    assert!(place > px(100.));
    for first in [4, 7, 10] {
        app.wheel(NOTCH_DOWN, cx);
        app.wait_for_first(first, cx);
        assert_eq!(app.large_drawn(cx).scroll_x, place, "line {first}");
    }
    for key in ["ctrl-home", "ctrl-end"] {
        app.wheel((-50., 0.), cx);
        assert!(app.large_drawn(cx).scroll_x > px(0.), "{key}");
        app.view_key(key, cx);
        app.wait_within(CAP, key, cx, |app, cx| app.large_drawn(cx).scroll_x == px(0.));
    }
}

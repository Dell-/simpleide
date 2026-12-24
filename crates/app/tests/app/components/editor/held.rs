//! What the window does while a save's write, or the compare of a long text, is in flight (`Hold`).

use editor_component::test_support::{Hold, Step};

use super::*;

/// A file above the length whose compare leaves the keystroke, in lines of 100 bytes.
fn long_text() -> String {
    format!("{}\n", "a".repeat(99)).repeat(90_000)
}

fn long_file(cx: &mut TestAppContext) -> (tempfile::TempDir, PathBuf, Fixture) {
    let (guard, folder) = dir();
    let path = folder.join("long.txt");
    std::fs::write(&path, long_text()).unwrap();
    let app = opened(cx, &folder);
    // A closed question gives the focus back to the text in an active window only.
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.keep_open(&path, &long_text(), cx);
    (guard, path, app)
}

fn hold(step: Step, cx: &mut TestAppContext) -> Hold {
    cx.update(|cx| Hold::new(step, cx))
}

// Breaks (bug): the compare of a long text stays on the keystroke; or, off it, the tab counts as clean before the
// answer is there, so a close or a save drops an edit.
#[gpui_kit::test]
fn a_long_text_counts_as_edited_until_its_compare_answers(cx: &mut TestAppContext) {
    let (_guard, path, app) = long_file(cx);
    let compare = hold(Step::Compare, cx);
    app.type_key("x", Some("x"), cx);
    assert_eq!(compare.arrived(), 0, "another length needs no compare");
    app.type_key("backspace", None, cx);
    assert_eq!(compare.arrived(), 1);
    assert!(app.first_tab_has_dot(cx));
    app.close_tab("long.txt", cx);
    assert_eq!(app.tabs(cx), ["long.txt"], "closing asks first");
    app.press_key("escape", cx);
    compare.release_one();
    app.wait_until("the answer", cx, |app, cx| !app.first_tab_has_dot(cx));

    app.type_key("delete", None, cx);
    app.type_key("b", Some("b"), cx);
    app.type_key("ctrl-s", None, cx);
    let edited = format!("b{}", &long_text()[1..]);
    app.wait_until("the save", cx, |_, _| std::fs::read(&path).unwrap() == edited.as_bytes());
}

// Breaks (bug, data loss): the answer for the text of an earlier keystroke clears the mark over a later edit.
#[gpui_kit::test]
fn the_answer_for_an_older_text_is_dropped(cx: &mut TestAppContext) {
    let (_guard, _path, app) = long_file(cx);
    let compare = hold(Step::Compare, cx);
    app.type_key("delete", None, cx);
    app.type_key("a", Some("a"), cx);
    app.type_key("backspace", None, cx);
    app.type_key("b", Some("b"), cx);
    assert_eq!(compare.arrived(), 2);
    compare.release_one();
    cx.run_until_parked();
    assert!(app.first_tab_has_dot(cx));
}

// Breaks (bug): another program's change seen while the compare runs is never loaded into a tab that turns out clean.
#[gpui_kit::test]
fn a_change_seen_during_a_compare_is_loaded_once_the_text_proves_clean(cx: &mut TestAppContext) {
    let (_guard, path, app) = long_file(cx);
    let compare = hold(Step::Compare, cx);
    app.type_key("x", Some("x"), cx);
    app.type_key("backspace", None, cx);
    let look = hold(Step::Look, cx);
    std::fs::write(&path, "theirs\n").unwrap();
    app.wait_for_files("the look", cx, |_, _| look.arrived() > 0);
    drop(look);
    cx.run_until_parked();
    assert!(app.first_tab_has_dot(cx));
    drop(compare);
    app.wait_for_editor_text("theirs\n", cx);
}

// Breaks (bug): a dot that waits for a click: a save that ends, or an edit, in a tab that is not active.
#[gpui_kit::test]
fn the_dot_of_a_tab_that_is_not_active_comes_and_goes_by_itself(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let app = opened(cx, &folder);
    let write = hold(Step::Write, cx);
    app.keep_open(&folder.join("a.txt"), "hello\nworld\n", cx);
    let a = app.view(cx);
    app.type_key("x", Some("x"), cx);
    app.type_key("ctrl-s", None, cx);
    app.keep_open(&folder.join("b.txt"), "second\n", cx);
    assert!(app.first_tab_has_dot(cx));

    // No `frame` call from here on: only what the window draws by itself is read.
    drop(write);
    cx.run_until_parked();
    assert!(!app.first_tab_has_dot(cx), "the save ended");
    app.in_one_turn(cx, |window, cx| a.update(cx, |view, cx| view.insert("y", window, cx)));
    cx.run_until_parked();
    assert!(app.first_tab_has_dot(cx), "an edit");
}

// Breaks (bug): the window waits for a slow disk.
#[gpui_kit::test]
fn a_slow_write_stops_neither_typing_nor_drawing(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let (a, b) = (folder.join("a.txt"), folder.join("b.txt"));
    let app = opened(cx, &folder);
    // A click on a tab hands the focus to its text in an active window only.
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.keep_open(&b, "second\n", cx);
    app.keep_open(&a, "hello\nworld\n", cx);
    let write = hold(Step::Write, cx);
    app.type_key("x", Some("x"), cx);
    app.type_key("ctrl-s", None, cx);
    assert_eq!(write.arrived(), 1);
    app.type_key("y", Some("y"), cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("xyhello\nworld\n"));
    app.select_tab("b.txt", cx);
    // A hovered tab draws the x in place of the dot.
    app.hover("strip-empty", cx);
    // No `frame` call: only what the window draws by itself is read.
    app.in_one_turn(cx, |window, cx| save::press("z", Some("z"), window, cx));
    cx.run_until_parked();
    assert!(matches!(app.first_strip(cx).tabs[0].slot, DrawnSlot::Dot(_)), "drawn while the write is held");
    assert_eq!(std::fs::read(&a).unwrap(), b"hello\nworld\n");

    drop(write);
    app.wait_until("the write", cx, |_, _| std::fs::read(&a).unwrap() == b"xhello\nworld\n");
    assert!(matches!(app.first_strip(cx).tabs[1].slot, DrawnSlot::Dot(_)), "`y` is not on disk");
}

// Breaks (bug, data loss): a tab closed while its save writes cancels the write, which may leave a part of the file.
#[gpui_kit::test]
fn a_tab_closed_during_its_write_still_has_the_file_written(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let path = folder.join("a.txt");
    let app = opened(cx, &folder);
    app.keep_open(&path, "hello\nworld\n", cx);
    app.type_key("x", Some("x"), cx);
    let write = hold(Step::Write, cx);
    app.type_key("ctrl-s", None, cx);
    assert_eq!(write.arrived(), 1);
    let view = app.view(cx).downgrade();
    app.close_tab("a.txt", cx);
    app.click("close-confirm-discard", cx);
    app.wait_until("the tab to go", cx, |app, cx| app.tabs(cx).is_empty() && view.upgrade().is_none());
    assert_eq!(std::fs::read(&path).unwrap(), b"hello\nworld\n");

    drop(write);
    app.wait_until("the write", cx, |_, _| std::fs::read(&path).unwrap() == b"xhello\nworld\n");
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 2, "no temporary file left");
}

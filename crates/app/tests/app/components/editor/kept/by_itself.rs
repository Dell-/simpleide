//! What the save by itself must not do, and the edits it must not forget.

use super::*;

/// Seconds pass until `done`; the disk and its watch take real time.
fn seconds_until(app: &Fixture, what: &str, cx: &mut TestAppContext, mut done: impl FnMut() -> bool) {
    app.wait_until(what, cx, |app, cx| {
        second_passes(app, cx);
        done()
    });
}

// Breaks: a file that another program has just deleted is there again, by the save after a second or by the close.
#[gpui_kit::test]
fn a_file_just_deleted_is_not_written_again(cx: &mut TestAppContext) {
    for closes in [false, true] {
        let ((_guard, folder), (_homes, home)) = (two_files(), dir());
        let (app, path) = first_window(&home, &folder, cx);
        let look = app.hold(Step::Look, cx);
        app.type_key("x", Some("x"), cx);
        std::fs::remove_file(&path).unwrap();
        if closes {
            app.close_tab("a.txt", cx);
        } else {
            second_passes(&app, cx);
        }
        app.wait_for_strike("a.txt", true, cx);
        assert!(!path.exists(), "closes: {closes}");
        if !closes {
            app.close_tab("a.txt", cx);
        }
        assert!(app.tab_lines(cx).is_some(), "the text is nowhere else: it asks");
        app.click("close-confirm-accept", cx);
        app.wait_until("the save the user asked for", cx, |_, _| path.exists());
        assert_eq!(on_disk(&path), "xhello\nworld\n");
        drop(look);
        app.wait_until("the closed tab", cx, |app, cx| !app.tabs(cx).contains(&"a.txt".into()));
    }
}

// Breaks (data loss): a save between a rename in the tree and its announcement writes the old name again, and the tab
// then takes the renamed file's old text for its own.
#[gpui_kit::test]
fn a_save_in_the_middle_of_a_rename_goes_to_the_new_name(cx: &mut TestAppContext) {
    let ((_guard, folder), (_homes, home)) = (two_files(), dir());
    let (app, old) = first_window(&home, &folder, cx);
    let new = folder.join("new.txt");
    let look = app.hold(Step::Look, cx);
    app.type_key("x", Some("x"), cx);
    std::fs::rename(&old, &new).unwrap();
    second_passes(&app, cx);
    app.wait_for_strike("a.txt", true, cx);
    cx.update(|cx| contract::renames::announce(old.clone(), new.clone(), cx));
    drop(look);
    seconds_until(&app, "the save", cx, || on_disk(&new) == "xhello\nworld\n");
    assert!(!old.exists());
    assert_eq!(app.editor_text(cx).as_deref(), Some("xhello\nworld\n"));
}

// Breaks: a disk that hangs leaves every tab's x dead.
#[gpui_kit::test]
fn a_tab_whose_save_hangs_asks_and_frees_the_others(cx: &mut TestAppContext) {
    let ((_guard, folder), (_homes, home)) = (two_files(), dir());
    let path = folder.join("a.txt");
    let app = window_at(&home, &folder, cx);
    app.keep_open(&folder.join("b.txt"), "second\n", cx);
    app.keep_open(&path, "hello\nworld\n", cx);
    let write = app.hold(Step::Write, cx);
    app.type_key("x", Some("x"), cx);
    app.close_tab("a.txt", cx);
    assert!(app.tab_lines(cx).is_none());
    app.advance(Duration::from_secs(2), cx);
    assert!(app.tab_lines(cx).is_some(), "it has waited long enough");
    app.press_key("escape", cx);
    app.close_tab("b.txt", cx);
    app.wait_until("the other tab closed", cx, |app, cx| app.tabs(cx) == ["a.txt"]);
    drop(write);
    app.wait_until("the save", cx, |_, _| on_disk(&path) == "xhello\nworld\n");
}

// Breaks: Close All with a disk that hangs leaves the window without a close.
#[gpui_kit::test]
fn a_window_whose_tabs_hang_can_still_be_closed(cx: &mut TestAppContext) {
    let ((_guard, folder), (_homes, home)) = (two_files(), dir());
    let app = window_at(&home, &folder, cx);
    app.keep_open(&folder.join("b.txt"), "second\n", cx);
    app.keep_open(&folder.join("a.txt"), "hello\nworld\n", cx);
    let write = app.hold(Step::Write, cx);
    app.type_key("x", Some("x"), cx);
    app.close_from("b.txt", "close-all", cx);
    app.advance(Duration::from_secs(2), cx);
    assert!(app.wait_window_question(cx)[0].contains("a.txt"));
    app.click("close-dialog-cancel", cx);
    app.system_close(cx);
    app.advance(Duration::from_secs(2), cx);
    // The edits are kept, so the window needs no answer from the disk.
    app.wait_closed(cx);
    drop(write);
}

// Breaks: a long text is written again and again at the close of its tab, or asked about right after its save.
#[gpui_kit::test]
fn a_long_text_is_written_once_at_the_close_of_its_tab(cx: &mut TestAppContext) {
    let ((_guard, folder), (_homes, home)) = (dir(), dir());
    let (path, text) = (folder.join("long.txt"), format!("{}\n", "a".repeat(99)).repeat(90_000));
    std::fs::write(&path, &text).unwrap();
    let app = window_at(&home, &folder, cx);
    app.keep_open(&path, &text, cx);
    let (compare, write) = (app.hold(Step::Compare, cx), app.hold(Step::Write, cx));
    app.type_key("x", Some("x"), cx);
    app.close_tab("long.txt", cx);
    app.wait_held(&write, 1, cx);
    write.release_one();
    app.wait_until("the closed tab", cx, |app, cx| !app.tabs(cx).contains(&"long.txt".into()));
    assert_eq!((write.arrived(), compare.arrived()), (1, 0));
    assert_eq!(on_disk(&path).len(), text.len() + 1);
}

// Breaks (data loss, no mark): the file goes and comes back, as a `git stash` has it, and the edit waits for the next key.
#[gpui_kit::test]
fn a_file_that_comes_back_gets_the_edits(cx: &mut TestAppContext) {
    let ((_guard, folder), (_homes, home)) = (two_files(), dir());
    let (app, path) = first_window(&home, &folder, cx);
    let away = home.join("away");
    app.type_key("x", Some("x"), cx);
    std::fs::rename(&path, &away).unwrap();
    second_passes(&app, cx);
    app.wait_for_strike("a.txt", true, cx);
    std::fs::rename(&away, &path).unwrap();
    seconds_until(&app, "the save", cx, || on_disk(&path) == "xhello\nworld\n");
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Breaks: an undo during a save is lost: the disk keeps what the user took back, also when the tab closes at once.
#[gpui_kit::test]
fn an_undo_during_a_save_reaches_the_disk(cx: &mut TestAppContext) {
    for closes in [false, true] {
        let ((_guard, folder), (_homes, home)) = (two_files(), dir());
        let (app, path) = first_window(&home, &folder, cx);
        let write = app.hold(Step::Write, cx);
        app.type_key("x", Some("x"), cx);
        second_passes(&app, cx);
        app.wait_held(&write, 1, cx);
        app.type_key("backspace", None, cx);
        if closes {
            app.close_tab("a.txt", cx);
        } else {
            second_passes(&app, cx);
        }
        write.release_one();
        app.wait_until("the first write", cx, |_, _| on_disk(&path) == "xhello\nworld\n");
        app.wait_held(&write, 2, cx);
        write.release_one();
        app.wait_until("the undo", cx, |_, _| on_disk(&path) == "hello\nworld\n");
    }
}

// Breaks: a composition begun within the second and given up leaves the edit before it unsaved.
#[gpui_kit::test]
fn a_composition_given_up_does_not_stop_the_save(cx: &mut TestAppContext) {
    let ((_guard, folder), (_homes, home)) = (two_files(), dir());
    let (app, path) = first_window(&home, &folder, cx);
    app.type_key("x", Some("x"), cx);
    app.compose("n", cx);
    second_passes(&app, cx);
    assert_eq!(on_disk(&path), "hello\nworld\n", "half a character is no text");
    app.compose("", cx);
    seconds_until(&app, "the save", cx, || on_disk(&path) == "xhello\nworld\n");
}

/// A tab with an edit whose save hangs, and the question its close asks after the wait.
fn asked_during_a_save(home: &Path, folder: &Path, cx: &mut TestAppContext) -> (Fixture, PathBuf, Hold) {
    let (app, path) = first_window(home, folder, cx);
    let write = app.hold(Step::Write, cx);
    app.type_key("x", Some("x"), cx);
    app.close_tab("a.txt", cx);
    app.wait_held(&write, 1, cx);
    app.advance(Duration::from_secs(2), cx);
    assert!(app.tab_lines(cx).is_some());
    (app, path, write)
}

// Breaks (data loss): the user takes Don't Save while the disk hangs, and the dropped text replaces the file later.
#[gpui_kit::test]
fn dont_save_stops_the_save_that_hangs(cx: &mut TestAppContext) {
    let ((_guard, folder), (_homes, home)) = (two_files(), dir());
    let (app, path, write) = asked_during_a_save(&home, &folder, cx);
    app.click("close-confirm-discard", cx);
    app.wait_until("the closed tab", cx, |app, cx| !app.tabs(cx).contains(&"a.txt".into()));
    drop(write);
    cx.run_until_parked();
    // The write has no end to wait for: real time for it to do harm.
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(10));
        cx.run_until_parked();
        assert_eq!(on_disk(&path), "hello\nworld\n");
    }
    let files = std::fs::read_dir(&folder).unwrap().filter(|entry| entry.as_ref().unwrap().file_name() != ".side");
    assert_eq!(files.count(), 2, "no temporary file left");
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Breaks: Save in the question about a file deleted meanwhile does nothing and says nothing.
#[gpui_kit::test]
fn a_file_deleted_under_the_question_is_asked_about_again(cx: &mut TestAppContext) {
    let ((_guard, folder), (_homes, home)) = (two_files(), dir());
    let (app, path, write) = asked_during_a_save(&home, &folder, cx);
    let before = app.tab_lines(cx);
    let look = app.hold(Step::Look, cx);
    app.click("close-confirm-accept", cx);
    std::fs::remove_file(&path).unwrap();
    drop(write);
    app.wait_until("the question about a deleted file", cx, |app, cx| {
        let now = app.tab_lines(cx);
        now.is_some() && now != before
    });
    assert!(!path.exists());
    app.frame(cx);
    app.click("close-confirm-accept", cx);
    app.wait_until("the closed tab", cx, |app, cx| !app.tabs(cx).contains(&"a.txt".into()));
    assert_eq!(on_disk(&path), "xhello\nworld\n");
    drop(look);
}

// Breaks (no mark): Ctrl+S writes half a character, which is given up before the write ends, and the disk keeps it.
#[gpui_kit::test]
fn half_a_character_saved_and_given_up_leaves_the_disk(cx: &mut TestAppContext) {
    let ((_guard, folder), (_homes, home)) = (two_files(), dir());
    let (app, path) = first_window(&home, &folder, cx);
    let write = app.hold(Step::Write, cx);
    app.type_key("x", Some("x"), cx);
    app.compose("n", cx);
    app.type_key("ctrl-s", None, cx);
    app.wait_held(&write, 1, cx);
    app.compose("", cx);
    write.release_one();
    app.wait_until("the half character", cx, |_, _| on_disk(&path) == "xnhello\nworld\n");
    drop(write);
    seconds_until(&app, "the text", cx, || on_disk(&path) == "xhello\nworld\n");
}

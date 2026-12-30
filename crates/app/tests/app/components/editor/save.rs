//! Ctrl+S, what a failed save says, and a save asked for while one runs.

use std::cell::Cell;
use std::rc::Rc;

use contract::{Saved, WindowRestart};
use editor_component::test_support::{Hold, Step};
use gpui_kit::{Task, Window};

use super::*;

impl Fixture {
    pub(super) fn keep_open(&self, path: &Path, text: &str, cx: &mut TestAppContext) {
        self.open_file(path.to_str().unwrap(), Opening::Keep, cx);
        self.wait_for_editor_text(text, cx);
    }

    /// Runs `then` in one turn of the UI thread: no background work, a save's write included, runs in between.
    pub(super) fn in_one_turn<R>(&self, cx: &mut TestAppContext, then: impl FnOnce(&mut Window, &mut gpui_kit::App) -> R) -> R {
        cx.update_window(self.window.into(), |_, window, cx| then(window, cx)).unwrap()
    }

    pub(super) fn outcome(&self, task: Task<Saved>, cx: &mut TestAppContext) -> Saved {
        let got = Rc::new(Cell::new(None));
        let seen = got.clone();
        cx.update(|cx| cx.spawn(async move |_| seen.set(Some(task.await))).detach());
        self.wait_until("the save to answer", cx, |_, _| got.get().is_some());
        got.get().unwrap()
    }
}

pub(super) fn press(key: &'static str, text: Option<&str>, window: &mut Window, cx: &mut gpui_kit::App) {
    let mut keystroke = Keystroke::parse(key).unwrap();
    keystroke.key_char = text.map(str::to_string);
    window.dispatch_keystroke(keystroke, cx);
}

// Breaks (bug): a Save button in the strip; Ctrl+S saves another tab, rewrites a file with nothing to
// save, or takes the keys from the text.
#[gpui_kit::test]
fn ctrl_s_saves_the_active_tab_and_the_editors_strip_has_no_button(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let (a, b) = (folder.join("a.txt"), folder.join("b.txt"));
    let app = opened(cx, &folder);
    app.keep_open(&a, "hello\nworld\n", cx);
    assert_eq!(app.first_strip(cx).actions.len(), 0);
    let inode = std::fs::metadata(&a).unwrap().ino();
    app.type_key("ctrl-s", None, cx);
    assert_eq!(std::fs::metadata(&a).unwrap().ino(), inode);

    app.type_key("x", Some("x"), cx);
    app.keep_open(&b, "second\n", cx);
    app.type_key("y", Some("y"), cx);
    assert_eq!(app.first_strip(cx).actions.len(), 0, "also with something to save");
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the save", cx, |_, _| std::fs::read(&b).unwrap() == b"ysecond\n");
    assert_eq!(std::fs::read(&a).unwrap(), b"hello\nworld\n", "the other tab is not saved");
    app.type_key("z", Some("z"), cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("yzsecond\n"), "the keys are in the text");
}

// Breaks (bug): a deleted file whose tab has no edits cannot be written again.
#[gpui_kit::test]
fn ctrl_s_writes_a_deleted_file_again(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = folder.join("a.txt");
    std::fs::write(&path, "kept\n").unwrap();
    let app = opened(cx, &folder);
    app.keep_open(&path, "kept\n", cx);
    std::fs::remove_file(&path).unwrap();
    app.wait_until("the deleted mark", cx, |app, cx| app.first_strip(cx).tabs[0].strike);
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the file", cx, |_, _| std::fs::read(&path).ok().as_deref() == Some(b"kept\n"));
}

// Breaks (bug): a save asked for while one runs (Save in a closing question after Ctrl+S) is refused at once, and the
// close is dropped although the file is being written.
#[gpui_kit::test]
fn a_second_save_during_a_running_one_gets_its_outcome(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let path = folder.join("a.txt");
    let app = opened(cx, &folder);
    app.keep_open(&path, "hello\nworld\n", cx);
    app.type_key("x", Some("x"), cx);
    let restart: WindowRestart = app.window_restart(cx);
    let hold = cx.update(|cx| Hold::new(Step::Write, cx));
    let (first, second) = app.in_one_turn(cx, |_, cx| (restart.save_all(cx), restart.save_all(cx)));
    cx.run_until_parked();
    // One write: a second one would wait at the hold and the second answer with it.
    hold.release_one();
    assert_eq!((app.outcome(first, cx), app.outcome(second, cx)), (Saved::Done, Saved::Done));
    assert_eq!(hold.arrived(), 1);
    assert_eq!(std::fs::read(&path).unwrap(), b"xhello\nworld\n");
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Breaks (bug, data loss): text typed while a save runs is reported saved by the next save, so a close drops it.
#[gpui_kit::test]
fn a_save_asked_after_typing_during_a_running_one_writes_the_newer_text(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let path = folder.join("a.txt");
    let app = opened(cx, &folder);
    app.keep_open(&path, "hello\nworld\n", cx);
    app.type_key("x", Some("x"), cx);
    let restart = app.window_restart(cx);
    let second = app.in_one_turn(cx, |window, cx| {
        press("ctrl-s", None, window, cx);
        press("y", Some("y"), window, cx);
        restart.save_all(cx)
    });
    assert_eq!(app.outcome(second, cx), Saved::Done);
    assert_eq!(std::fs::read(&path).unwrap(), b"xyhello\nworld\n");
    assert!(!app.first_tab_has_dot(cx));
}

// Breaks (bug): Overwrite clicked while a save runs closes the question and does nothing.
#[gpui_kit::test]
fn an_overwrite_clicked_during_a_running_save_is_not_lost(cx: &mut TestAppContext) {
    let (_guard, path, app) = conflict(cx);
    app.save_and_wait_for_toast(cx);
    let toast = app.shown_notices(cx).remove(0);
    let button = SharedString::from(format!("toast-action-{}-Overwrite", toast.id));
    app.in_one_turn(cx, |window, cx| {
        press("ctrl-s", None, window, cx);
        window.click(button, cx);
    });
    app.wait_until("the overwrite", cx, |app, cx| {
        std::fs::read(&path).unwrap() == b"\xef\xbb\xbfxone\r\ntwo\r\n" && !app.first_tab_has_dot(cx)
    });
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Breaks (bug): a folder that cannot be written blamed on the file, no word on what to do, or the toast left after the
// save worked.
#[gpui_kit::test]
fn a_save_into_a_folder_that_cannot_be_written_says_so_until_a_save_succeeds(cx: &mut TestAppContext) {
    if std::fs::metadata("/proc/self").is_ok_and(|me| me.uid() == 0) {
        eprintln!("SKIPPED a_save_into_a_folder_that_cannot_be_written: root writes any folder");
        return;
    }
    let (_guard, folder) = dir();
    let src = folder.join("src");
    std::fs::create_dir(&src).unwrap();
    let path = src.join("a.txt");
    std::fs::write(&path, "kept\n").unwrap();
    let app = opened(cx, &folder);
    app.keep_open(&path, "kept\n", cx);
    app.type_key("x", Some("x"), cx);

    std::fs::set_permissions(&src, std::fs::Permissions::from_mode(0o555)).unwrap();
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the toast", cx, |app, cx| !app.notices(cx).is_empty());
    std::fs::set_permissions(&src, std::fs::Permissions::from_mode(0o755)).unwrap();
    let title = "Cannot save src/a.txt: no permission to write to its folder.";
    assert_eq!(app.notices(cx), [title]);
    let todo = "Change the permissions of the folder src and save again.";
    assert_eq!(app.drawn(cx)[0].detail.text, format!("Your edits are kept in the tab. {todo}"));
    assert_eq!(std::fs::read(&path).unwrap(), b"kept\n");

    app.type_key("ctrl-s", None, cx);
    app.wait_until("the save and its toast to go", cx, |app, cx| {
        std::fs::read(&path).unwrap() == b"xkept\n" && app.notices(cx).is_empty()
    });
}

// Breaks (bug): the toast sends the user to the file's own folder when the one that refuses is further up.
#[gpui_kit::test]
fn a_closed_folder_further_up_is_the_one_the_toast_names(cx: &mut TestAppContext) {
    if std::fs::metadata("/proc/self").is_ok_and(|me| me.uid() == 0) {
        eprintln!("SKIPPED a_closed_folder_further_up_is_the_one_the_toast_names: root searches any folder");
        return;
    }
    let (_guard, folder) = dir();
    let above = folder.join("above");
    std::fs::create_dir_all(above.join("deep/deeper")).unwrap();
    let path = above.join("deep/deeper/a.txt");
    std::fs::write(&path, "kept\n").unwrap();
    let app = opened(cx, &folder);
    app.keep_open(&path, "kept\n", cx);
    app.type_key("x", Some("x"), cx);
    std::fs::set_permissions(&above, std::fs::Permissions::from_mode(0o600)).unwrap();
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the toast", cx, |app, cx| !app.notices(cx).is_empty());
    std::fs::set_permissions(&above, std::fs::Permissions::from_mode(0o755)).unwrap();
    let todo = "Change the permissions of the folder above and save again.";
    assert_eq!(app.drawn(cx)[0].detail.text, format!("Your edits are kept in the tab. {todo}"));
}

// Breaks (bug): a file made read-only after it was opened is written over by Ctrl+S or Overwrite without a word.
#[gpui_kit::test]
fn a_file_made_read_only_after_it_was_opened_is_not_written(cx: &mut TestAppContext) {
    if std::fs::metadata("/proc/self").is_ok_and(|me| me.uid() == 0) {
        eprintln!("SKIPPED a_file_made_read_only_after_it_was_opened: root may write a 0444 file");
        return;
    }
    let (_guard, folder) = dir();
    let path = folder.join("a.txt");
    std::fs::write(&path, "kept\n").unwrap();
    let app = opened(cx, &folder);
    app.keep_open(&path, "kept\n", cx);
    app.type_key("x", Some("x"), cx);
    let mode = |mode: u32| std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();

    mode(0o444);
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the toast", cx, |app, cx| !app.notices(cx).is_empty());
    assert_eq!(app.notices(cx), [format!("Cannot save {}: permission denied.", below_folder(&path))]);
    let todo = "Your edits are kept in the tab. Change the file's permissions and save again.";
    assert_eq!(app.drawn(cx)[0].detail.text, todo);
    assert!(app.first_tab_has_dot(cx));
    assert_eq!(std::fs::read(&path).unwrap(), b"kept\n");

    mode(0o644);
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the save and its toast to go", cx, |app, cx| {
        std::fs::read(&path).unwrap() == b"xkept\n" && app.notices(cx).is_empty()
    });
}

// Breaks (bug, data loss): only Ctrl+S looks at the file's permissions, and Overwrite writes over a read-only file.
#[gpui_kit::test]
fn overwrite_does_not_write_a_file_made_read_only(cx: &mut TestAppContext) {
    if std::fs::metadata("/proc/self").is_ok_and(|me| me.uid() == 0) {
        eprintln!("SKIPPED overwrite_does_not_write_a_file_made_read_only: root may write a 0444 file");
        return;
    }
    let (_guard, path, app) = conflict(cx);
    app.save_and_wait_for_toast(cx);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
    app.overwrite(cx);
    app.wait_until("the refusal", cx, |app, cx| app.notices(cx).len() == 2);
    let denied = "Cannot save src/a.txt: permission denied.".to_string();
    assert_eq!(app.notices(cx), [changed_title(&path), denied], "the question is asked again");
    assert_eq!(std::fs::read(&path).unwrap(), b"theirs, and longer\n");
    assert!(app.first_tab_has_dot(cx));
}

// Breaks (bug): a folder that took the file's place is offered another Overwrite, which can never work.
#[gpui_kit::test]
fn overwrite_of_a_file_turned_into_a_folder_does_not_ask_again(cx: &mut TestAppContext) {
    let (_guard, path, app) = conflict(cx);
    app.save_and_wait_for_toast(cx);
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    app.overwrite(cx);
    let title = "Cannot save src/a.txt: a folder has its name.".to_string();
    app.wait_until("the refusal", cx, |app, cx| app.notices(cx).contains(&title));
    assert_eq!(app.notices(cx), [title]);
}

// Breaks (bug): the pointer on a tab does not say why its name is struck through or what the dot means.
#[gpui_kit::test]
fn a_tabs_tooltip_names_its_state(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = folder.join("a.txt");
    std::fs::write(&path, "kept\n").unwrap();
    let app = opened(cx, &folder);
    app.keep_open(&path, "kept\n", cx);
    assert_eq!(app.first_strip(cx).tabs[0].tooltip.1, None);
    app.type_key("x", Some("x"), cx);
    assert_eq!(app.first_strip(cx).tabs[0].tooltip.1.as_deref(), Some("Unsaved changes"));
    std::fs::remove_file(&path).unwrap();
    app.wait_until("the deleted mark", cx, |app, cx| app.first_strip(cx).tabs[0].strike);
    assert_eq!(app.first_strip(cx).tabs[0].tooltip.1.as_deref(), Some("Deleted on disk"));
}

// Breaks (bug): a file's name with a line break or a sign that turns the direction breaks the row that asks about
// losing it.
#[gpui_kit::test]
fn a_question_row_names_a_file_without_line_breaks_or_direction_signs(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = folder.join("a\n\u{202e}\u{2066}b.txt");
    std::fs::write(&path, "hello\n").unwrap();
    // Without the file tree, whose own row does not take such a name yet.
    let app = open_list(cx, &[editor_component::COMPONENT], Some(&folder));
    app.keep_open(&path, "hello\n", cx);
    app.type_key("x", Some("x"), cx);

    let restart = app.window_restart(cx);
    let task = cx.update(|cx| restart.facts(&[], cx));
    let got = Rc::new(Cell::new(None));
    let seen = got.clone();
    cx.update(|cx| cx.spawn(async move |_| seen.set(Some(task.await))).detach());
    cx.run_until_parked();

    let facts = got.take().expect("facts answers");
    assert_eq!(facts.unsaved.iter().map(|file| file.name.as_str()).collect::<Vec<_>>(), ["ab.txt"]);
}

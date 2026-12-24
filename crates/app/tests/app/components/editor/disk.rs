//! Open files follow changes on disk. Every wait ends on the expected state; a "nothing happens" assertion
//! first waits for a clean sibling in the same folder, written after the change, to have reloaded.

use super::*;

use std::sync::{Arc, LazyLock, Mutex, Once};

use editor_component::test_support::{Hold, Step, UndoLimit, Watches};
use gpui_kit::Entity;

impl Fixture {
    pub(super) fn view(&self, cx: &mut TestAppContext) -> Entity<TextView> {
        cx.update(|cx| self.app.read(cx).active_view(cx)).expect("a tab").downcast().expect("an editor tab")
    }

    fn cursor(&self, cx: &mut TestAppContext) -> (u32, u32) {
        let view = self.view(cx);
        cx.update(|cx| view.read(cx).cursor(cx)).expect("drawn")
    }

    fn scroll_top(&self, cx: &mut TestAppContext) -> f64 {
        let view = self.view(cx);
        cx.update(|cx| view.read(cx).scroll_top(cx)).expect("drawn")
    }

    pub(crate) fn struck(&self, name: &str, cx: &mut TestAppContext) -> bool {
        self.first_strip(cx).tabs.iter().any(|tab| tab.label.text == name && tab.strike)
    }

    fn open_and_read(&self, path: &Path, text: &str, cx: &mut TestAppContext) {
        self.open_file(path.to_str().unwrap(), Opening::Keep, cx);
        self.wait_for_editor_text(text, cx);
    }

    fn wait_for_dot(&self, dot: bool, cx: &mut TestAppContext) {
        self.wait_until("the unsaved dot", cx, |app, cx| app.first_tab_has_dot(cx) == dot);
    }

    pub(crate) fn wait_for_strike(&self, name: &'static str, strike: bool, cx: &mut TestAppContext) {
        self.wait_until("the deleted mark", cx, |app, cx| app.struck(name, cx) == strike);
    }
}

static WARNINGS: LazyLock<Arc<Mutex<Vec<String>>>> = LazyLock::new(Default::default);

struct Collect;

impl log::Log for Collect {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            WARNINGS.lock().unwrap().push(record.args().to_string());
        }
    }

    fn flush(&self) {}
}

/// Every warning of this test binary from now on; a test filters by its own folder.
fn warnings() -> Arc<Mutex<Vec<String>>> {
    static SET: Once = Once::new();
    SET.call_once(|| {
        log::set_logger(&Collect).unwrap();
        log::set_max_level(log::LevelFilter::Warn);
    });
    WARNINGS.clone()
}

fn numbered(count: usize) -> String {
    (0..count).map(|line| format!("line {line} (\n")).collect()
}

/// Another program's save: a new file renamed over the old one.
fn replace(path: &Path, text: &str) {
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, text).unwrap();
    std::fs::rename(temp, path).unwrap();
}

// Breaks (bug): a clean tab keeps the old text after another program wrote the file (in place or by a rename), shows a
// mark, loses the cursor or the scroll, or takes the next save for a conflict.
#[gpui_kit::test]
fn a_tab_without_edits_shows_the_new_text_and_keeps_cursor_and_scroll(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = folder.join("log.txt");
    let before = numbered(200);
    std::fs::write(&path, &before).unwrap();
    let app = opened(cx, &folder);
    app.open_and_read(&path, &before, cx);
    for _ in 0..3 {
        app.type_key("pagedown", None, cx);
    }
    app.type_key("right", None, cx);
    app.type_key("right", None, cx);
    let (cursor, scroll) = (app.cursor(cx), app.scroll_top(cx));
    assert!(cursor.0 > 0 && scroll < 0., "{cursor:?} {scroll}");

    let appended = format!("{before}appended )\n");
    std::fs::write(&path, &appended).unwrap();
    app.wait_for_editor_text(&appended, cx);
    assert_eq!((app.cursor(cx), app.scroll_top(cx)), (cursor, scroll));
    assert!(!app.first_tab_has_dot(cx) && app.notices(cx).is_empty());

    replace(&path, "short\nfile");
    app.wait_for_editor_text("short\nfile", cx);
    assert_eq!(app.cursor(cx), (1, 2), "the cursor is as far as the text reaches");

    app.type_key("x", Some("x"), cx);
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the save", cx, |_, _| std::fs::read(&path).unwrap() == b"short\nfixle");
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Breaks (bug): a reload clears the undo history, leaves a dot after the redo, or makes one step of two reloads.
#[gpui_kit::test]
fn a_reload_is_one_undo_step(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let path = folder.join("a.txt");
    let app = opened(cx, &folder);
    app.open_and_read(&path, "hello\nworld\n", cx);
    std::fs::write(&path, "hello\r\nthere\r\nworld\r\n").unwrap();
    app.wait_for_editor_text("hello\nthere\nworld\n", cx);
    std::fs::write(&path, "bye\r\n").unwrap();
    app.wait_for_editor_text("bye\n", cx);

    app.type_key("ctrl-z", None, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("hello\nthere\nworld\n"));
    assert!(app.first_tab_has_dot(cx), "it differs from the disk");
    app.type_key("ctrl-z", None, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("hello\nworld\n"));
    app.type_key("ctrl-y", None, cx);
    app.type_key("ctrl-y", None, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("bye\n"));
    assert!(!app.first_tab_has_dot(cx));
}

// Breaks (bug): a reload is recorded as an ordinary edit, so undo keeps its text past the limit.
#[gpui_kit::test]
fn undo_forgets_the_oldest_reloads_past_the_limit(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let path = folder.join("a.txt");
    // Each reload below replaces four bytes by four: two of them fit, the third does not.
    cx.update(|cx| cx.set_global(UndoLimit(20)));
    std::fs::write(&path, "aaaa\n").unwrap();
    let app = opened(cx, &folder);
    app.open_and_read(&path, "aaaa\n", cx);
    for text in ["bbbb\n", "cccc\n", "dddd\n"] {
        std::fs::write(&path, text).unwrap();
        app.wait_for_editor_text(text, cx);
    }
    app.type_key("x", Some("x"), cx);
    assert!(app.first_tab_has_dot(cx));

    for (text, dot) in [("dddd\n", false), ("cccc\n", true), ("bbbb\n", true), ("bbbb\n", true)] {
        app.type_key("ctrl-z", None, cx);
        assert_eq!(app.editor_text(cx).as_deref(), Some(text));
        assert_eq!(app.first_tab_has_dot(cx), dot, "{text:?}");
    }
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Breaks (bug, data loss): a reload replaces the user's edits, or the change on disk is taken as seen and the next save
// writes over it.
#[gpui_kit::test]
fn a_tab_with_edits_keeps_them_and_the_next_save_asks(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let (a, b) = (folder.join("a.txt"), folder.join("b.txt"));
    let app = opened(cx, &folder);
    app.open_and_read(&a, "hello\nworld\n", cx);
    app.type_key("x", Some("x"), cx);
    app.open_and_read(&b, "second\n", cx);

    std::fs::write(&a, "theirs\n").unwrap();
    std::fs::write(&b, "later\n").unwrap();
    app.wait_for_editor_text("later\n", cx);
    assert!(app.notices(cx).is_empty() && app.first_tab_has_dot(cx) && !app.struck("a.txt", cx));
    // Opening the path again shows the tab and gives its text the keys.
    app.open_file(a.to_str().unwrap(), Opening::Keep, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("xhello\nworld\n"));
    app.save_and_wait_for_toast(cx);
    assert_eq!(app.notices(cx), [changed_title(&a)]);
    assert_eq!(std::fs::read(&a).unwrap(), b"theirs\n");
}

// Breaks (bug, data loss): a deleted file's tab shows nothing until clicked, loses its text, closes without a question,
// or Save does not write it again.
#[gpui_kit::test]
fn a_deleted_file_is_marked_and_its_tab_asks_before_it_closes(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let (a, b) = (folder.join("a.txt"), folder.join("b.txt"));
    let app = opened(cx, &folder);
    app.open_and_read(&a, "hello\nworld\n", cx);
    app.open_and_read(&b, "second\n", cx);

    std::fs::remove_file(&a).unwrap();
    app.wait_for_strike("a.txt", true, cx);
    assert!(!app.struck("b.txt", cx));
    app.select_tab("a.txt", cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("hello\nworld\n"));
    assert!(app.shows("notice-bar", cx));

    app.close_tab("a.txt", cx);
    let lines = app.tab_lines(cx).expect("the tab asks");
    assert_eq!(lines[..2], ["Save a.txt again?", "It was deleted on disk; its text is only in this tab."]);
    app.press_enter(cx);
    app.wait_until("the tab to close", cx, |app, cx| app.tabs(cx) == ["b.txt"]);
    assert_eq!(std::fs::read(&a).unwrap(), b"hello\nworld\n");
}

// Breaks (bug): a file moved away and back (or made again) stays marked, keeps the old text, or an edited tab loses its
// edits to the file that came back.
#[gpui_kit::test]
fn a_file_that_comes_back_loses_the_mark(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let path = folder.join("a.txt");
    let app = opened(cx, &folder);
    app.open_and_read(&path, "hello\nworld\n", cx);

    std::fs::rename(&path, folder.join("away.txt")).unwrap();
    app.wait_for_strike("a.txt", true, cx);
    std::fs::write(&path, "made again\n").unwrap();
    app.wait_for_editor_text("made again\n", cx);
    app.wait_for_strike("a.txt", false, cx);
    assert!(!app.shows("notice-bar", cx) && !app.first_tab_has_dot(cx));

    app.type_key("x", Some("x"), cx);
    std::fs::remove_file(&path).unwrap();
    app.wait_for_strike("a.txt", true, cx);
    std::fs::write(&path, "theirs\n").unwrap();
    app.wait_for_strike("a.txt", false, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("xmade again\n"));
    app.wait_for_dot(true, cx);
    app.save_and_wait_for_toast(cx);
    assert_eq!(app.notices(cx), [changed_title(&path)]);
    assert_eq!(std::fs::read(&path).unwrap(), b"theirs\n");
}

// Breaks (bug): after its folder is removed and made again later (a branch switch), a tab stays marked for good.
#[gpui_kit::test]
fn a_file_whose_folders_come_back_is_followed_again(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let inner = folder.join("src").join("deep");
    std::fs::create_dir_all(&inner).unwrap();
    let path = inner.join("a.txt");
    std::fs::write(&path, "one\n").unwrap();
    let app = opened(cx, &folder);
    app.open_and_read(&path, "one\n", cx);

    std::fs::remove_dir_all(folder.join("src")).unwrap();
    app.wait_for_strike("a.txt", true, cx);
    std::fs::create_dir_all(&inner).unwrap();
    std::fs::write(&path, "two\n").unwrap();
    app.wait_for_editor_text("two\n", cx);
    app.wait_for_strike("a.txt", false, cx);
    std::fs::write(&path, "three\n").unwrap();
    app.wait_for_editor_text("three\n", cx);
}

// Breaks (bug): a watch per folder (the system's limit of watches is reached), a file outside the open folder not
// followed, or a watch that outlives its tabs.
#[gpui_kit::test]
fn one_watch_covers_every_folder_of_an_open_file_and_only_while_one_is_open(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let (_other, outside) = two_files();
    std::fs::create_dir(folder.join("src")).unwrap();
    std::fs::write(folder.join("src").join("c.txt"), "third\n").unwrap();
    let app = opened(cx, &folder);
    app.open_and_read(&folder.join("a.txt"), "hello\nworld\n", cx);
    let watches = app.watches(cx);
    app.open_and_read(&folder.join("src").join("c.txt"), "third\n", cx);
    app.open_and_read(&outside.join("a.txt"), "hello\nworld\n", cx);
    let mut all = vec![folder.clone(), folder.join("src"), outside.clone()];
    all.sort();
    assert_eq!((watches.dirs(), watches.starts()), (all, 1));

    std::fs::write(outside.join("a.txt"), "changed outside\n").unwrap();
    app.wait_for_editor_text("changed outside\n", cx);

    for name in ["a.txt", "a.txt", "c.txt"] {
        app.close_tab(name, cx);
    }
    app.wait_until("the watch to go", cx, |_, _| watches.dirs().is_empty() && !watches.is_watching());
    app.open_and_read(&folder.join("a.txt"), "hello\nworld\n", cx);
    assert_eq!(watches.starts(), 2);
}

// Breaks (bug): every change under the one watch reads every open file again.
#[gpui_kit::test]
fn a_change_in_one_folder_looks_at_no_file_of_another(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (x, y) = (folder.join("x"), folder.join("y"));
    for sub in [&x, &y] {
        std::fs::create_dir(sub).unwrap();
        std::fs::write(sub.join("f.txt"), "one\n").unwrap();
    }
    std::fs::rename(x.join("f.txt"), x.join("x.txt")).unwrap();
    let app = opened(cx, &folder);
    for path in [x.join("x.txt"), y.join("f.txt")] {
        app.open_and_read(&path, "one\n", cx);
        std::fs::write(&path, "two\n").unwrap();
        app.wait_for_editor_text("two\n", cx);
    }
    let watches = app.watches(cx);
    let (in_x, in_y) = (watches.looks_of(&x), watches.looks_of(&y));

    std::fs::write(y.join("f.txt"), "three\n").unwrap();
    app.wait_for_editor_text("three\n", cx);
    assert!(watches.looks_of(&y) > in_y);
    assert_eq!(watches.looks_of(&x), in_x);
}

// Breaks (bug): a watch that cannot start blocks the open, warns at every look, stays off for good, or lets a save
// skip its check.
#[gpui_kit::test]
fn a_watch_that_cannot_start_warns_once_and_is_tried_again_at_the_next_tab(cx: &mut TestAppContext) {
    let warnings = warnings();
    let (_guard, folder) = two_files();
    let (a, b, c) = (folder.join("a.txt"), folder.join("b.txt"), folder.join("c.txt"));
    std::fs::write(&c, "third\n").unwrap();
    let app = opened(cx, &folder);
    cx.update(|cx| Watches::refuse_start(true, cx));
    app.open_and_read(&a, "hello\nworld\n", cx);
    let said = || warnings.lock().unwrap().iter().filter(|line| line.contains(folder.to_str().unwrap())).count();
    assert_eq!(said(), 1);
    assert!(app.notices(cx).is_empty() && !app.shows("notice-bar", cx) && !app.watches(cx).is_watching());

    std::fs::write(&a, "theirs\n").unwrap();
    app.type_key("x", Some("x"), cx);
    app.save_and_wait_for_toast(cx);
    assert_eq!(app.notices(cx), [changed_title(&a)]);
    cx.update(|cx| Watches::refuse_start(false, cx));
    app.open_and_read(&c, "third\n", cx);
    let watches = app.watches(cx);
    assert!(watches.is_watching() && watches.starts() == 1);
    std::fs::write(&b, "later\n").unwrap();
    std::fs::write(&c, "after\n").unwrap();
    app.wait_for_editor_text("after\n", cx);
    assert_eq!(said(), 1);
}

// Breaks (bug): the Editor takes its own save for another program's change.
#[gpui_kit::test]
fn an_own_save_is_no_change_on_disk(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let (a, b) = (folder.join("a.txt"), folder.join("b.txt"));
    let app = opened(cx, &folder);
    app.open_and_read(&b, "second\n", cx);
    let sibling = app.view(cx);
    app.open_and_read(&a, "hello\nworld\n", cx);
    app.type_key("x", Some("x"), cx);
    app.type_key("ctrl-s", None, cx);
    app.wait_for_dot(false, cx);
    app.type_key("y", Some("y"), cx);
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the second save", cx, |_, _| std::fs::read(&a).unwrap() == b"xyhello\nworld\n");

    std::fs::write(&b, "later\n").unwrap();
    app.wait_until("the background tab's new text", cx, |_, cx| {
        cx.update(|cx| sibling.read(cx).text(cx)).as_deref() == Some("later\n")
    });
    assert_eq!(app.editor_text(cx).as_deref(), Some("xyhello\nworld\n"));
    assert_eq!(app.cursor(cx), (0, 2));
    assert!(!app.struck("a.txt", cx) && app.notices(cx).is_empty());
    app.type_key("ctrl-z", None, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("hello\nworld\n"), "no reload step in the history");
}

// Breaks (bug): after a rename in the app the tab is marked deleted, or the new path is not followed.
#[gpui_kit::test]
fn a_rename_in_the_app_is_followed_and_not_marked(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    std::fs::create_dir(folder.join("src")).unwrap();
    let (old, new) = (folder.join("a.txt"), folder.join("src").join("renamed.txt"));
    let app = opened(cx, &folder);
    app.open_and_read(&old, "hello\nworld\n", cx);

    std::fs::rename(&old, &new).unwrap();
    cx.update(|cx| contract::renames::announce(old.clone(), new.clone(), cx));
    app.wait_until("the new name", cx, |app, cx| app.tabs(cx) == ["renamed.txt"]);
    std::fs::write(&new, "written after the rename\n").unwrap();
    app.wait_for_editor_text("written after the rename\n", cx);
    assert!(!app.struck("renamed.txt", cx));
}

// Breaks (bug, data loss): Save of a deleted file that opened locked writes nothing and lets the tab close.
#[gpui_kit::test]
fn a_locked_file_that_is_deleted_is_never_dropped_in_silence(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (latin, ro) = (folder.join("latin.txt"), folder.join("ro.txt"));
    std::fs::write(&latin, b"ok \xff\n").unwrap();
    std::fs::write(&ro, "kept\n").unwrap();
    std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o444)).unwrap();
    let app = opened(cx, &folder);
    app.open_and_read(&latin, "ok \u{fffd}\n", cx);
    std::fs::remove_file(&latin).unwrap();
    app.wait_for_strike("latin.txt", true, cx);
    app.close_tab("latin.txt", cx);
    app.press_enter(cx);
    app.wait_until("the toast", cx, |app, cx| !app.notices(cx).is_empty());
    assert_eq!(app.notices(cx), [format!("Cannot save {}: it was not read exactly.", below_folder(&latin))]);
    assert_eq!(app.tabs(cx), ["latin.txt"]);
    assert!(!latin.exists());

    if std::fs::metadata("/proc/self").is_ok_and(|me| me.uid() == 0) {
        eprintln!("SKIPPED the read-only row: root may write a 0444 file");
        return;
    }
    app.open_and_read(&ro, "kept\n", cx);
    std::fs::remove_file(&ro).unwrap();
    app.wait_for_strike("ro.txt", true, cx);
    app.close_tab("ro.txt", cx);
    app.press_enter(cx);
    app.wait_until("the tab to close", cx, |app, cx| app.tabs(cx) == ["latin.txt"]);
    assert_eq!(std::fs::read(&ro).unwrap(), b"kept\n");
}

/// An unedited tab whose save failed: its folder was removed, so the text may be nowhere on disk.
fn failed_save(cx: &mut TestAppContext) -> (tempfile::TempDir, PathBuf, Fixture) {
    let (guard, folder) = dir();
    std::fs::create_dir(folder.join("src")).unwrap();
    let path = folder.join("src").join("a.txt");
    std::fs::write(&path, "kept\n").unwrap();
    let app = opened(cx, &folder);
    app.open_and_read(&path, "kept\n", cx);
    std::fs::remove_dir_all(folder.join("src")).unwrap();
    app.wait_for_strike("a.txt", true, cx);
    app.save_and_wait_for_toast(cx);
    std::fs::create_dir(folder.join("src")).unwrap();
    (guard, path, app)
}

// Breaks (bug, data loss): a tab whose save failed counts as unedited and takes another program's text.
#[gpui_kit::test]
fn a_tab_whose_save_failed_keeps_its_text_when_the_file_comes_back_different(cx: &mut TestAppContext) {
    let (_guard, path, app) = failed_save(cx);
    std::fs::write(&path, "theirs\n").unwrap();
    app.wait_for_strike("a.txt", false, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("kept\n"));
    app.wait_for_dot(true, cx);
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the question", cx, |app, cx| app.notices(cx).contains(&changed_title(&path)));
    assert_eq!(std::fs::read(&path).unwrap(), b"theirs\n");
}

// Breaks (bug): the file holds the tab's text again and the tab still says unsaved.
#[gpui_kit::test]
fn a_tab_whose_save_failed_is_clean_again_when_the_file_comes_back_as_it_was(cx: &mut TestAppContext) {
    let (_guard, path, app) = failed_save(cx);
    std::fs::write(&path, "kept\n").unwrap();
    app.wait_for_strike("a.txt", false, cx);
    app.wait_for_dot(false, cx);
    app.close_tab("a.txt", cx);
    app.wait_until("the tab to close without a question", cx, |app, cx| app.tabs(cx).is_empty());
}

impl Fixture {
    pub(super) fn watches(&self, cx: &mut TestAppContext) -> Rc<Watches> {
        let view = self.view(cx);
        cx.update(|cx| view.read(cx).watches())
    }

    pub(super) fn hold(&self, step: Step, cx: &mut TestAppContext) -> Hold {
        cx.update(|cx| Hold::new(step, cx))
    }

    pub(super) fn wait_held(&self, hold: &Hold, count: usize, cx: &mut TestAppContext) {
        self.wait_until("the read to be held", cx, |_, _| hold.arrived() >= count);
    }

    /// Writes `text` and waits for the tab to show it: the reports of a new watch have then passed.
    fn write_and_wait(&self, path: &Path, text: &str, cx: &mut TestAppContext) {
        std::fs::write(path, text).unwrap();
        self.wait_for_editor_text(text, cx);
        cx.run_until_parked();
    }

    pub(super) fn compose(&self, text: &str, cx: &mut TestAppContext) {
        let view = self.view(cx);
        cx.update_window(self.window.into(), |_, window, cx| {
            view.update(cx, |view, cx| view.compose(text, window, cx))
        })
        .unwrap();
        cx.run_until_parked();
    }

    fn wait_for_text_of(&self, view: &Entity<TextView>, text: &str, cx: &mut TestAppContext) {
        self.wait_until("the sibling's new text", cx, |_, cx| {
            cx.update(|cx| view.read(cx).text(cx)).as_deref() == Some(text)
        });
    }

    /// The tab's question, answered with Save; the save is refused and the tab stays.
    fn save_in_the_question_is_refused(&self, name: &'static str, cx: &mut TestAppContext) {
        self.close_tab(name, cx);
        assert!(self.tab_lines(cx).is_some(), "the tab asks");
        self.press_enter(cx);
        self.wait_until("the save's answer", cx, |app, cx| app.tab_lines(cx).is_none());
        assert!(self.tabs(cx).contains(&name.to_string()), "the tab is the only place left that holds the text");
        assert!(!self.notices(cx).is_empty(), "the refusal says why");
    }
}

/// What can take the place of the file at `src/a.txt`.
fn lose(how: &str, folder: &Path) {
    let (src, path) = (folder.join("src"), folder.join("src").join("a.txt"));
    match how {
        "a folder in its place" => {
            std::fs::remove_file(&path).unwrap();
            std::fs::create_dir(&path).unwrap();
        }
        "its folder turned into a file" => {
            std::fs::remove_dir_all(&src).unwrap();
            std::fs::write(&src, "in the way\n").unwrap();
        }
        _ => unreachable!("{how}"),
    }
}

fn one_file_in_src(cx: &mut TestAppContext) -> (tempfile::TempDir, PathBuf, Fixture) {
    let (guard, folder) = dir();
    std::fs::create_dir(folder.join("src")).unwrap();
    std::fs::write(folder.join("src").join("a.txt"), "kept\n").unwrap();
    let app = opened(cx, &folder);
    app.open_and_read(&folder.join("src").join("a.txt"), "kept\n", cx);
    (guard, folder, app)
}

fn is_root() -> bool {
    std::fs::metadata("/proc/self").is_ok_and(|me| me.uid() == 0)
}

// Breaks (bug, data loss): a tab without edits whose file became a folder, or whose folder became a file, answers Ctrl+S
// or Save with success and writes nothing, so it closes and the text is nowhere.
#[gpui_kit::test]
fn a_file_something_else_took_the_place_of_is_never_saved_in_silence(cx: &mut TestAppContext) {
    for how in ["a folder in its place", "its folder turned into a file"] {
        let (_guard, folder, app) = one_file_in_src(cx);
        lose(how, &folder);
        app.wait_for_strike("a.txt", true, cx);
        app.type_key("ctrl-s", None, cx);
        app.wait_until(&format!("a word about Ctrl+S, {how}"), cx, |app, cx| !app.notices(cx).is_empty());
        // Overwrite could never work here.
        assert_eq!(app.drawn_labelled("Overwrite", cx), 0, "{how}: {:?}", app.notices(cx));
        app.save_in_the_question_is_refused("a.txt", cx);
        assert!(app.struck("a.txt", cx), "{how}");
    }
}

// Breaks (bug, data loss): Save in the question of a project switch (or of an update's restart, the same routine) takes
// a text that was never written for saved and lets the window leave it.
#[gpui_kit::test]
fn a_project_switch_does_not_leave_a_text_that_cannot_be_written(cx: &mut TestAppContext) {
    let (_guard, folder, app) = one_file_in_src(cx);
    let (_other, other) = two_files();
    lose("a folder in its place", &folder);
    app.wait_for_strike("a.txt", true, cx);
    cx.update(|cx| app.app.update(cx, |window, cx| window.open_requested(other, cx)));
    app.wait_window_question(cx);
    app.press_enter(cx);
    app.wait_until("the answer", cx, |app, cx| {
        app.window_lines(cx).is_none() && (!app.notices(cx).is_empty() || app.tabs(cx).is_empty())
    });
    assert_eq!(app.folder(cx), Some(folder));
    assert_eq!(app.tabs(cx), ["a.txt"]);
}

// Breaks (bug, data loss): a folder the user may not search says nothing about the file, and the save takes that for
// "it is there": success with nothing written.
#[gpui_kit::test]
fn a_save_behind_a_folder_without_permission_is_not_reported_done(cx: &mut TestAppContext) {
    if is_root() {
        eprintln!("SKIPPED: root searches a 0000 folder");
        return;
    }
    let (_guard, folder, app) = one_file_in_src(cx);
    let src = folder.join("src");
    std::fs::set_permissions(&src, std::fs::Permissions::from_mode(0o000)).unwrap();
    app.type_key("ctrl-s", None, cx);
    let said = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        app.wait_until("a word about Ctrl+S", cx, |app, cx| !app.notices(cx).is_empty());
    }));
    std::fs::set_permissions(&src, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(said.is_ok(), "Ctrl+S said nothing");
    assert_eq!(std::fs::read(src.join("a.txt")).unwrap(), b"kept\n");
}

// Breaks (bug, data loss): a deleted file whose path then holds something the editor cannot read loses its mark, and the
// tab closes without a question.
#[gpui_kit::test]
fn a_gone_file_stays_marked_while_something_unreadable_holds_its_path(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let (a, b) = (folder.join("a.txt"), folder.join("b.txt"));
    let app = opened(cx, &folder);
    app.open_and_read(&b, "second\n", cx);
    let sibling = app.view(cx);
    app.open_and_read(&a, "hello\nworld\n", cx);
    std::fs::remove_file(&a).unwrap();
    app.wait_for_strike("a.txt", true, cx);

    std::fs::write(&a, b"\0\0not a text").unwrap();
    std::fs::write(&b, "later\n").unwrap();
    app.wait_for_text_of(&sibling, "later\n", cx);
    app.frame(cx);
    assert!(app.struck("a.txt", cx));
    app.close_tab("a.txt", cx);
    assert!(app.tab_lines(cx).is_some(), "closing asks");
}

// Breaks (bug, data loss): a locked tab whose save failed answers the next Save with success although the file holds
// another text.
#[gpui_kit::test]
fn a_locked_tab_whose_save_failed_does_not_report_a_save_over_another_text(cx: &mut TestAppContext) {
    if is_root() {
        eprintln!("SKIPPED: root may write a 0444 file");
        return;
    }
    let (_guard, folder) = dir();
    let src = folder.join("src");
    std::fs::create_dir(&src).unwrap();
    let path = src.join("ro.txt");
    let read_only = |text: &str| {
        std::fs::write(&path, text).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
    };
    read_only("kept\n");
    let app = opened(cx, &folder);
    app.open_and_read(&path, "kept\n", cx);
    std::fs::remove_dir_all(&src).unwrap();
    app.wait_for_strike("ro.txt", true, cx);
    app.save_and_wait_for_toast(cx);
    std::fs::create_dir(&src).unwrap();
    read_only("theirs\n");
    app.wait_for_strike("ro.txt", false, cx);

    app.save_in_the_question_is_refused("ro.txt", cx);
    assert_eq!(std::fs::read(&path).unwrap(), b"theirs\n");
}

// Breaks (bug): a dangling link in the file's place takes the text for written, or Save does not write through it.
#[gpui_kit::test]
fn save_writes_through_a_dangling_link_that_took_the_files_place(cx: &mut TestAppContext) {
    let (_guard, folder, app) = one_file_in_src(cx);
    let (path, target) = (folder.join("src").join("a.txt"), folder.join("target.txt"));
    std::fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(&target, &path).unwrap();
    app.wait_for_strike("a.txt", true, cx);
    app.close_tab("a.txt", cx);
    app.press_enter(cx);
    app.wait_until("the tab to close", cx, |app, cx| app.tabs(cx).is_empty());
    assert_eq!(std::fs::read(&target).unwrap(), b"kept\n");
}

// Breaks (bug): a reload puts the other program's text onto what an input method is still composing.
#[gpui_kit::test]
fn a_tab_an_input_method_is_composing_in_is_not_reloaded(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let (a, b) = (folder.join("a.txt"), folder.join("b.txt"));
    let app = opened(cx, &folder);
    app.open_and_read(&b, "second\n", cx);
    let sibling = app.view(cx);
    app.open_and_read(&a, "hello\nworld\n", cx);
    app.compose("ni", cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("nihello\nworld\n"));

    std::fs::write(&a, "theirs\n").unwrap();
    std::fs::write(&b, "later\n").unwrap();
    app.wait_for_text_of(&sibling, "later\n", cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("nihello\nworld\n"));
}

// Breaks (bug): a change made between the read that opens a file and its tab, in a folder already watched, is seen only
// at the next event there.
#[gpui_kit::test]
fn a_change_between_the_read_and_the_tab_is_shown(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let (a, b) = (folder.join("a.txt"), folder.join("b.txt"));
    let app = opened(cx, &folder);
    app.open_and_read(&a, "hello\nworld\n", cx);
    app.write_and_wait(&a, "settled\n", cx);
    let hold = app.hold(Step::Open, cx);
    app.open_file(b.to_str().unwrap(), Opening::Keep, cx);
    app.wait_held(&hold, 1, cx);

    // The batch that carries the write of `b` has passed once `a` shows the later write.
    std::fs::write(&b, "later\n").unwrap();
    std::fs::write(&a, "after\n").unwrap();
    app.wait_for_editor_text("after\n", cx);
    drop(hold);
    app.wait_until("the new tab", cx, |app, cx| app.tabs(cx) == ["a.txt", "b.txt"]);
    app.wait_for_editor_text("later\n", cx);
}

// Breaks (bug, data loss): text typed while the disk was being read is replaced by what was read, or the read blocks
// the window.
#[gpui_kit::test]
fn typing_while_the_disk_is_read_keeps_the_text(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let a = folder.join("a.txt");
    let app = opened(cx, &folder);
    app.open_and_read(&a, "hello\nworld\n", cx);
    app.write_and_wait(&a, "settled\n", cx);
    let hold = app.hold(Step::Look, cx);
    std::fs::write(&a, "theirs\n").unwrap();
    app.wait_held(&hold, 1, cx);

    app.type_key("x", Some("x"), cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("xsettled\n"));
    hold.release_one();
    cx.run_until_parked();
    assert_eq!(app.editor_text(cx).as_deref(), Some("xsettled\n"));
    drop(hold);
    app.save_and_wait_for_toast(cx);
    assert_eq!(app.notices(cx), [changed_title(&a)]);
}

// Breaks (bug): an answer read before a save is applied after it and marks the file just written as deleted.
#[gpui_kit::test]
fn an_answer_read_before_a_save_is_dropped(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let a = folder.join("a.txt");
    let app = opened(cx, &folder);
    app.open_and_read(&a, "hello\nworld\n", cx);
    app.write_and_wait(&a, "settled\n", cx);
    let hold = app.hold(Step::Look, cx);
    std::fs::remove_file(&a).unwrap();
    app.wait_held(&hold, 1, cx);

    app.type_key("ctrl-s", None, cx);
    app.wait_until("the save", cx, |_, _| std::fs::read(&a).ok().as_deref() == Some(b"settled\n"));
    cx.run_until_parked();
    // Only this answer: the look that follows stays held.
    hold.release_one();
    cx.run_until_parked();
    app.frame(cx);
    assert!(!app.struck("a.txt", cx));
}

// Breaks (bug): an answer that arrives while a save is being written is applied, and strikes the tab of the file about
// to be written again.
#[gpui_kit::test]
fn an_answer_that_arrives_during_a_save_is_dropped(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let a = folder.join("a.txt");
    let app = opened(cx, &folder);
    app.open_and_read(&a, "hello\nworld\n", cx);
    app.write_and_wait(&a, "settled\n", cx);
    let (look, write) = (app.hold(Step::Look, cx), app.hold(Step::Write, cx));
    std::fs::remove_file(&a).unwrap();
    app.wait_held(&look, 1, cx);

    app.type_key("ctrl-s", None, cx);
    app.wait_held(&write, 1, cx);
    look.release_one();
    cx.run_until_parked();
    app.frame(cx);
    assert!(!app.struck("a.txt", cx));
}

// Breaks (bug): an answer read for the path the file had before a rename marks the renamed tab as deleted.
#[gpui_kit::test]
fn an_answer_read_before_a_rename_is_dropped(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let (old, new) = (folder.join("a.txt"), folder.join("renamed.txt"));
    let app = opened(cx, &folder);
    app.open_and_read(&old, "hello\nworld\n", cx);
    app.write_and_wait(&old, "settled\n", cx);
    let look = app.hold(Step::Look, cx);
    std::fs::rename(&old, &new).unwrap();
    app.wait_held(&look, 1, cx);

    cx.update(|cx| contract::renames::announce(old.clone(), new.clone(), cx));
    cx.run_until_parked();
    // Only this answer: the look at the new path stays held.
    look.release_one();
    cx.run_until_parked();
    app.frame(cx);
    assert!(!app.struck("renamed.txt", cx));
    assert_eq!(app.tabs(cx), ["renamed.txt"]);
}

// Breaks (bug): the change of a tab with edits says something at once, or a batch that brings nothing new for a
// file reloads it.
#[gpui_kit::test]
fn a_change_shows_nothing_on_a_tab_with_edits_and_an_unchanged_file_is_left_alone(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let (a, b, c) = (folder.join("a.txt"), folder.join("b.txt"), folder.join("old.txt"));
    std::fs::write(&c, "old\n").unwrap();
    let hour_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
    std::fs::File::options().write(true).open(&c).unwrap().set_modified(hour_ago).unwrap();
    let app = opened(cx, &folder);
    app.open_and_read(&b, "second\n", cx);
    let sibling = app.view(cx);
    app.open_and_read(&c, "old\n", cx);
    let old = app.view(cx);
    app.open_and_read(&a, "hello\nworld\n", cx);
    app.type_key("x", Some("x"), cx);
    let drawn = |app: &Fixture, cx: &mut TestAppContext| {
        let strip = app.first_strip(cx);
        let tabs: Vec<_> =
            strip.tabs.iter().map(|tab| format!("{}{:?}{}", tab.label.text, tab.slot, tab.strike)).collect();
        (tabs, app.notices(cx), app.shows("notice-bar", cx))
    };
    let before = drawn(&app, cx);

    std::fs::write(&a, "theirs\n").unwrap();
    std::fs::write(&b, "later\n").unwrap();
    app.wait_for_text_of(&sibling, "later\n", cx);
    app.frame(cx);
    assert_eq!(drawn(&app, cx), before);
    assert_eq!(app.editor_text(cx).as_deref(), Some("xhello\nworld\n"));
    assert_eq!(cx.update(|cx| old.read(cx).text(cx)).as_deref(), Some("old\n"));
}

// Breaks (bug): a save in one window is not seen by the other, or overwrites the edits there.
#[gpui_kit::test]
fn a_save_in_one_window_is_a_change_for_the_other(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let (a, b) = (folder.join("a.txt"), folder.join("b.txt"));
    let first = opened(cx, &folder);
    let second = opened(cx, &folder);
    first.open_and_read(&a, "hello\nworld\n", cx);
    second.open_and_read(&b, "second\n", cx);
    let sibling = second.view(cx);
    second.open_and_read(&a, "hello\nworld\n", cx);

    first.type_key("x", Some("x"), cx);
    first.type_key("ctrl-s", None, cx);
    second.wait_for_editor_text("xhello\nworld\n", cx);
    assert!(!second.shows("notice-bar", cx) && second.notices(cx).is_empty());

    second.type_key("y", Some("y"), cx);
    first.type_key("z", Some("z"), cx);
    first.type_key("ctrl-s", None, cx);
    first.wait_for_dot(false, cx);
    std::fs::write(&b, "later\n").unwrap();
    second.wait_for_text_of(&sibling, "later\n", cx);
    assert_eq!(second.editor_text(cx).as_deref(), Some("yxhello\nworld\n"));
    second.save_and_wait_for_toast(cx);
    assert_eq!(second.notices(cx), [changed_title(&a)]);
    assert_eq!(std::fs::read(&a).unwrap(), b"xzhello\nworld\n");
}

// Breaks (bug): typing after a reload is one undo step with the reload, so one Ctrl+Z takes the user's text and the
// disk's together.
#[gpui_kit::test]
fn typing_after_a_reload_is_undone_before_the_reload(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let path = folder.join("a.txt");
    let app = opened(cx, &folder);
    app.open_and_read(&path, "hello\nworld\n", cx);
    app.write_and_wait(&path, "bye\n", cx);
    app.type_key("x", Some("x"), cx);
    app.type_key("ctrl-z", None, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("bye\n"));
    assert!(!app.first_tab_has_dot(cx));
    app.type_key("ctrl-z", None, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("hello\nworld\n"));
}

impl Fixture {
    /// The selected text, the text's scroll and the height of a line, of the shown tab.
    fn place(&self, cx: &mut TestAppContext) -> (String, f64, f64) {
        let view = self.view(cx);
        let scroll = self.scroll_top(cx);
        cx.update(|cx| {
            let state = view.read(cx).editor_state().expect("drawn");
            let state = state.read(cx);
            let height = f64::from(f32::from(state.line_height().expect("laid out")));
            (state.selected_text().to_string(), scroll, height)
        })
    }
}

// Breaks (bug): after lines are added or removed above, the cursor, the selection or the text on the
// screen stays at its line number and the reading jumps; a change below scrolls.
#[gpui_kit::test]
fn the_cursor_the_selection_and_the_top_line_stay_on_their_text(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = folder.join("log.txt");
    let before = numbered(200);
    std::fs::write(&path, &before).unwrap();
    let app = opened(cx, &folder);
    app.open_and_read(&path, &before, cx);
    for _ in 0..3 {
        app.type_key("pagedown", None, cx);
    }
    for key in ["right", "right", "shift-up", "shift-up"] {
        app.type_key(key, None, cx);
    }
    let (line, column) = app.cursor(cx);
    let (selected, scroll, height) = app.place(cx);
    assert!(scroll < -8. * height && !selected.is_empty(), "{scroll} {selected:?}");

    let added = format!("{}{}", "new\n".repeat(5), before.replace("line 190 ", "LINE 190 "));
    app.write_and_wait(&path, &added, cx);
    assert_eq!(app.cursor(cx), (line + 5, column), "added above");
    assert_eq!(app.place(cx), (selected, scroll - 5. * height, height), "added above");

    // The reader goes on: the next change keeps the new place, not the one of the change before.
    for key in ["pagedown", "shift-up"] {
        app.type_key(key, None, cx);
    }
    let (line, column) = app.cursor(cx);
    let (selected, scroll, height) = app.place(cx);

    let removed = before.replacen("line 0 (\nline 1 (\nline 2 (\n", "", 1);
    app.write_and_wait(&path, &removed, cx);
    assert_eq!(app.cursor(cx), (line - 8, column), "removed above");
    assert_eq!(app.place(cx), (selected.clone(), scroll + 8. * height, height), "removed above");

    let below = removed.replace("line 180 (\n", "");
    app.write_and_wait(&path, &below, cx);
    assert_eq!(app.cursor(cx), (line - 8, column), "removed below");
    assert_eq!(app.place(cx), (selected, scroll + 8. * height, height), "removed below");
}

// Breaks (bug): a tab that is not drawn reads its old scroll at the second change and loses the first one, or does not
// follow at all.
#[gpui_kit::test]
fn a_tab_in_the_background_follows_two_changes(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let (a, b) = (folder.join("a.txt"), folder.join("b.txt"));
    let before = numbered(200);
    std::fs::write(&a, &before).unwrap();
    let app = opened(cx, &folder);
    app.open_and_read(&a, &before, cx);
    let view = app.view(cx);
    for _ in 0..3 {
        app.type_key("pagedown", None, cx);
    }
    let (line, column) = app.cursor(cx);
    let (_, scroll, height) = app.place(cx);
    app.open_and_read(&b, "second\n", cx);

    let once = format!("{}{before}", "new\n".repeat(5));
    std::fs::write(&a, &once).unwrap();
    app.wait_for_text_of(&view, &once, cx);
    let twice = format!("newer\nnewer\n{once}");
    std::fs::write(&a, &twice).unwrap();
    app.wait_for_text_of(&view, &twice, cx);

    app.select_tab("a.txt", cx);
    cx.run_until_parked();
    assert_eq!(app.cursor(cx), (line + 7, column));
    assert_eq!(app.place(cx).1, scroll - 7. * height);
}

// Breaks (bug): a save the system refused, then undone, leaves the dot on a tab that holds what the disk holds, until
// something else changes in the folder.
#[gpui_kit::test]
fn a_refused_save_that_is_undone_leaves_no_dot(cx: &mut TestAppContext) {
    if is_root() {
        eprintln!("SKIPPED a_refused_save_that_is_undone_leaves_no_dot: root ignores permissions");
        return;
    }
    for refused_by in ["the folder", "the file"] {
        let (_guard, folder) = dir();
        let src = folder.join("src");
        std::fs::create_dir(&src).unwrap();
        let (path, sibling) = (src.join("a.txt"), src.join("b.txt"));
        std::fs::write(&path, "kept\n").unwrap();
        std::fs::write(&sibling, "one\n").unwrap();
        let app = opened(cx, &folder);
        // A tab shown again gives its text the keys in an active window only.
        cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
        app.open_and_read(&path, "kept\n", cx);
        app.open_and_read(&sibling, "one\n", cx);
        let (closed, mode) = if refused_by == "the folder" { (&src, 0o555) } else { (&path, 0o444) };
        std::fs::set_permissions(closed, std::fs::Permissions::from_mode(mode)).unwrap();
        // Written after the change of the mode: the folder's earlier reports have passed once the sibling shows it.
        app.write_and_wait(&sibling, "two\n", cx);
        app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
        app.type_key("x", Some("x"), cx);
        app.save_and_wait_for_toast(cx);
        app.type_key("ctrl-z", None, cx);
        app.wait_for_dot(false, cx);
        assert_eq!(app.editor_text(cx).as_deref(), Some("kept\n"), "{refused_by}");
        std::fs::set_permissions(&src, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

// Breaks (bug): a save undone while it is still being refused leaves the dot, until something else changes in the
// folder.
#[gpui_kit::test]
fn a_save_undone_before_it_is_refused_leaves_no_dot(cx: &mut TestAppContext) {
    if is_root() {
        eprintln!("SKIPPED a_save_undone_before_it_is_refused_leaves_no_dot: root ignores permissions");
        return;
    }
    let (_guard, folder) = two_files();
    let path = folder.join("a.txt");
    let app = opened(cx, &folder);
    app.open_and_read(&path, "hello\nworld\n", cx);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
    // Written after the change of the mode, and shown: the folder's report of that has passed.
    let sibling = folder.join("b.txt");
    let kept = std::fs::read_to_string(&sibling).unwrap();
    app.open_and_read(&sibling, &kept, cx);
    app.write_and_wait(&sibling, "two\n", cx);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    let write = app.hold(Step::Write, cx);
    app.type_key("x", Some("x"), cx);
    app.type_key("ctrl-s", None, cx);
    app.wait_held(&write, 1, cx);
    app.type_key("ctrl-z", None, cx);
    // The refusal's own look, which finds the disk holding the text and takes the toast away again.
    let look = app.hold(Step::Look, cx);
    write.release_one();
    app.wait_held(&look, 1, cx);
    app.frame(cx);
    assert!(app.first_tab_has_dot(cx) && !app.notices(cx).is_empty(), "precondition: refused");
    look.release_one();
    app.wait_for_dot(false, cx);
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

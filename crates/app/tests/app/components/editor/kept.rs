//! Edits that are not saved come back after a close or a crash, and an edit is saved by itself. The windows of one test
//! share the app's folder as the user's windows do.

use ::frame::registry::Launch;
use workbench::signed::Answer;

use super::*;
use crate::frame::process_init::window_only;

mod by_itself;

struct AppHome(PathBuf);

impl contract::LaunchFacts for AppHome {
    fn helper(&self, _: &str) -> PathBuf {
        PathBuf::new()
    }

    fn app_home(&self) -> Result<PathBuf, String> {
        Ok(self.0.clone())
    }
}

fn window_at(home: &Path, folder: &Path, cx: &mut TestAppContext) -> Fixture {
    cx.executor().allow_parking();
    let launch = Launch::prepare(TREE_AND_EDITOR, &Choices::all_on(), Arc::new(AppHome(home.to_path_buf()))).unwrap();
    cx.update(|cx| ::frame::test_support::init_prepared(cx, None, &launch));
    window_only(cx, Some(folder))
}

fn kept_texts(home: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(home.join("unsaved")) else { return Vec::new() };
    entries.map(|entry| entry.unwrap().path()).filter(|path| path.extension().unwrap() == "edits").collect()
}

fn wait_kept(app: &Fixture, home: &Path, count: usize, cx: &mut TestAppContext) {
    app.wait_until(&format!("{count} kept texts"), cx, |_, _| kept_texts(home).len() == count);
}

/// The fixture holds the window's content, which a closed window does not.
fn close(app: Fixture, cx: &mut TestAppContext) {
    app.system_close(cx);
    app.wait_closed(cx);
    drop(app);
    cx.run_until_parked();
}

fn second_passes(app: &Fixture, cx: &mut TestAppContext) {
    app.advance(Duration::from_secs(1), cx);
}

fn first_window(home: &Path, folder: &Path, cx: &mut TestAppContext) -> (Fixture, PathBuf) {
    let path = folder.join("a.txt");
    let app = window_at(home, folder, cx);
    app.keep_open(&path, "hello\nworld\n", cx);
    (app, path)
}

/// Another program writes the file while the text has edits: the save by itself is refused, the edits stay kept.
fn refused(app: &Fixture, home: &Path, path: &Path, cx: &mut TestAppContext) {
    std::fs::write(path, "theirs\n").unwrap();
    app.type_key("x", Some("x"), cx);
    second_passes(app, cx);
    app.wait_until("the refusal", cx, |app, cx| !app.notices(cx).is_empty());
    wait_kept(app, home, 1, cx);
}

fn on_disk(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

// Breaks: an edit waits for Ctrl+S, is written while the user still types, or the tab's dot blinks with every word.
#[gpui_kit::test]
fn an_edit_is_saved_once_the_hands_rest(cx: &mut TestAppContext) {
    let ((_guard, folder), (_homes, home)) = (two_files(), dir());
    let (app, path) = first_window(&home, &folder, cx);
    app.type_key("x", Some("x"), cx);
    app.advance(Duration::from_millis(600), cx);
    app.type_key("y", Some("y"), cx);
    app.advance(Duration::from_millis(600), cx);
    assert_eq!(on_disk(&path), "hello\nworld\n", "the hands have not rested for a second");
    assert!(!app.first_tab_has_dot(cx));
    second_passes(&app, cx);
    app.wait_until("the save", cx, |_, _| on_disk(&path) == "xyhello\nworld\n");
    wait_kept(&app, &home, 0, cx);
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Breaks (data loss): a version of the file that the tab has not seen is replaced, the edits go with it, or the refusal
// comes again every second.
#[gpui_kit::test]
fn a_version_not_seen_is_never_replaced_and_the_user_is_told_once(cx: &mut TestAppContext) {
    let ((_guard, folder), (_homes, home)) = (two_files(), dir());
    let (app, path) = first_window(&home, &folder, cx);
    refused(&app, &home, &path, cx);
    app.type_key("y", Some("y"), cx);
    second_passes(&app, cx);
    second_passes(&app, cx);
    assert_eq!(app.notices(cx).len(), 1);
    assert_eq!(on_disk(&path), "theirs\n");
    assert_eq!(app.editor_text(cx).as_deref(), Some("xyhello\nworld\n"));
    assert!(app.first_tab_has_dot(cx), "these edits wait for the user");
}

// Breaks: a close within the second asks, or loses what was typed.
#[gpui_kit::test]
fn a_closed_tab_and_a_closed_window_save_without_a_question(cx: &mut TestAppContext) {
    let ((_guard, folder), (_homes, home)) = (two_files(), dir());
    let path = folder.join("a.txt");
    let app = window_at(&home, &folder, cx);
    app.keep_open(&folder.join("b.txt"), "second\n", cx);
    app.keep_open(&path, "hello\nworld\n", cx);
    app.type_key("x", Some("x"), cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("xhello\nworld\n"));
    app.close_tab("a.txt", cx);
    app.wait_until("the closed tab", cx, |app, cx| {
        app.first_strip(cx).tabs.iter().all(|tab| tab.label.text != "a.txt")
    });
    assert_eq!(on_disk(&path), "xhello\nworld\n");
    app.keep_open(&path, "xhello\nworld\n", cx);
    app.type_key("y", Some("y"), cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("yxhello\nworld\n"));
    close(app, cx);
    assert_eq!(on_disk(&path), "yxhello\nworld\n");
}

// Breaks (data loss): what was typed a second ago is gone after a kill in the middle of its save, or stays kept once it
// is saved.
#[gpui_kit::test]
fn a_killed_app_brings_the_edits_back(cx: &mut TestAppContext) {
    let ((_guard, folder), (_homes, home)) = (two_files(), dir());
    let (killed, path) = first_window(&home, &folder, cx);
    let write = killed.hold(Step::Write, cx);
    killed.type_key("x", Some("x"), cx);
    second_passes(&killed, cx);
    wait_kept(&killed, &home, 1, cx);
    assert_eq!(on_disk(&path), "hello\nworld\n");
    // The disk as a kill at this moment leaves it: the text, and nobody who holds it.
    let (_others, next_home) = dir();
    std::fs::create_dir(next_home.join("unsaved")).unwrap();
    for text in kept_texts(&home) {
        std::fs::copy(&text, next_home.join("unsaved").join(text.file_name().unwrap())).unwrap();
    }
    // The held save stays held, as its window is as good as dead; the new window has a hold of its own.
    let own = killed.hold(Step::Write, cx);
    answer_side(&next_home, &folder, Answer::Accept);
    let app = window_at(&next_home, &folder, cx);
    app.keep_open(&path, "xhello\nworld\n", cx);
    assert_eq!(on_disk(&path), "hello\nworld\n");
    drop(own);
    second_passes(&app, cx);
    app.wait_until("the save", cx, |_, _| on_disk(&path) == "xhello\nworld\n");
    wait_kept(&app, &next_home, 0, cx);
    drop(write);
}

// Breaks (data loss): the window asks about edits that come back, or the next window replaces what another program wrote.
#[gpui_kit::test]
fn a_window_closes_with_refused_edits_and_the_next_one_has_them(cx: &mut TestAppContext) {
    let ((_guard, folder), (_homes, home)) = (two_files(), dir());
    let (app, path) = first_window(&home, &folder, cx);
    refused(&app, &home, &path, cx);
    close(app, cx);
    let next = window_at(&home, &folder, cx);
    next.keep_open(&path, "xhello\nworld\n", cx);
    second_passes(&next, cx);
    next.wait_until("the refusal", cx, |app, cx| !app.notices(cx).is_empty());
    assert_eq!(on_disk(&path), "theirs\n");
    assert!(next.first_tab_has_dot(cx));
}

// Breaks: edits the user gave up come back.
#[gpui_kit::test]
fn dont_save_at_a_tab_forgets_the_edits(cx: &mut TestAppContext) {
    let ((_guard, folder), (_homes, home)) = (two_files(), dir());
    let (app, path) = first_window(&home, &folder, cx);
    refused(&app, &home, &path, cx);
    app.close_tab("a.txt", cx);
    assert!(app.tab_lines(cx).is_some(), "a closed tab does not come back: it asks");
    app.click("close-confirm-discard", cx);
    wait_kept(&app, &home, 0, cx);
    app.keep_open(&path, "theirs\n", cx);
    assert!(!app.first_tab_has_dot(cx));
}

// Breaks (data loss): the window closes without a question although nothing could be saved or kept.
#[gpui_kit::test]
fn a_window_that_cannot_keep_the_edits_asks(cx: &mut TestAppContext) {
    let ((_guard, folder), (_homes, home)) = (two_files(), dir());
    std::fs::write(home.join("unsaved"), "no folder").unwrap();
    let (app, path) = first_window(&home, &folder, cx);
    std::fs::write(&path, "theirs\n").unwrap();
    app.type_key("x", Some("x"), cx);
    app.system_close(cx);
    assert!(app.wait_window_question(cx)[0].contains("a.txt"));
}

// Breaks: after a restart the new window, up before the old one is gone, never gets the edits; or it takes them from
// a window that lives.
#[gpui_kit::test]
fn a_window_gets_the_edits_once_the_one_that_has_them_is_gone(cx: &mut TestAppContext) {
    let ((_guard, folder), (_homes, home)) = (two_files(), dir());
    let (old, path) = first_window(&home, &folder, cx);
    refused(&old, &home, &path, cx);
    let new = window_at(&home, &folder, cx);
    new.keep_open(&path, "theirs\n", cx);
    new.advance(Duration::from_millis(400), cx);
    assert_eq!(new.editor_text(cx).as_deref(), Some("theirs\n"));
    close(old, cx);
    new.wait_until("the edits", cx, |app, cx| {
        app.advance(Duration::from_millis(200), cx);
        app.editor_text(cx).as_deref() == Some("xhello\nworld\n")
    });
}

//! The Editor: a file opens in a tab, is edited and saved through `editor::save`.

mod image;

use std::os::unix::fs::{MetadataExt, PermissionsExt};

use super::*;

use ::frame::test_support::DrawnSlot;
use contract::{Opening, Tone};
use editor_component::test_support::{Hold, Step, TextView, live_documents};
use gpui_kit::{ClipboardItem, Keystroke, SharedString};

mod browsers;
mod bytes;
mod collapse;
mod compare;
mod disk;
mod find;
mod held;
mod highlight;
mod kept;
mod keys;
mod large;
mod large_disk;
mod large_find;
mod large_scroll;
mod large_select;
mod large_select_pointer;
mod large_support;
mod large_view;
mod loading;
mod measure;
mod opening;
mod preview;
mod save;
mod shortcuts;
mod shown;
pub(crate) mod surface;
mod wrap;

/// A test file as a toast names it: the tests' files stand at the top of the open folder or in its `src`.
pub(super) fn below_folder(path: &Path) -> String {
    let name = Path::new(path.file_name().expect("a file"));
    let in_src = path.parent().is_some_and(|parent| parent.ends_with("src"));
    let shown = if in_src { Path::new("src").join(name) } else { name.to_path_buf() };
    shown.display().to_string()
}

pub(super) const TREE_AND_EDITOR: &[contract::Component] = &[file_tree_component::COMPONENT, editor_component::COMPONENT];

impl Fixture {
    /// The text of the active tab's editor, once the window drew it.
    pub(crate) fn editor_text(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.update(|cx| {
            let view = self.app.read(cx).active_view(cx)?.downcast::<TextView>().ok()?;
            view.read(cx).text(cx)
        })
    }

    /// Waits for the open's background read and the first draw of the text.
    pub(crate) fn wait_for_editor_text(&self, expected: &str, cx: &mut TestAppContext) {
        self.wait_until(&format!("the editor to show {expected:?}"), cx, |app, cx| {
            app.editor_text(cx).as_deref() == Some(expected)
        });
    }

    pub(crate) fn type_key(&self, key: &'static str, text: Option<&str>, cx: &mut TestAppContext) {
        let mut keystroke = Keystroke::parse(key).unwrap();
        keystroke.key_char = text.map(str::to_string);
        cx.update_window(self.window.into(), |_, window, cx| {
            window.dispatch_keystroke(keystroke, cx);
        })
        .unwrap();
        cx.run_until_parked();
        self.frame(cx);
    }

    fn first_tab_has_dot(&self, cx: &mut TestAppContext) -> bool {
        matches!(self.first_strip(cx).tabs[0].slot, DrawnSlot::Dot(_))
    }
}

fn opened(cx: &mut TestAppContext, folder: &Path) -> Fixture {
    let app = open_list(cx, TREE_AND_EDITOR, Some(folder));
    app.wait_for_files("listing", cx, |a, cx| !a.tree_names(cx).is_empty());
    app
}

fn two_files() -> (tempfile::TempDir, PathBuf) {
    let (guard, folder) = dir();
    std::fs::write(folder.join("a.txt"), "hello\nworld\n").unwrap();
    std::fs::write(folder.join("b.txt"), "second\n").unwrap();
    (guard, folder)
}

// Breaks (bug): a click on a file opens nothing, shows no text, or a second open of the same path makes a second tab.
#[gpui_kit::test]
fn a_click_on_a_file_opens_one_tab_with_its_text_and_a_second_open_reuses_it(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let app = opened(cx, &folder);
    app.tree_row(app.tree_names(cx).iter().position(|n| n == "a.txt").unwrap(), cx);
    app.wait_for_editor_text("hello\nworld\n", cx);
    assert_eq!(app.tabs(cx), ["a.txt"]);
    assert!(!app.shows("notice-bar", cx), "a file the user can save has no notice");

    app.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    app.open_file(folder.join("b.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("second\n", cx);
    assert_eq!(app.tabs(cx), ["a.txt", "b.txt"]);
    app.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    assert_eq!(app.tabs(cx), ["a.txt", "b.txt"], "the same path is not opened twice");
    assert_eq!(app.active_tab(cx).as_deref(), Some("a.txt"), "the existing tab is activated");
}

// Breaks (bug): an edit leaves the tab clean; Ctrl+S writes nothing (or not through `save`), keeps the mark, or loses the
// file's line endings.
#[gpui_kit::test]
fn an_edit_marks_the_tab_unsaved_and_ctrl_s_writes_the_file_and_clears_the_mark(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("a.txt"), "hello\r\nworld\r\n").unwrap();
    let app = opened(cx, &folder);
    app.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("hello\nworld\n", cx);
    assert!(!app.first_tab_has_dot(cx));
    let inode = std::fs::metadata(folder.join("a.txt")).unwrap().ino();
    app.type_key("ctrl-s", None, cx);
    assert_eq!(std::fs::metadata(folder.join("a.txt")).unwrap().ino(), inode, "a save of an unchanged tab writes nothing");

    app.type_key("x", Some("x"), cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("xhello\nworld\n"), "the typed key reached the editor");
    assert!(app.first_tab_has_dot(cx), "the edited tab shows the unsaved dot");
    assert_eq!(std::fs::read(folder.join("a.txt")).unwrap(), b"hello\r\nworld\r\n", "nothing is written before Ctrl+S");

    // The same length as the saved text, so the content decides.
    app.type_key("backspace", None, cx);
    assert!(!app.first_tab_has_dot(cx), "the typed letter taken back");
    app.type_key("delete", None, cx);
    app.type_key("j", Some("j"), cx);
    assert!(app.first_tab_has_dot(cx), "another letter at the same length");
    app.type_key("backspace", None, cx);
    app.type_key("h", Some("h"), cx);
    assert!(!app.first_tab_has_dot(cx));
    app.type_key("home", None, cx);
    app.type_key("x", Some("x"), cx);

    app.type_key("ctrl-s", None, cx);
    app.wait_until("the file to be saved", cx, |_, _| std::fs::read(folder.join("a.txt")).unwrap() == b"xhello\r\nworld\r\n");
    app.wait_until("the mark to clear", cx, |app, cx| !app.first_tab_has_dot(cx));
}

// Breaks (bug): a failed save loses the mark or posts nothing.
#[gpui_kit::test]
fn a_failed_save_posts_a_toast_and_keeps_the_mark(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::create_dir(folder.join("src")).unwrap();
    std::fs::write(folder.join("src").join("m.rs"), "fn m() {}\n").unwrap();
    let app = opened(cx, &folder);
    app.open_file(folder.join("src").join("m.rs").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("fn m() {}\n", cx);
    std::fs::remove_dir_all(folder.join("src")).unwrap();

    app.type_key("x", Some("x"), cx);
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the toast", cx, |app, cx| !app.notices(cx).is_empty());
    assert!(app.notices(cx)[0].starts_with("Cannot save "), "{:?}", app.notices(cx));
    app.wait_until("the deleted mark", cx, |app, cx| app.first_strip(cx).tabs[0].strike);
}

// Breaks (bug): a file that cannot be opened makes a tab (or none and no word about it), or two toasts.
#[gpui_kit::test]
fn a_file_that_cannot_open_gives_one_toast_and_no_tab(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let app = opened(cx, &folder);
    let gone = folder.join("gone.txt");
    app.open_file(gone.to_str().unwrap(), Opening::Keep, cx);
    app.wait_until("the toast", cx, |app, cx| !app.notices(cx).is_empty());
    assert_eq!(app.notices(cx), [format!("Cannot open {}: it no longer exists.", below_folder(&gone))]);
    assert!(app.tabs(cx).is_empty());
}

// Breaks (bug): a file that cannot be saved takes typing, shows no lock and no reason, or Ctrl+S writes over it (the
// replacement characters over the original bytes, or a new file in place of a read-only one).
#[gpui_kit::test]
fn a_file_that_cannot_be_saved_opens_locked_and_stays_as_it_is(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("latin.txt"), b"ok \xff\n").unwrap();
    std::fs::write(folder.join("ro.txt"), "kept\n").unwrap();
    std::fs::set_permissions(folder.join("ro.txt"), std::fs::Permissions::from_mode(0o444)).unwrap();
    let app = opened(cx, &folder);
    let mut cases = vec![("latin.txt", "ok \u{fffd}\n", &b"ok \xff\n"[..])];
    if std::fs::metadata("/proc/self").is_ok_and(|me| me.uid() == 0) {
        eprintln!("SKIPPED the read-only row: root may write a 0444 file");
    } else {
        cases.push(("ro.txt", "kept\n", b"kept\n"));
    }
    for (tab, (name, shown, bytes)) in cases.into_iter().enumerate() {
        let path = folder.join(name);
        let inode = std::fs::metadata(&path).unwrap().ino();
        app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
        app.wait_for_editor_text(shown, cx);
        assert!(app.first_strip(cx).tabs[tab].lock.is_some(), "{name} has the lock mark");
        assert!(app.shows("notice-bar", cx), "{name} says why");

        app.type_key("x", Some("x"), cx);
        app.type_key("backspace", None, cx);
        app.type_key("ctrl-s", None, cx);
        assert_eq!(app.editor_text(cx).as_deref(), Some(shown), "{name} takes no typing");
        assert!(app.notices(cx).is_empty(), "a refused key says nothing: {:?}", app.notices(cx));
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(std::fs::metadata(&path).unwrap().ino(), inode, "{name} is not replaced");
    }
}

// Breaks (bug, data loss): the x of an edited file's tab drops the text without a question, Cancel does not keep
// it, or Save closes the tab without writing.
#[gpui_kit::test]
fn the_x_of_an_edited_file_asks_and_save_writes_it_before_the_tab_goes(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let app = opened(cx, &folder);
    app.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("hello\nworld\n", cx);
    app.type_key("x", Some("x"), cx);

    app.close_tab("a.txt", cx);
    assert_eq!(
        app.tab_lines(cx).expect("the tab asks"),
        ["Save changes to a.txt?", "Your changes are lost if you don't save them.", "Save", "Don't Save", "Cancel"]
    );
    assert_eq!(app.tab_focus(cx).as_deref(), Some("Save"));
    app.keys("escape", cx);
    assert_eq!((app.tab_lines(cx), app.tabs(cx)), (None, vec!["a.txt".to_string()]));
    assert_eq!(std::fs::read(folder.join("a.txt")).unwrap(), b"hello\nworld\n");

    app.close_tab("a.txt", cx);
    app.press_enter(cx);
    app.wait_until("the tab to close", cx, |app, cx| app.tabs(cx).is_empty());
    assert_eq!(std::fs::read(folder.join("a.txt")).unwrap(), b"xhello\nworld\n");
}

// Breaks (bug): after another project opens in the window, the path of a file seen before activates whatever tab has
// got its old number, instead of opening the file.
#[gpui_kit::test]
fn a_file_seen_before_a_project_switch_opens_again_and_activates_no_other_tab(cx: &mut TestAppContext) {
    let (_first, folder) = two_files();
    let (_second, other) = two_files();
    let (_outside, outside) = dir();
    std::fs::write(outside.join("o.txt"), "outside\n").unwrap();
    let app = opened(cx, &folder);
    app.open_file(outside.join("o.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("outside\n", cx);

    cx.update(|cx| app.app.update(cx, |window, cx| window.open_checked(other.clone(), ::frame::test_support::Origin::ByUser, cx)));
    app.frame(cx);
    app.open_file(other.join("b.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("second\n", cx);
    app.open_file(outside.join("o.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("outside\n", cx);
    assert_eq!(app.tabs(cx), ["b.txt", "o.txt"]);
}

#[gpui_kit::test]
fn the_editor_uses_the_app_palette_instead_of_the_kits_own_editor_theme(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.txt"), "a\n").unwrap();
    let _app = opened(cx, dir.path());
    cx.update(|cx| {
        let style = &gpui_kit::component::ActiveTheme::theme(cx).highlight_theme.style;
        assert_eq!(style.editor_background, Some(gpui_kit::rgb(theme::BG_MAIN).into()));
        assert_eq!(style.editor_foreground, Some(gpui_kit::rgb(theme::EDITOR_FG).into()));
        assert_eq!(style.editor_line_number, None);
        assert_eq!(style.editor_active_line_number, None);
        assert_eq!(style.editor_invisible, None);
    });
}

// Breaks (bug): Shift+Delete cuts to the clipboard instead of deleting forward, over what the user copied.
#[gpui_kit::test]
fn shift_delete_deletes_forward_and_leaves_the_clipboard(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let app = opened(cx, &folder);
    app.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("hello\nworld\n", cx);
    cx.write_to_clipboard(ClipboardItem::new_string("kept".into()));
    app.type_key("shift-delete", None, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("ello\nworld\n"));
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("kept"));
}

/// A CRLF file with a byte-order mark, open with one typed letter, then written by another program.
fn conflict(cx: &mut TestAppContext) -> (tempfile::TempDir, PathBuf, Fixture) {
    let (guard, folder) = dir();
    std::fs::create_dir(folder.join("src")).unwrap();
    let path = folder.join("src").join("a.txt");
    std::fs::write(&path, b"\xef\xbb\xbfone\r\ntwo\r\n").unwrap();
    // With the terminal, as the app starts: the toast lies over it.
    let components: &[contract::Component] =
        &[file_tree_component::COMPONENT, editor_component::COMPONENT, terminal_component::COMPONENT];
    let app = open_list(cx, components, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| !a.tree_names(cx).is_empty());
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("one\ntwo\n", cx);
    app.type_key("x", Some("x"), cx);
    std::fs::write(&path, "theirs, and longer\n").unwrap();
    (guard, path, app)
}

fn changed_title(path: &Path) -> String {
    format!("Cannot save {}: it changed on disk.", below_folder(path))
}

impl Fixture {
    pub(super) fn save_and_wait_for_toast(&self, cx: &mut TestAppContext) {
        self.type_key("ctrl-s", None, cx);
        self.wait_until("the toast", cx, |app, cx| !app.notices(cx).is_empty());
    }

    fn overwrite(&self, cx: &mut TestAppContext) {
        let toast = self.shown_notices(cx).into_iter().find(|n| n.actions.iter().any(|action| action == "Overwrite")).expect("the toast asks");
        self.click(SharedString::from(format!("toast-action-{}-Overwrite", toast.id)), cx);
    }
}

// Breaks (bug, data loss): Ctrl+S writes over another program's change, or leaves no way out; a second Ctrl+S
// stacks a toast; the x drops the edits; Overwrite loses the mark or the line endings, takes the focus from the text,
// or the next save asks again.
#[gpui_kit::test]
fn a_save_of_a_file_changed_on_disk_asks_and_overwrite_writes_the_text_as_the_file_was(cx: &mut TestAppContext) {
    let (_guard, path, app) = conflict(cx);
    // Focus listeners run in an active window only.
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.save_and_wait_for_toast(cx);
    let shown = app.shown_notices(cx);
    assert_eq!(
        (shown[0].title.as_str(), shown[0].tone, shown[0].actions.clone()),
        (changed_title(&path).as_str(), Tone::Warning, vec!["Compare".to_string(), "Overwrite".to_string()])
    );
    assert_eq!(
        app.drawn(cx)[0].detail.text,
        "Compare your version with the disk's, or overwrite the disk's version."
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"theirs, and longer\n", "nothing is overwritten");
    assert!(app.first_tab_has_dot(cx));
    app.type_key("ctrl-s", None, cx);
    assert_eq!(app.notices(cx), [changed_title(&path)], "one toast");

    app.click(("toast-close", shown[0].id as usize), cx);
    assert!(app.notices(cx).is_empty() && app.first_tab_has_dot(cx), "closing keeps the edits");
    assert_eq!(std::fs::read(&path).unwrap(), b"theirs, and longer\n");

    app.type_key("ctrl-s", None, cx);
    app.wait_until("the toast again", cx, |app, cx| app.notices(cx) == [changed_title(&path)]);
    app.overwrite(cx);
    app.wait_until("the mark to clear", cx, |app, cx| !app.first_tab_has_dot(cx));
    assert_eq!(std::fs::read(&path).unwrap(), b"\xef\xbb\xbfxone\r\ntwo\r\n");
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));

    app.type_key("y", Some("y"), cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("xyone\ntwo\n"), "the focus stayed in the text");
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the next save", cx, |app, cx| !app.first_tab_has_dot(cx));
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Breaks (bug, data loss): Enter or Space answers the toast while the user types (only a click overwrites).
#[gpui_kit::test]
fn enter_and_space_go_to_the_text_and_never_to_the_toast(cx: &mut TestAppContext) {
    let (_guard, path, app) = conflict(cx);
    app.save_and_wait_for_toast(cx);
    app.type_key("enter", None, cx);
    app.type_key("space", Some(" "), cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("x\n one\ntwo\n"));
    assert_eq!(app.notices(cx), [changed_title(&path)]);
    assert_eq!(std::fs::read(&path).unwrap(), b"theirs, and longer\n");
}

// Breaks (data loss): two open files of one name give one question between them, whose Overwrite writes the file the
// user is not looking at, or leave one that outlives its answer.
#[gpui_kit::test]
fn two_open_files_of_one_name_each_keep_their_own_question(cx: &mut TestAppContext) {
    for (first, second) in [("src/a.txt", "tests/a.txt"), ("src/a.txt", "a.txt")] {
        let (_guard, folder) = dir();
        for name in [first, second] {
            std::fs::create_dir_all(folder.join(name).parent().unwrap()).unwrap();
            std::fs::write(folder.join(name), "one\n").unwrap();
        }
        let app = opened(cx, &folder);
        let titles = [first, second].map(|name| format!("Cannot save {name}: it changed on disk."));
        for (at, name) in [first, second].into_iter().enumerate() {
            app.open_file(folder.join(name).to_str().unwrap(), Opening::Keep, cx);
            app.wait_for_editor_text("one\n", cx);
            app.type_key("x", Some("x"), cx);
            std::fs::write(folder.join(name), "theirs, and longer\n").unwrap();
            app.type_key("ctrl-s", None, cx);
            app.wait_until("its toast", cx, |app, cx| app.notices(cx) == titles[..=at]);
        }
        app.open_file(folder.join(first).to_str().unwrap(), Opening::Keep, cx);
        app.type_key("ctrl-s", None, cx);
        app.wait_until("still one toast a file", cx, |app, cx| app.notices(cx) == titles);
        app.open_file(folder.join(second).to_str().unwrap(), Opening::Keep, cx);
        let asked = app.shown_notices(cx).into_iter().find(|notice| notice.title == titles[0]).expect("the first's toast");
        app.click(SharedString::from(format!("toast-action-{}-Overwrite", asked.id)), cx);
        app.wait_until("the first file written", cx, |_, _| {
            std::fs::read_to_string(folder.join(first)).is_ok_and(|text| text == "xone\n")
        });
        assert_eq!(std::fs::read_to_string(folder.join(second)).unwrap(), "theirs, and longer\n", "{second}");
        app.wait_until("only the second's question", cx, |app, cx| app.notices(cx) == titles[1..]);
    }
}

// Breaks (bug): a failed Overwrite drops the question or the edits.
#[gpui_kit::test]
fn a_failed_overwrite_keeps_the_edits_and_the_question(cx: &mut TestAppContext) {
    let (_guard, path, app) = conflict(cx);
    app.save_and_wait_for_toast(cx);
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    app.overwrite(cx);
    app.wait_until("the failure", cx, |app, cx| app.notices(cx).len() == 2);
    let folder_gone = "Cannot save src/a.txt: its folder is gone.".to_string();
    assert_eq!(app.notices(cx), [changed_title(&path), folder_gone.clone()]);
    app.wait_until("the deleted mark", cx, |app, cx| app.first_strip(cx).tabs[0].strike);

    std::fs::create_dir(path.parent().unwrap()).unwrap();
    app.overwrite(cx);
    let expected: &[u8] = b"\xef\xbb\xbfxone\r\ntwo\r\n";
    app.wait_until("the file", cx, |app, cx| {
        std::fs::read(&path).ok().as_deref() == Some(expected) && !app.first_strip(cx).tabs[0].strike
    });
    assert!(app.notices(cx).is_empty(), "the save that worked answers the failure: {:?}", app.notices(cx));
}

// Breaks (bug): the toast stays after a save that needs no answer any more (the other program's change was taken back).
#[gpui_kit::test]
fn a_later_save_that_succeeds_closes_the_toast(cx: &mut TestAppContext) {
    let (_guard, path, app) = conflict(cx);
    app.save_and_wait_for_toast(cx);
    // Writing the old bytes back would still count as a change (another time stamp); a deleted file is written again.
    std::fs::remove_file(&path).unwrap();
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the toast to go", cx, |app, cx| app.notices(cx).is_empty() && !app.first_tab_has_dot(cx));
}

// Breaks (bug): Save in the tab's question writes over the other change or closes the tab; the toast outlives its tab.
#[gpui_kit::test]
fn save_in_the_question_keeps_a_changed_file_and_the_toast_goes_with_the_tab(cx: &mut TestAppContext) {
    let (_guard, path, app) = conflict(cx);
    app.close_tab("a.txt", cx);
    app.press_enter(cx);
    app.wait_until("the toast", cx, |app, cx| !app.notices(cx).is_empty());
    assert_eq!(app.notices(cx), [changed_title(&path)]);
    assert_eq!(app.tabs(cx), ["a.txt"]);
    assert_eq!(std::fs::read(&path).unwrap(), b"theirs, and longer\n");

    app.close_tab("a.txt", cx);
    app.click("close-confirm-discard", cx);
    app.wait_until("the toast to go", cx, |app, cx| app.notices(cx).is_empty());
    assert!(!app.tabs(cx).contains(&"a.txt".to_string()));
}

// Breaks (bug, data loss): a deleted or moved file cannot be written back, with edits or without; a save that fails
// for a tab without edits leaves it looking saved, so it closes without a question.
#[gpui_kit::test]
fn ctrl_s_writes_a_deleted_file_again_and_keeps_the_text_of_one_whose_folder_is_gone(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::create_dir(folder.join("src")).unwrap();
    let path = folder.join("src").join("a.txt");
    std::fs::write(&path, "kept\r\n").unwrap();
    let app = opened(cx, &folder);
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("kept\n", cx);

    std::fs::remove_file(&path).unwrap();
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the file without edits", cx, |_, _| std::fs::read(&path).ok().as_deref() == Some(b"kept\r\n"));

    std::fs::rename(&path, folder.join("moved.txt")).unwrap();
    app.type_key("x", Some("x"), cx);
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the file with edits", cx, |_, _| std::fs::read(&path).ok().as_deref() == Some(b"xkept\r\n"));
    app.wait_until("the mark to clear", cx, |app, cx| !app.first_tab_has_dot(cx));
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));

    std::fs::remove_dir_all(folder.join("src")).unwrap();
    app.save_and_wait_for_toast(cx);
    assert_eq!(app.notices(cx), ["Cannot save src/a.txt: its folder is gone."]);
    app.wait_until("the deleted mark", cx, |app, cx| app.first_strip(cx).tabs[0].strike);

    app.type_key("y", Some("y"), cx);
    app.type_key("backspace", None, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("xkept\n"), "the text is the last saved one again");
    app.close_tab("a.txt", cx);
    assert_eq!(app.tabs(cx), ["a.txt"], "closing asks first");
    app.press_key("escape", cx);

    std::fs::create_dir(folder.join("src")).unwrap();
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the file and the marks to clear", cx, |app, cx| {
        std::fs::read(&path).ok().as_deref() == Some(b"xkept\r\n")
            && !app.first_strip(cx).tabs[0].strike
            && !app.first_tab_has_dot(cx)
    });
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

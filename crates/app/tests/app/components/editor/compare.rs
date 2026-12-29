//! Compare, offered beside Overwrite when a save finds the file changed.

use std::fs::File;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ::frame::test_support::{LocalTime, ProjectsSetup, civil_time};
use contract::Saved;
use editor_component::test_support::{DrawnCompare, Hold, Step};
use gpui_kit::component::diff::{DiffFile, DiffSide};
use gpui_kit::{Entity, Hsla, px};
use workbench::project_text::CivilTime;

use super::*;

mod look;

/// Thursday 10 December 2026, 14:30 UTC.
const NOW: u64 = 1_796_913_000;
/// The same day at 09:41.
const CHANGED: u64 = NOW - (4 * 3600 + 49 * 60);

struct Utc;

impl LocalTime for Utc {
    fn civil(&self, unix_seconds: u64) -> CivilTime {
        civil_time(i64::try_from(unix_seconds).unwrap(), 0)
    }
}

fn set_changed(path: &Path, unix_seconds: u64) {
    let time: SystemTime = UNIX_EPOCH + Duration::from_secs(unix_seconds);
    File::options().write(true).open(path).unwrap().set_modified(time).unwrap();
}

/// Another program's write, with the modification time the header is to say.
fn write_at(path: &Path, text: &str, unix_seconds: u64) {
    std::fs::write(path, text).unwrap();
    set_changed(path, unix_seconds);
}

fn colored(rgba: u32) -> Hsla {
    gpui_kit::rgba(rgba).into()
}

impl Fixture {
    pub(super) fn compared(&self, cx: &mut TestAppContext) -> Option<DrawnCompare> {
        cx.update(|cx| {
            let view = self.app.read(cx).active_view(cx)?.downcast::<TextView>().ok()?;
            view.read(cx).compared(cx)
        })
    }

    pub(super) fn press_compare(&self, cx: &mut TestAppContext) {
        let toast = self.shown_notices(cx).into_iter().find(|n| n.actions.iter().any(|a| a == "Compare"));
        let toast = toast.expect("the toast offers Compare");
        self.click(SharedString::from(format!("toast-action-{}-Compare", toast.id)), cx);
    }

    pub(super) fn compare(&self, cx: &mut TestAppContext) -> DrawnCompare {
        self.press_compare(cx);
        self.wait_until("the compare view", cx, |app, cx| app.compared(cx).is_some());
        self.compared(cx).unwrap()
    }

    fn wait_for_compare(&self, what: &str, cx: &mut TestAppContext, done: impl Fn(&DrawnCompare) -> bool) {
        self.wait_until(what, cx, |app, cx| app.compared(cx).is_some_and(|shown| done(&shown)));
    }

    pub(super) fn wait_to_leave_compare(&self, cx: &mut TestAppContext) {
        self.wait_until("the text again", cx, |app, cx| app.compared(cx).is_none());
    }
}

/// `conflict` with the clock at `NOW` and the other program's write at 09:41, its toast shown.
fn asked(cx: &mut TestAppContext) -> (tempfile::TempDir, PathBuf, Fixture) {
    asked_in(cx, (1280., 800.), CHANGED)
}

fn asked_in(cx: &mut TestAppContext, size: (f32, f32), changed: u64) -> (tempfile::TempDir, PathBuf, Fixture) {
    asked_about(cx, size, changed, "\u{feff}one\r\ntwo\r\n", "theirs, and longer\n")
}

/// `ours` opened and edited with an x at its start, then `theirs` written by another program and the save refused.
fn asked_about(
    cx: &mut TestAppContext,
    (width, height): (f32, f32),
    changed: u64,
    ours: &str,
    theirs: &str,
) -> (tempfile::TempDir, PathBuf, Fixture) {
    let (guard, folder) = dir();
    let path = folder.join("a.txt");
    std::fs::write(&path, ours).unwrap();
    let mut projects = ProjectsSetup::none();
    projects.clock = Arc::new(|| NOW);
    projects.time = Arc::new(Utc);
    let app = open_set_up(
        cx,
        gpui_kit::size(gpui_kit::px(width), gpui_kit::px(height)),
        TREE_AND_EDITOR,
        &Choices::all_on(),
        projects,
        Some(&folder),
    );
    app.wait_for_files("listing", cx, |a, cx| !a.tree_names(cx).is_empty());
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    let text = ours.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    app.wait_for_editor_text(&text, cx);
    app.type_key("x", Some("x"), cx);
    write_at(&path, theirs, changed);
    app.save_and_wait_for_toast(cx);
    (guard, path, app)
}

const MINE: &[u8] = b"\xef\xbb\xbfxone\r\ntwo\r\n";

// Breaks (bug): the sides swapped, a header without the disk's time, the kit's colours in place of ours, the question
// still asked beside the view, or the edited tab losing its dot.
#[gpui_kit::test]
fn compare_shows_the_disk_at_the_left_the_edits_at_the_right_and_when_the_disk_changed(cx: &mut TestAppContext) {
    let (_guard, path, app) = asked(cx);
    let shown = app.compare(cx);
    assert_eq!(shown.header, ("On disk (changed 09:41)".to_string(), "Your edits".to_string()));
    assert!(shown.split);
    assert_eq!((shown.deletions, shown.additions), (1, 2));
    let (removed, inserted) = (colored(theme::DIFF_REMOVED), colored(theme::DIFF_INSERTED));
    assert_eq!(shown.marked, [(DiffSide::Original, 1, 1, removed), (DiffSide::Modified, 1, 2, inserted)]);
    assert!(app.shows("notice-bar", cx) && app.shows("compare-overwrite", cx) && app.shows("compare-back", cx));
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
    assert!(app.first_tab_has_dot(cx));
    assert_eq!(app.tabs(cx), ["a.txt"]);
    assert_eq!(std::fs::read(&path).unwrap(), b"theirs, and longer\n");
}

// Breaks (bug): the disk's version read on the UI thread, so nothing is drawn or answered while the disk is slow.
#[gpui_kit::test]
fn the_text_stays_while_the_disks_version_is_read(cx: &mut TestAppContext) {
    let (_guard, _path, app) = asked(cx);
    // Compare activates the tab; the focus listener that hands the keys to the text runs in an active window only.
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    let hold = cx.update(|cx| Hold::new(Step::Look, cx));
    app.press_compare(cx);
    app.wait_until("the read", cx, |_, _| hold.arrived() > 0);
    app.frame(cx);
    assert_eq!(app.compared(cx), None);
    app.type_key("y", Some("y"), cx);
    app.type_key("enter", None, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("xy\none\ntwo\n"));
    drop(hold);
    app.wait_for_compare("the line typed meanwhile", cx, |shown| shown.additions == 3);
    app.click("compare-overwrite", cx);
    app.wait_to_leave_compare(cx);
    assert_eq!(std::fs::read(&_path).unwrap(), b"\xef\xbb\xbfxy\r\none\r\ntwo\r\n");
}

// Breaks (bug, data loss): Overwrite writes text that reached the tab while the view was open and is not in it.
#[gpui_kit::test]
fn overwrite_writes_no_text_the_open_view_has_not_shown(cx: &mut TestAppContext) {
    let (_guard, path, app) = asked(cx);
    app.compare(cx);
    let view: Entity<TextView> = cx.update(|cx| app.app.read(cx).active_view(cx)).unwrap().downcast().unwrap();
    // An input method's unfinished composition changes the text with no event.
    cx.update_window(app.window.into(), |_, window, cx| view.update(cx, |view, cx| view.compose("z\n", window, cx)))
        .unwrap();
    app.click("compare-overwrite", cx);
    app.wait_for_compare("the composed line", cx, |shown| shown.additions == 3);
    assert_eq!(std::fs::read(&path).unwrap(), b"theirs, and longer\n");
}

// Breaks (bug): the view takes typing, undo or paste into the hidden text, or Ctrl+S in it writes over the disk.
#[gpui_kit::test]
fn the_compare_view_changes_nothing(cx: &mut TestAppContext) {
    let (_guard, path, app) = asked(cx);
    app.compare(cx);
    cx.update(|cx| cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("pasted".into())));
    for (key, text) in [("y", Some("y")), ("enter", None), ("backspace", None), ("ctrl-z", None), ("ctrl-v", None)] {
        app.type_key(key, text, cx);
    }
    assert_eq!(app.editor_text(cx).as_deref(), Some("xone\ntwo\n"));
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the question again", cx, |app, cx| !app.notices(cx).is_empty());
    assert_eq!(app.notices(cx), [changed_title(&path)]);
    assert!(app.compared(cx).is_some());
    assert_eq!(std::fs::read(&path).unwrap(), b"theirs, and longer\n");
    assert!(app.shown_notices(cx)[0].actions.is_empty(), "the view's own buttons answer: {:?}", app.shown_notices(cx));

    app.click("compare-back", cx);
    app.wait_to_leave_compare(cx);
    app.save_and_wait_for_toast(cx);
    assert_eq!(app.shown_notices(cx)[0].actions, ["Compare", "Overwrite"], "without the view the toast asks again");
}

// Breaks (bug): an agent shows a line of the file and closes the view the user reads, so the next keys edit the text.
#[gpui_kit::test]
fn a_preview_at_a_line_leaves_the_compare_view(cx: &mut TestAppContext) {
    let (_guard, path, app) = asked(cx);
    app.compare(cx);
    app.reveal(&path, (2, 1), Opening::Preview, cx);
    assert!(app.compared(cx).is_some());
    app.type_key("y", Some("y"), cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("xone\ntwo\n"));
    app.reveal(&path, (2, 1), Opening::Reveal, cx);
    app.wait_to_leave_compare(cx);
}

// Breaks (bug): Overwrite from the view writes nothing, loses the line endings, leaves the view open or the dot, or
// leaves the keys outside the text.
#[gpui_kit::test]
fn overwrite_in_the_compare_view_writes_the_edits_and_returns_to_the_text(cx: &mut TestAppContext) {
    let (_guard, path, app) = asked(cx);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.compare(cx);
    app.click("compare-overwrite", cx);
    app.wait_to_leave_compare(cx);
    assert_eq!(std::fs::read(&path).unwrap(), MINE);
    assert!(!app.first_tab_has_dot(cx) && app.notices(cx).is_empty(), "{:?}", app.notices(cx));
    app.type_key("y", Some("y"), cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("xyone\ntwo\n"));
}

// Breaks (bug, data loss): Overwrite replaces a version of the disk's file that the view does not show yet.
#[gpui_kit::test]
fn overwrite_in_the_compare_view_replaces_no_version_it_has_not_shown(cx: &mut TestAppContext) {
    let (_guard, path, app) = asked(cx);
    app.compare(cx);
    let hold = cx.update(|cx| Hold::new(Step::Look, cx));
    write_at(&path, "newer\nand\nunseen\n", CHANGED + 60);
    app.click("compare-overwrite", cx);
    app.wait_until("the refusal", cx, |app, cx| !app.notices(cx).is_empty());
    assert_eq!(app.notices(cx), [format!("Cannot save {}: it changed on disk again.", below_folder(&path))]);
    assert!(app.shown_notices(cx)[0].actions.is_empty());
    assert_eq!(std::fs::read(&path).unwrap(), b"newer\nand\nunseen\n");
    drop(hold);
    app.wait_for_compare("the newer text", cx, |shown| shown.deletions == 3);

    app.click("compare-overwrite", cx);
    app.wait_to_leave_compare(cx);
    assert_eq!(std::fs::read(&path).unwrap(), MINE);
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Breaks (bug): Back to Editing loses the cursor, the scroll or the edits, forgets the conflict, or a second Compare
// shows what the first one read.
#[gpui_kit::test]
fn back_to_editing_keeps_the_place_in_the_text_and_the_conflict(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = folder.join("a.txt");
    let before: String = (0..200).map(|line| format!("line {line}\n")).collect();
    std::fs::write(&path, &before).unwrap();
    let app = opened(cx, &folder);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text(&before, cx);
    for _ in 0..3 {
        app.type_key("pagedown", None, cx);
    }
    app.type_key("x", Some("x"), cx);
    let view: Entity<TextView> = cx.update(|cx| app.app.read(cx).active_view(cx)).unwrap().downcast().unwrap();
    let place = |cx: &mut TestAppContext| cx.update(|cx| (view.read(cx).cursor(cx), view.read(cx).scroll_top(cx)));
    let at = place(cx);
    std::fs::write(&path, "theirs\n").unwrap();
    app.save_and_wait_for_toast(cx);
    app.compare(cx);

    app.click("compare-back", cx);
    app.wait_to_leave_compare(cx);
    app.frame(cx);
    assert_eq!(place(cx), at);
    assert!(app.first_tab_has_dot(cx) && app.notices(cx).is_empty());
    app.type_key("y", Some("y"), cx);
    assert!(app.editor_text(cx).unwrap().contains("xy"), "the keys are back in the text");

    std::fs::write(&path, "theirs\nagain\n").unwrap();
    app.save_and_wait_for_toast(cx);
    assert_eq!(app.notices(cx), [changed_title(&path)]);
    assert_eq!(app.compare(cx).deletions, 2);
}

// Breaks (bug): an open view goes stale, so Overwrite would replace another version than the one on screen; the old
// runs stay coloured on the new lines; a fold opened before the change stays open.
#[gpui_kit::test]
fn an_open_compare_view_follows_the_disk(cx: &mut TestAppContext) {
    let ours: Vec<String> = (1..=40).map(|line| format!("line {line}\n")).collect();
    let changed = |at: usize, words: &str| {
        let mut theirs = ours.clone();
        theirs[at - 1] = words.into();
        theirs.concat()
    };
    let (_guard, path, app) =
        asked_about(cx, (1280., 1000.), CHANGED, &ours.concat(), &changed(40, "the last line, changed\n"));
    app.compare(cx);
    let marked = |lines: [usize; 2]| {
        let (removed, inserted) = (colored(theme::DIFF_REMOVED), colored(theme::DIFF_INSERTED));
        let side = move |side, color| lines.map(|line| (side, line, line, color));
        [side(DiffSide::Original, removed), side(DiffSide::Modified, inserted)].concat()
    };
    assert_eq!(app.compared(cx).unwrap().marked, marked([1, 40]));
    let folded = |lines: usize| format!("Expand {lines} unchanged lines");
    let open_the_fold = |cx: &mut TestAppContext| {
        app.frame(cx);
        app.click(("expand", 4_usize), cx);
        app.frame(cx);
        assert!(!app.painted(cx).contains(&folded(32)), "the fold is open");
    };

    open_the_fold(cx);
    write_at(&path, &changed(40, "the last line, changed again\n"), CHANGED + 120);
    app.wait_for_compare("the newer time", cx, |shown| shown.header.0 == "On disk (changed 09:43)");
    app.frame(cx);
    assert!(app.painted(cx).contains(&folded(32)), "folded again: {:?}", app.painted(cx));

    open_the_fold(cx);
    write_at(&path, &changed(20, "another line, changed\n"), CHANGED + 240);
    app.wait_for_compare("the newer lines", cx, |shown| shown.header.0 == "On disk (changed 09:45)");
    app.frame(cx);
    assert_eq!(app.compared(cx).unwrap().marked, marked([1, 20]));
    let painted = app.painted(cx);
    assert!(painted.contains(&folded(12)) && painted.contains(&folded(17)), "{painted:?}");
    assert!(app.first_tab_has_dot(cx) && app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Breaks (bug): a view of two equal texts stays, or the tab stays unsaved although the disk holds its text.
#[gpui_kit::test]
fn a_compare_view_ends_when_the_disk_comes_to_hold_the_edits(cx: &mut TestAppContext) {
    let (_guard, path, app) = asked(cx);
    app.compare(cx);
    std::fs::write(&path, MINE).unwrap();
    app.wait_to_leave_compare(cx);
    assert!(!app.first_tab_has_dot(cx) && app.notices(cx).is_empty(), "{:?}", app.notices(cx));
    assert_eq!(app.editor_text(cx).as_deref(), Some("xone\ntwo\n"));
}

// Breaks (bug): a view whose left side is a file that is gone, offering to overwrite it without saying so.
#[gpui_kit::test]
fn a_compare_view_ends_when_the_file_is_deleted(cx: &mut TestAppContext) {
    let (_guard, path, app) = asked(cx);
    app.compare(cx);
    std::fs::remove_file(&path).unwrap();
    app.wait_to_leave_compare(cx);
    assert!(app.first_strip(cx).tabs[0].strike && app.shows("notice-bar", cx));
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the file", cx, |_, _| std::fs::read(&path).ok().as_deref() == Some(MINE));
}

// Breaks (bug): a disk's version that cannot be read gives an empty left side, the words of a failed open, or drops
// the question.
#[gpui_kit::test]
fn a_compare_that_cannot_read_the_disk_says_so_and_keeps_the_question(cx: &mut TestAppContext) {
    let (_guard, path, app) = asked(cx);
    let failed = |reason: &str| format!("Cannot compare {}: {reason}.", below_folder(&path));
    let mode = |mode: u32| std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
    if std::fs::metadata("/proc/self").is_ok_and(|me| me.uid() == 0) {
        eprintln!("SKIPPED the permission row of a_compare_that_cannot_read: root reads any file");
    } else {
        mode(0o000);
        app.press_compare(cx);
        app.wait_until("both toasts", cx, |app, cx| app.notices(cx).len() == 2);
        mode(0o644);
        assert_eq!(app.notices(cx), [failed("permission denied"), changed_title(&path)]);
        assert_eq!(
            app.drawn(cx)[0].detail.text,
            "Your edits are kept in the tab. Check the file's permissions, then choose Compare again."
        );
        assert_eq!(app.compared(cx), None);
    }

    std::fs::remove_file(&path).unwrap();
    app.press_compare(cx);
    app.wait_until("the toast", cx, |app, cx| app.notices(cx).contains(&failed("it no longer exists")));
    app.wait_until("the deleted mark", cx, |app, cx| app.first_strip(cx).tabs[0].strike);
    assert!(app.notices(cx).contains(&changed_title(&path)));
    assert!(app.notices(cx).iter().all(|title| !title.starts_with("Cannot open")), "{:?}", app.notices(cx));
    let drawn = app.drawn(cx);
    assert!(
        drawn.iter().any(|toast| toast.detail.text == "Your edits are kept in the tab. Save writes the file again.")
    );
    assert_eq!(app.compared(cx), None);
    assert!(!path.exists(), "nothing is written");
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the save and its toasts to go", cx, |app, cx| {
        std::fs::read(&path).ok().as_deref() == Some(MINE) && app.notices(cx).is_empty()
    });
}

// Breaks (bug): a disk's version that grew over what the editor opens is read into the view, or gives no word.
#[gpui_kit::test]
fn a_compare_of_a_disk_version_too_large_to_open_says_so(cx: &mut TestAppContext) {
    let (_guard, path, app) = asked(cx);
    std::fs::write(&path, "\n".repeat(2_000_001)).unwrap();
    app.press_compare(cx);
    let title = format!("Cannot compare {}: ", below_folder(&path));
    app.wait_until("the toast", cx, |app, cx| app.notices(cx).iter().any(|notice| notice.starts_with(&title)));
    assert_eq!(app.compared(cx), None);
    assert!(app.notices(cx).contains(&changed_title(&path)), "the question stays: {:?}", app.notices(cx));
}

// Breaks (bug): Compare asked by a preview tab shows nothing, or the next preview takes the tab with its edits.
#[gpui_kit::test]
fn compare_from_a_preview_tab_keeps_the_tab(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let (a, b) = (folder.join("a.txt"), folder.join("b.txt"));
    let app = opened(cx, &folder);
    app.open_file(a.to_str().unwrap(), Opening::Preview, cx);
    app.wait_for_editor_text("hello\nworld\n", cx);
    let view: Entity<TextView> = cx.update(|cx| app.app.read(cx).active_view(cx)).unwrap().downcast().unwrap();
    // Not typed: a key keeps a preview tab by itself, and Compare would meet a kept one.
    cx.update_window(app.window.into(), |_, window, cx| view.update(cx, |view, cx| view.insert("x", window, cx)))
        .unwrap();
    std::fs::write(&a, "theirs\n").unwrap();
    // Not Ctrl+S: the keys are still in the tree.
    view.update(cx, |view, cx| view.ask_save(cx)).detach();
    app.wait_until("the toast", cx, |app, cx| !app.notices(cx).is_empty());

    app.compare(cx);
    app.open_file(b.to_str().unwrap(), Opening::Preview, cx);
    app.wait_for_editor_text("second\n", cx);
    let mut tabs = app.tabs(cx);
    tabs.sort();
    assert_eq!(tabs, ["a.txt", "b.txt"]);
}

impl Fixture {
    /// The texts of the last frame's text components and the names of its controls.
    pub(crate) fn painted(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.update_window(self.window.into(), |_, window, _| {
            let texts = gpui_kit::base::test_support::texts(window);
            let controls = gpui_kit::base::test_support::snapshots(window);
            let names = controls.iter().filter_map(|control| control.label().map(str::to_string));
            texts.iter().map(|text| text.text().to_string()).chain(names).collect()
        })
        .unwrap()
    }

    /// The first of the controls that has the keys.
    fn focused_of(&self, ids: [&'static str; 2], cx: &mut TestAppContext) -> Option<&'static str> {
        cx.update_window(self.window.into(), |_, window, _| {
            let focused = |id: &&str| {
                let found = gpui_kit::base::test_support::find_all(window, &[], &SharedString::from(*id).into());
                found.iter().any(|control| control.focused() == Some(true))
            };
            ids.into_iter().find(focused)
        })
        .unwrap()
    }
}

// Breaks (bug): the disk's version or the patch is made on the UI thread.
#[gpui_kit::test]
fn the_disks_version_and_the_patch_are_made_in_the_background(cx: &mut TestAppContext) {
    let (_guard, _path, app) = asked(cx);
    let (read, patch) = cx.update(|cx| (Hold::new(Step::DiskRead, cx), Hold::new(Step::Patch, cx)));
    app.press_compare(cx);
    app.wait_until("the read", cx, |_, _| read.arrived() > 0);
    read.release_one();
    app.wait_until("the patch", cx, |_, _| patch.arrived() > 0);
    patch.release_one();
    app.wait_until("the compare view", cx, |app, cx| app.compared(cx).is_some());
    assert!(!read.ran_on_ui_thread() && !patch.ran_on_ui_thread());
}

// Breaks (bug): a third button that drops the edits for the disk's text.
#[gpui_kit::test]
fn the_compare_view_offers_no_way_to_drop_the_edits(cx: &mut TestAppContext) {
    let (_guard, _path, app) = asked(cx);
    app.compare(cx);
    let painted = app.painted(cx);
    assert!(painted.iter().any(|text| text == "Overwrite") && painted.iter().any(|text| text == "Back to Editing"));
    assert!(!painted.iter().any(|text| text.contains("Use the Disk")), "{painted:?}");
}

// Breaks (bug): a click on Overwrite while a save is being written does nothing and says nothing.
#[gpui_kit::test]
fn overwrite_in_the_view_during_a_save_is_done_after_it(cx: &mut TestAppContext) {
    let (_guard, path, app) = asked(cx);
    app.compare(cx);
    let write = cx.update(|cx| Hold::new(Step::Write, cx));
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the write", cx, |_, _| write.arrived() > 0);
    app.click("compare-overwrite", cx);
    drop(write);
    app.wait_until("the file", cx, |_, _| std::fs::read(&path).ok().as_deref() == Some(MINE));
    app.wait_to_leave_compare(cx);
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Breaks (bug): a question asked while the view was being read stays beside it, with an Overwrite of any version.
#[gpui_kit::test]
fn a_question_asked_while_compare_is_read_goes_when_the_view_shows(cx: &mut TestAppContext) {
    let (_guard, _path, app) = asked(cx);
    let read = cx.update(|cx| Hold::new(Step::Look, cx));
    app.press_compare(cx);
    app.wait_until("the read", cx, |_, _| read.arrived() > 0);
    app.type_key("ctrl-s", None, cx);
    app.wait_until("the question", cx, |app, cx| !app.notices(cx).is_empty());
    drop(read);
    app.wait_until("the compare view", cx, |app, cx| app.compared(cx).is_some());
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Breaks (bug): nothing shows that the view is coming, or a quick one flashes a bar.
#[gpui_kit::test]
fn a_compare_that_takes_long_shows_the_loading_bar(cx: &mut TestAppContext) {
    let (_guard, _path, app) = asked(cx);
    let read = cx.update(|cx| Hold::new(Step::Look, cx));
    app.press_compare(cx);
    app.wait_until("the read", cx, |_, _| read.arrived() > 0);
    app.frame(cx);
    assert!(!app.shows("compare-loading", cx), "not at once");
    let text = app.cursor_and_area(cx).expect("the text").1;
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    app.frame(cx);
    let (left, top, width, _) = app.panel_rect(app.panels(cx)[0].id, cx);
    let bar = app.bounds_of("compare-loading", cx);
    assert_eq!((bar.left(), bar.top(), bar.size.width), (px(left), px(top + 35.), px(width)), "under the strip");
    assert_eq!(app.cursor_and_area(cx).expect("the text").1, text, "the bar moves no text");
    drop(read);
    app.wait_until("the compare view", cx, |app, cx| app.compared(cx).is_some());
    assert!(!app.shows("compare-loading", cx));
}

// Breaks (bug): the arrows and PageDown do nothing in the view until it is clicked.
#[gpui_kit::test]
fn the_compare_view_scrolls_by_the_keys_without_a_click(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = folder.join("a.txt");
    let before: String = (0..300).map(|line| format!("line {line}\n")).collect();
    std::fs::write(&path, &before).unwrap();
    let app = opened(cx, &folder);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text(&before, cx);
    app.type_key("x", Some("x"), cx);
    std::fs::write(&path, "theirs\n").unwrap();
    app.save_and_wait_for_toast(cx);
    let top = app.compare(cx).top;
    app.type_key("pagedown", None, cx);
    assert!(app.compared(cx).unwrap().top > top, "PageDown");
    let top = app.compared(cx).unwrap().top;
    app.type_key("down", None, cx);
    app.type_key("down", None, cx);
    assert!(app.compared(cx).unwrap().top > top, "Down");
}

// Breaks (bug): the view's buttons drop out of the tab order, or the focus is taken back from them, so Overwrite has no
// keys; PageUp or Up does not scroll back.
#[gpui_kit::test]
fn the_compare_view_is_left_by_the_keys_alone(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let path = folder.join("a.txt");
    let before: String = (0..300).map(|line| format!("line {line}\n")).collect();
    std::fs::write(&path, &before).unwrap();
    let app = opened(cx, &folder);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text(&before, cx);
    app.type_key("x", Some("x"), cx);
    let theirs: String = (0..300).map(|line| format!("theirs {line}\n")).collect();
    std::fs::write(&path, theirs).unwrap();
    app.save_and_wait_for_toast(cx);

    let top = app.compare(cx).top;
    app.type_key("pagedown", None, cx);
    let paged = app.compared(cx).unwrap().top;
    assert!(paged > top, "PageDown");
    app.type_key("pageup", None, cx);
    assert_eq!(app.compared(cx).unwrap().top, top, "PageUp");
    app.type_key("pagedown", None, cx);
    app.type_key("up", None, cx);
    app.type_key("up", None, cx);
    assert!(app.compared(cx).unwrap().top < paged, "Up");

    app.type_key("shift-tab", None, cx);
    assert_eq!(app.focused_of(["compare-back", "compare-overwrite"], cx), Some("compare-back"));
    app.type_key("shift-tab", None, cx);
    assert_eq!(app.focused_of(["compare-back", "compare-overwrite"], cx), Some("compare-overwrite"));
    // A button is pressed when the key comes up.
    app.press_enter(cx);
    app.wait_to_leave_compare(cx);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), format!("x{before}"));
}

/// The longest line Compare draws.
const LONGEST: usize = 64 * 1024;

impl Fixture {
    /// The view is not there, the toast says why, and the question and the edits stay.
    fn wait_for_the_long_line_refusal(&self, path: &Path, cx: &mut TestAppContext) {
        let refused = format!("Cannot compare {}: it has a line longer than 64 KB.", below_folder(path));
        self.wait_until("the refusal", cx, |app, cx| app.notices(cx).len() == 2 && app.compared(cx).is_none());
        assert_eq!(self.notices(cx), [refused, changed_title(path)]);
        assert_eq!(self.drawn(cx)[0].detail.text, "Your edits are kept in the tab.");
        assert_eq!(self.shown_notices(cx)[1].actions, ["Compare", "Overwrite"]);
        assert!(self.first_tab_has_dot(cx));
    }
}

// Breaks (bug): a line of the disk's version long enough to hold the window is drawn, one at the limit is refused, or
// the refusal leaves no way to overwrite.
#[gpui_kit::test]
fn compare_refuses_a_disk_version_with_a_line_too_long_to_draw(cx: &mut TestAppContext) {
    for (bytes, refused) in [(LONGEST, false), (LONGEST + 1, true)] {
        let (_guard, path, app) = asked_about(cx, (1280., 800.), CHANGED, "ours\n", &"t".repeat(bytes));
        if !refused {
            app.compare(cx);
            continue;
        }
        app.press_compare(cx);
        app.wait_for_the_long_line_refusal(&path, cx);
        app.overwrite(cx);
        app.wait_until("the file", cx, |_, _| std::fs::read(&path).ok().as_deref() == Some(b"xours\n"));
    }
}

// Breaks (bug): only the disk's version is measured, so a line the user made too long is drawn.
#[gpui_kit::test]
fn compare_refuses_edits_with_a_line_too_long_to_draw(cx: &mut TestAppContext) {
    // The typed x takes the line over the limit.
    let (_guard, path, app) = asked_about(cx, (1280., 800.), CHANGED, &"o".repeat(LONGEST), "theirs\n");
    app.press_compare(cx);
    app.wait_for_the_long_line_refusal(&path, cx);
}

// Breaks (bug): an open view follows the disk to a version that holds the window.
#[gpui_kit::test]
fn an_open_compare_view_ends_when_the_disk_gets_a_line_too_long_to_draw(cx: &mut TestAppContext) {
    let (_guard, path, app) = asked(cx);
    app.compare(cx);
    write_at(&path, &"t".repeat(LONGEST + 1), CHANGED + 120);
    app.wait_for_the_long_line_refusal(&path, cx);
}

// Breaks (bug): another component's request for a place in the file is answered behind the compare view.
#[gpui_kit::test]
fn a_reveal_leaves_the_compare_view_for_the_place(cx: &mut TestAppContext) {
    let (_guard, path, app) = asked(cx);
    app.compare(cx);
    app.reveal(&path, (2, 2), Opening::Keep, cx);
    app.wait_to_leave_compare(cx);
    let view: Entity<TextView> = cx.update(|cx| app.app.read(cx).active_view(cx)).unwrap().downcast().unwrap();
    app.wait_until("the cursor", cx, |_, cx| cx.update(|cx| view.read(cx).cursor(cx)) == Some((1, 1)));
}

// Breaks (bug): two large texts with little in common hold the look at the disk, and the tab stops following it.
#[test]
fn a_patch_of_texts_with_little_in_common_gives_up_matching_and_keeps_them_whole() {
    let side = |name: &str| -> String {
        (0..30_000).map(|line| if line == 15_000 { "shared\n".into() } else { format!("{name} {line}\n") }).collect()
    };
    // No time at all, so that a fast machine cannot finish the matching.
    let patch = ::editor::compare::patch_within(&side("disk"), &side("edit"), "a.txt", Duration::ZERO);
    let files = DiffFile::parse(&patch.text).unwrap();
    assert_eq!((files[0].deletions(), files[0].additions()), (30_000, 30_000), "the shared line was not waited for");
}

/// Two edited files and one clean one, the edited two written by another program.
fn two_conflicts(cx: &mut TestAppContext) -> (tempfile::TempDir, PathBuf, Fixture) {
    let (guard, folder) = two_files();
    std::fs::write(folder.join("c.txt"), "third\n").unwrap();
    let app = opened(cx, &folder);
    for (name, text) in [("a.txt", "hello\nworld\n"), ("b.txt", "second\n")] {
        app.open_file(folder.join(name).to_str().unwrap(), Opening::Keep, cx);
        app.wait_for_editor_text(text, cx);
        app.type_key("x", Some("x"), cx);
        std::fs::write(folder.join(name), "theirs\n").unwrap();
        app.type_key("ctrl-s", None, cx);
        let title = changed_title(&folder.join(name));
        app.wait_until("its toast", cx, |app, cx| app.notices(cx).contains(&title));
    }
    (guard, folder, app)
}

// Breaks (bug): one toast for two files, or a background tab's Compare that compares the tab on screen.
#[gpui_kit::test]
fn each_file_asks_for_itself_and_compare_activates_its_tab(cx: &mut TestAppContext) {
    let (_guard, folder, app) = two_conflicts(cx);
    let titles = [changed_title(&folder.join("a.txt")), changed_title(&folder.join("b.txt"))];
    assert_eq!(app.notices(cx), titles);
    assert_eq!(app.active_tab(cx).as_deref(), Some("b.txt"));
    app.press_compare(cx);
    app.wait_until("the other tab's view", cx, |app, cx| {
        app.active_tab(cx).as_deref() == Some("a.txt") && app.compared(cx).is_some()
    });
    assert_eq!(app.notices(cx), titles[1..]);
}

// Breaks (bug): Save All writes over another program's change, or stops at the refused file.
#[gpui_kit::test]
fn save_all_writes_the_others_and_nothing_over_a_changed_file(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    std::fs::write(folder.join("c.txt"), "third\n").unwrap();
    let app = opened(cx, &folder);
    for (name, text) in [("a.txt", "hello\nworld\n"), ("b.txt", "second\n"), ("c.txt", "third\n")] {
        app.open_file(folder.join(name).to_str().unwrap(), Opening::Keep, cx);
        app.wait_for_editor_text(text, cx);
        if name != "a.txt" {
            app.type_key("x", Some("x"), cx);
        }
    }
    std::fs::write(folder.join("c.txt"), "theirs\n").unwrap();
    let restart = app.window_restart(cx);
    let all = cx.update_window(app.window.into(), |_, _, cx| restart.save_all(cx)).unwrap();
    assert_eq!(app.outcome(all, cx), Saved::Refused);
    let read = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
    assert_eq!(
        (read("a.txt"), read("b.txt"), read("c.txt")),
        ("hello\nworld\n".into(), "xsecond\n".into(), "theirs\n".into())
    );
    assert_eq!(app.notices(cx), [changed_title(&folder.join("c.txt"))]);
}

// Breaks (bug): a patch the kit cannot read, or one that loses a final newline, a `\r` or a changed line.
#[test]
fn the_patch_is_one_the_kit_reads_with_every_changed_line() {
    let long = "a".repeat(100_000);
    let longer = format!("{long}b\n");
    let cases: &[(&str, &str, usize, usize)] = &[
        ("a\nb\n", "a\nb\n", 0, 0),
        ("", "", 0, 0),
        ("a\nc\n", "a\nb\nc\n", 0, 1),
        ("a\nb\nc\n", "a\nc\n", 1, 0),
        ("a\nb\nc\n", "a\nB\nc\n", 1, 1),
        ("a\nb\nc\n", "A\nb\nC\n", 2, 2),
        ("a\nb\n", "a\nb", 1, 1),
        ("a\nb", "a\nb\n", 1, 1),
        ("", "a\n", 0, 1),
        ("one\ntwo\n", "red\nblue\n", 2, 2),
        ("a\n", "", 1, 0),
        ("a\r\nb\n", "a\nb\n", 1, 1),
        ("-- a\n++ b\n@@ c\n", "-- a\n++ B\n@@ c\n", 1, 1),
        (&long, &longer, 1, 1),
    ];
    for &(disk, edits, removed, added) in cases {
        let patch = ::editor::compare::patch(disk, edits, "a \"b\"\t.rs");
        let files = DiffFile::parse(&patch.text).unwrap_or_else(|e| panic!("{disk:?} {edits:?}: {}", e.message()));
        assert_eq!(files.len(), 1, "{disk:?} {edits:?}");
        assert_eq!((files[0].deletions(), files[0].additions()), (removed, added), "{disk:?} {edits:?}");
        let lines = |runs: &[std::ops::Range<usize>]| runs.iter().map(ExactSizeIterator::len).sum::<usize>();
        assert_eq!((lines(&patch.removed), lines(&patch.inserted)), (removed, added), "{disk:?} {edits:?}");
    }
}

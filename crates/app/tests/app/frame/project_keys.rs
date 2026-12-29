//! A project's `.side/keys` and a running window: when its keys act, and what the window does with a file that changes
//! under it.

use std::fs;

use ::frame::test_support::Origin;
use gpui_kit::Action as _;
use workbench::shortcuts::{Level, System};
use workbench::signed::Answer;

use super::process_init::{init_on_once_at, window_with};
use super::arrived_question::write_side;
use super::projects_support::setup;
use super::shortcuts::changes::{change, given};
use super::shortcuts::{InTree, InWindow, TEXTS, WITH_PROBE, bound};
use super::*;

const HEAD: &str = "# simple-ide: keyboard shortcuts\nformat = 1\n";
const DEFAULTS: [&str; 2] = ["f7", "f8"];
const USE: &str = "Use These Settings";
const STAY: &str = "Stay on Defaults";
const CANNOT_READ: &str = "Cannot read the keyboard shortcuts";
const CANNOT_SAVE: &str = "Cannot save the keyboard shortcuts";
const GONE: &str = "Settings of project are gone: .side/keys was deleted.";
const RESTORED: &str = "Settings of project were restored: .side/keys was deleted.";

/// One user's folder, and the projects a test makes beside it.
pub(super) struct Disk {
    pub(super) home: tempfile::TempDir,
    _guard: tempfile::TempDir,
    root: PathBuf,
}

impl Disk {
    pub(super) fn new() -> Self {
        let (guard, root) = dir();
        Self { home: tempfile::tempdir().unwrap(), _guard: guard, root }
    }

    pub(super) fn state(&self) -> PathBuf {
        self.home.path().join(".simple-ide")
    }

    pub(super) fn project(&self, name: &str) -> PathBuf {
        let folder = self.root.join(name);
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("a.txt"), "one").unwrap();
        folder
    }

    /// A project whose keys this installation knows.
    pub(super) fn known(&self, name: &str, lines: &str) -> PathBuf {
        let folder = self.project(name);
        write_keys(&folder, lines);
        accept(self.home.path(), &folder);
        folder
    }

    pub(super) fn write_global(&self, lines: &str) {
        fs::create_dir_all(self.state()).unwrap();
        fs::write(self.state().join("keys"), format!("{HEAD}{lines}")).unwrap();
    }

    pub(super) fn start(&self, cx: &mut TestAppContext) -> tempfile::TempDir {
        init_on_once_at(cx, WITH_PROBE, self.home.path(), System::Linux)
    }

    pub(super) fn window(&self, folder: &Path, cx: &mut TestAppContext) -> Fixture {
        let app = window_with(cx, Some(folder), setup(&self.state(), Origin::ByUser));
        app.settle_layout(cx);
        app
    }
}

pub(super) fn write_keys(folder: &Path, lines: &str) -> PathBuf {
    write_side(folder, "keys", &format!("{HEAD}{lines}"))
}

pub(super) fn lines(folder: &Path) -> Vec<String> {
    let text = fs::read_to_string(folder.join(".side/keys")).unwrap();
    text.lines().skip(HEAD.lines().count()).map(str::to_string).collect()
}

pub(super) fn keys_of(action: &str, cx: &mut TestAppContext) -> Vec<String> {
    bound(&[action], cx).into_iter().map(|(_, key, _)| key).collect()
}

pub(super) fn in_window(cx: &mut TestAppContext) -> Vec<String> {
    keys_of(InWindow.name(), cx)
}

pub(super) fn activate(app: &Fixture, cx: &mut TestAppContext) {
    gpui_kit::VisualTestContext::from_window(app.window.into(), cx).deactivate_window();
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.settle_layout(cx);
}

pub(super) fn buttons(app: &Fixture, cx: &mut TestAppContext) -> Vec<String> {
    let lines = app.arrived_lines(cx).expect("a question");
    let labels = ["Restore Settings", USE, STAY];
    lines.into_iter().filter(|line| labels.contains(&line.as_str())).collect()
}

pub(super) fn open_in_place(app: &Fixture, folder: &Path, cx: &mut TestAppContext) {
    cx.update(|cx| app.app.update(cx, |app, cx| app.open_checked(folder.to_path_buf(), Origin::ByUser, cx)));
}

// Break (bug): the file is read before the check, or an accepted key waits for the next opening.
#[gpui_kit::test]
fn a_projects_keys_act_from_the_opening_once_they_are_known(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let known = disk.known("known", "linux.probe-window = f9\n");
    let _home = disk.start(cx);

    let app = disk.window(&known, cx);
    assert_eq!(in_window(cx), ["f9"]);
    assert_eq!(app.arrived_lines(cx), None);
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Break (bug): keys that came with a clone act before the user answered, or an accepted one waits.
#[gpui_kit::test]
fn a_clones_keys_act_at_once_when_accepted(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let clone = disk.project("clone");
    write_keys(&clone, "linux.probe-window = f9\n");
    let _home = disk.start(cx);
    let app = disk.window(&clone, cx);
    assert_eq!(in_window(cx), DEFAULTS);

    app.press_button("arrived-use", cx);
    assert_eq!(in_window(cx), ["f9"]);
}

// Break (bug): refused keys act all the same.
#[gpui_kit::test]
fn a_clones_refused_keys_leave_the_global_ones(cx: &mut TestAppContext) {
    let disk = Disk::new();
    disk.write_global("linux.probe-window = f6\n");
    let clone = disk.project("clone");
    write_keys(&clone, "linux.probe-window = f9\n");
    let _home = disk.start(cx);
    let app = disk.window(&clone, cx);
    assert_eq!(in_window(cx), ["f6"]);

    app.press_button("arrived-stay", cx);
    assert_eq!(in_window(cx), ["f6"]);
}

// Break (bug): one project's key is used in another, also by a read that the change of folder overtook.
#[gpui_kit::test]
fn another_folder_drops_the_first_ones_keys_at_once(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let first = disk.known("first", "linux.probe-window = f9\n");
    let second = disk.project("second");
    let _home = disk.start(cx);
    let app = disk.window(&first, cx);
    assert_eq!(in_window(cx), ["f9"]);

    gpui_kit::VisualTestContext::from_window(app.window.into(), cx).deactivate_window();
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    open_in_place(&app, &second, cx);
    assert_eq!(in_window(cx), DEFAULTS, "at once");
    app.settle_layout(cx);
    assert_eq!(in_window(cx), DEFAULTS, "after the late read");
}

// Break (bug): a folder that is gone leaves its keys behind.
#[gpui_kit::test]
fn a_folder_that_is_gone_has_no_keys(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let folder = disk.known("project", "linux.probe-window = f9\n");
    let _home = disk.start(cx);
    let app = disk.window(&folder, cx);
    app.wait_for_files("listing", cx, |app, cx| app.has_tree(cx));
    assert_eq!(in_window(cx), ["f9"]);

    fs::rename(&folder, disk.root.join("moved")).unwrap();
    app.wait_for_files("gone", cx, |app, cx| app.is_gone(cx));
    assert_eq!(in_window(cx), DEFAULTS);
}

// Break (bug): a global key is lost under a project's, or two rows keep one key.
#[gpui_kit::test]
fn a_projects_keys_lie_over_the_global_ones(cx: &mut TestAppContext) {
    let disk = Disk::new();
    disk.write_global("linux.close-tab = f9\nlinux.next-tab = f10\nlinux.previous-tab = f12\n");
    let global = fs::read(disk.state().join("keys")).unwrap();
    let folder = disk.known("project", "linux.close-tab = f11\nlinux.next-tab = f12\n");
    let _home = disk.start(cx);
    let _app = disk.window(&folder, cx);

    assert_eq!(keys_of("window::CloseTab", cx), ["f11"]);
    assert_eq!(keys_of("window::NextTab", cx), ["f12"]);
    assert_eq!(keys_of("window::PreviousTab", cx), Vec::<String>::new());
    assert_eq!(fs::read(disk.state().join("keys")).unwrap(), global);
}

// Break (bug): looking at a project makes its `.side`, so `git status` is dirtied.
#[gpui_kit::test]
fn looking_makes_no_keys_file(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let folder = disk.project("project");
    let _home = disk.start(cx);
    let app = disk.window(&folder, cx);
    activate(&app, cx);
    cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();

    assert!(!folder.join(".side/keys").exists());
}

/// A window whose project's keys were then changed outside and found by an activation.
fn pulled(disk: &Disk, cx: &mut TestAppContext) -> (PathBuf, Fixture) {
    disk.write_global("linux.probe-window = f6\n");
    let folder = disk.known("project", "linux.probe-window = f9\nmacos.probe-window = f11\n");
    let app = disk.window(&folder, cx);
    write_keys(&folder, "linux.probe-window = f10\n");
    activate(&app, cx);

    assert_eq!(buttons(&app, cx), ["Restore Settings", USE, STAY]);
    assert_eq!(in_window(cx), ["f9"], "the keys in force stay until the answer");
    (folder, app)
}

// Break (bug): a pull is not seen, or the accepted keys wait for the next opening.
#[gpui_kit::test]
fn pulled_keys_that_are_used_act_at_once(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let (folder, app) = pulled(&disk, cx);

    app.press_button("arrived-use", cx);
    assert_eq!(in_window(cx), ["f10"]);
    assert_eq!(lines(&folder), ["linux.probe-window = f10"]);
}

// Break (bug): the refused keys act, or the ones that were in force stay.
#[gpui_kit::test]
fn pulled_keys_that_are_refused_leave_the_global_ones(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let (folder, app) = pulled(&disk, cx);

    app.press_button("arrived-stay", cx);
    assert_eq!(in_window(cx), ["f6"]);
    assert_eq!(lines(&folder), ["linux.probe-window = f10"]);
}

// Break (bug): Restore loses the other systems' lines, or leaves the pulled file.
#[gpui_kit::test]
fn restore_writes_the_keys_the_window_holds(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let (folder, app) = pulled(&disk, cx);

    app.press_button("arrived-restore", cx);
    assert_eq!(lines(&folder), ["linux.probe-window = f9", "macos.probe-window = f11"]);
    assert_eq!(in_window(cx), ["f9"]);
    activate(&app, cx);
    assert_eq!(app.arrived_lines(cx), None, "the written file is known");
}

fn shown(app: &Fixture, cx: &mut TestAppContext) -> Vec<(String, String)> {
    let details = cx.update(|cx| app.app.read(cx).notice_details());
    app.notices(cx).into_iter().zip(details).collect()
}

fn dismiss_all(app: &Fixture, cx: &mut TestAppContext) {
    let shown = cx.update(|cx| app.app.read(cx).shown_notices());
    cx.update(|cx| app.app.update(cx, |app, cx| shown.iter().for_each(|notice| app.dismiss_notice(notice.id, cx))));
}

pub(super) fn change_project(
    app: &Fixture,
    row: &str,
    key: &str,
    cx: &mut TestAppContext,
) -> Vec<workbench::shortcuts::Edit> {
    let undo = change(Level::Project, given(row, key), cx);
    app.settle_layout(cx);
    undo
}

fn press_restore_on_the_toast(app: &Fixture, cx: &mut TestAppContext) {
    let id = cx.update(|cx| app.app.read(cx).shown_notices())[0].id;
    app.click(gpui_kit::SharedString::from(format!("toast-action-{id}-Restore Settings")), cx);
    app.settle_layout(cx);
}

// Break (bug): a refused line is applied in part, the file is written over, or each activation tells again.
#[gpui_kit::test]
fn a_projects_file_that_cannot_be_used_is_told_once_and_left(cx: &mut TestAppContext) {
    let disk = Disk::new();
    disk.write_global("linux.probe-window = f6\n");
    let cases = [
        ("unreadable", "this is no line\n", "line 3 is not valid"),
        ("refused", "linux.probe-window = nonsense\n", "linux.probe-window has something that is not a key"),
    ];
    let _home = disk.start(cx);
    for (name, content, reason) in cases {
        let folder = disk.known(name, content);
        let before = fs::read(folder.join(".side/keys")).unwrap();
        let app = disk.window(&folder, cx);

        assert_eq!(in_window(cx), ["f6"]);
        let title = format!("{CANNOT_READ} {}: {reason}.", folder.join(".side/keys").display());
        let detail = "The project uses the global keys. The file is left as it is until you change one of its \
                      shortcuts in Settings.";
        assert_eq!(shown(&app, cx), [(title, detail.to_string())]);
        dismiss_all(&app, cx);
        activate(&app, cx);
        assert!(app.notices(cx).is_empty(), "told again: {:?}", app.notices(cx));
        assert_eq!(fs::read(folder.join(".side/keys")).unwrap(), before);
        cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
    }
}

// Break (bug): a project act writes the user's own file, or the undo leaves its line behind.
#[gpui_kit::test]
fn a_change_at_the_project_is_written_into_the_project_alone(cx: &mut TestAppContext) {
    let disk = Disk::new();
    disk.write_global("linux.probe-window = f6\n");
    let global = fs::read(disk.state().join("keys")).unwrap();
    let folder = disk.project("project");
    let _home = disk.start(cx);
    let app = disk.window(&folder, cx);

    let undo = change_project(&app, "probe-window", "f9", cx);
    assert_eq!(lines(&folder), ["linux.probe-window = f9"]);
    assert_eq!(in_window(cx), ["f9"]);
    change(Level::Project, undo, cx);
    app.settle_layout(cx);

    assert_eq!(lines(&folder), Vec::<String>::new());
    assert_eq!(in_window(cx), ["f6"]);
    assert_eq!(fs::read(disk.state().join("keys")).unwrap(), global);
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
    assert_eq!(app.arrived_lines(cx), None);
}

// Break (bug): a key that cannot be kept stays in force, or nothing is said.
#[cfg(unix)]
#[gpui_kit::test]
fn a_change_through_a_linked_side_folder_is_told_and_taken_back(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let folder = disk.project("project");
    let elsewhere = disk.project("elsewhere");
    let _home = disk.start(cx);
    let app = disk.window(&folder, cx);
    std::os::unix::fs::symlink(&elsewhere, folder.join(".side")).unwrap();

    change_project(&app, "probe-window", "f9", cx);

    assert_eq!(app.notices_with(CANNOT_SAVE, cx), 1);
    assert_eq!(in_window(cx), DEFAULTS);
    assert!(!elsewhere.join("keys").exists());
    assert!(!disk.state().join("keys").exists());
}

// Break (bug): the line of a part that is off is dropped by the next write.
#[gpui_kit::test]
fn a_line_of_a_part_that_is_off_survives_a_write(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let folder = disk.known("project", "linux.probe-window = f9\n");
    let _home = init_on_once_at(cx, TEXTS, disk.home.path(), System::Linux);
    let app = disk.window(&folder, cx);

    change_project(&app, "close-tab", "f10", cx);

    assert_eq!(lines(&folder), ["linux.probe-window = f9", "linux.close-tab = f10"]);
}

// Break (bug): a change that waits is written into the project that was opened after it.
#[gpui_kit::test]
fn a_change_that_waits_goes_into_its_own_project(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let (first, second) = (disk.project("first"), disk.project("second"));
    let _home = disk.start(cx);
    let app = disk.window(&first, cx);

    change(Level::Project, given("probe-window", "f9"), cx);
    open_in_place(&app, &second, cx);
    app.settle_layout(cx);

    assert_eq!(lines(&first), ["linux.probe-window = f9"]);
    assert!(!second.join(".side/keys").exists());
    assert_eq!(in_window(cx), DEFAULTS);
}

/// A window whose project's keys were changed outside, and then one of its keys by the user.
pub(super) fn changed_over_a_pull(disk: &Disk, cx: &mut TestAppContext) -> (PathBuf, Fixture) {
    disk.write_global("linux.probe-window = f6\n");
    let folder = disk.known("project", "linux.probe-window = f9\nmacos.probe-window = f11\n");
    let app = disk.window(&folder, cx);
    write_keys(&folder, "linux.probe-window = f10\n");

    change_project(&app, "probe-tree-row", "f12", cx);

    assert_eq!(buttons(&app, cx), ["Restore Settings", USE, STAY]);
    assert_eq!(app.notices_with(CANNOT_SAVE, cx), 0);
    assert_eq!(lines(&folder), ["linux.probe-window = f10"]);
    (folder, app)
}

// Break (bug): a pull is written over by a change of a key, or Restore loses the change.
#[gpui_kit::test]
fn restore_after_a_change_over_a_pull_writes_the_change_too(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let (folder, app) = changed_over_a_pull(&disk, cx);

    app.press_button("arrived-restore", cx);

    let kept = ["linux.probe-window = f9", "macos.probe-window = f11", "linux.probe-tree-row = f12"];
    assert_eq!(lines(&folder), kept);
    assert_eq!(in_window(cx), ["f9"]);
    assert_eq!(keys_of(InTree.name(), cx), ["f12"]);
}

// Break (bug): the change that waited is written over the keys that were accepted.
#[gpui_kit::test]
fn using_a_pull_drops_the_change_that_waited(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let (folder, app) = changed_over_a_pull(&disk, cx);

    app.press_button("arrived-use", cx);

    assert_eq!(lines(&folder), ["linux.probe-window = f10"]);
    assert_eq!(in_window(cx), ["f10"]);
    assert_eq!(keys_of(InTree.name(), cx), ["f8"]);
}

// Break (bug): the change that waited stays in force or is written after the pull was refused.
#[gpui_kit::test]
fn refusing_a_pull_drops_the_change_that_waited(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let (folder, app) = changed_over_a_pull(&disk, cx);

    app.press_button("arrived-stay", cx);

    assert_eq!(lines(&folder), ["linux.probe-window = f10"]);
    assert_eq!(in_window(cx), ["f6"]);
    assert_eq!(keys_of(InTree.name(), cx), ["f8"]);
}

// Break (bug): the undo after a refused file brings its lines back.
#[gpui_kit::test]
fn a_change_after_a_refusal_leaves_the_edit_alone_in_the_file(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let folder = disk.project("project");
    write_keys(&folder, "linux.probe-window = f10\n");
    let _home = disk.start(cx);
    let app = disk.window(&folder, cx);
    app.press_button("arrived-stay", cx);

    let undo = change_project(&app, "probe-window", "f9", cx);
    assert_eq!(lines(&folder), ["linux.probe-window = f9"]);
    change(Level::Project, undo, cx);
    app.settle_layout(cx);

    assert_eq!(lines(&folder), Vec::<String>::new());
}

/// A window whose project's keys file was deleted outside and found gone by an activation.
fn deleted(disk: &Disk, cx: &mut TestAppContext) -> (PathBuf, Fixture) {
    let folder = disk.known("project", "linux.probe-window = f9\n");
    let app = disk.window(&folder, cx);
    fs::remove_file(folder.join(".side/keys")).unwrap();
    activate(&app, cx);

    assert_eq!(in_window(cx), ["f9"]);
    let detail = "This window still uses them. Restore Settings writes the file again.";
    assert_eq!(shown(&app, cx), [(GONE.to_string(), detail.to_string())]);
    (folder, app)
}

// Break (bug): deleted keys are lost without a word, or each activation tells again, or the button writes nothing.
#[gpui_kit::test]
fn deleted_keys_stay_and_are_written_again_by_the_toasts_button(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let (folder, app) = deleted(&disk, cx);

    activate(&app, cx);
    assert_eq!(app.notices(cx).len(), 1);
    press_restore_on_the_toast(&app, cx);

    assert_eq!(lines(&folder), ["linux.probe-window = f9"]);
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Break (bug): the button writes over a file that arrived after the toast.
#[gpui_kit::test]
fn the_toasts_button_asks_about_a_file_that_arrived_meanwhile(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let (folder, app) = deleted(&disk, cx);
    write_keys(&folder, "linux.probe-window = f10\n");

    press_restore_on_the_toast(&app, cx);

    assert_eq!(buttons(&app, cx), ["Restore Settings", USE, STAY]);
    assert_eq!(lines(&folder), ["linux.probe-window = f10"]);
}

// Break (bug): the button of one project's toast writes in another.
#[gpui_kit::test]
fn the_toasts_button_does_nothing_in_another_folder(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let second = disk.known("second", "linux.probe-window = f10\n");
    let _home = disk.start(cx);
    let (folder, app) = deleted(&disk, cx);

    open_in_place(&app, &second, cx);
    app.settle_layout(cx);
    fs::remove_file(second.join(".side/keys")).unwrap();
    press_restore_on_the_toast(&app, cx);

    assert!(!second.join(".side/keys").exists());
    assert!(!folder.join(".side/keys").exists());
}

// Break (bug): a change over a deleted file makes it again without a word, or loses the held lines.
#[gpui_kit::test]
fn a_change_after_the_file_was_deleted_says_that_the_settings_were_restored(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let folder = disk.known("project", "linux.probe-window = f9\n");
    let _home = disk.start(cx);
    let app = disk.window(&folder, cx);
    fs::remove_file(folder.join(".side/keys")).unwrap();

    change_project(&app, "probe-tree-row", "f12", cx);

    assert_eq!(lines(&folder), ["linux.probe-window = f9", "linux.probe-tree-row = f12"]);
    assert_eq!(app.notices_with(RESTORED, cx), 1);
}

// Break (bug): a window with nothing of its own offers to restore it.
#[gpui_kit::test]
fn keys_that_arrive_where_none_were_held_cannot_be_restored(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let folder = disk.project("project");
    let _home = disk.start(cx);
    let app = disk.window(&folder, cx);
    write_keys(&folder, "linux.probe-window = f10\n");
    activate(&app, cx);

    assert_eq!(buttons(&app, cx), [USE, STAY]);
}

// Breaks (bug): keys that the user refused in another window are written over with the ones this window holds.
#[gpui_kit::test]
fn keys_refused_in_another_window_are_not_written_over(cx: &mut TestAppContext) {
    let disk = Disk::new();
    disk.write_global("linux.probe-window = f6\n");
    let folder = disk.known("project", "linux.probe-window = f9\n");
    let _home = disk.start(cx);
    let app = disk.window(&folder, cx);
    write_keys(&folder, "linux.probe-window = f10\n");
    answer_side(&disk.state(), &folder, Answer::Defaults);

    let side_files = app.ports(cx).side_files;
    cx.update(|cx| side_files.arrived(cx));
    app.settle_layout(cx);

    assert_eq!(app.arrived_lines(cx), None);
    assert_eq!(lines(&folder), ["linux.probe-window = f10"]);
    assert_eq!(in_window(cx), ["f6"]);
}

// Breaks (bug): a change that found the file changed is written over it once another window refused it.
#[gpui_kit::test]
fn a_change_that_met_a_file_refused_in_another_window_is_not_written(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let mut dropped = false;
    // The other window's answer lands after a different number of this window's steps each time.
    for ticks in 0..40 {
        let folder = disk.known(&format!("project{ticks}"), "linux.probe-window = f9\n");
        let app = disk.window(&folder, cx);
        write_keys(&folder, "linux.probe-window = f10\n");
        change(Level::Project, given("probe-tree-row", "f12"), cx);
        for _ in 0..ticks {
            cx.executor().tick();
        }
        answer_side(&disk.state(), &folder, Answer::Defaults);
        app.settle_layout(cx);
        // Not where this window asked first, and not where the change came after the answer.
        dropped |= app.arrived_lines(cx).is_none() && lines(&folder) == ["linux.probe-window = f10"];
        cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
        cx.run_until_parked();
    }

    assert!(dropped, "every change that waited was written over the refused file");
}

// Breaks (bug): a read while Restore is being kept takes the file for refused and forgets the keys to restore.
#[gpui_kit::test(iterations = 20)]
fn a_read_while_restore_is_kept_does_not_forget_the_keys(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let (folder, app) = pulled(&disk, cx);
    app.wait_for_buttons(cx);

    // Which of the answer and the read ends first is the scheduler's choice, so the answer is noted before both.
    cx.update_window(app.window.into(), |_, window, cx| {
        window.click("arrived-restore", cx);
        answer_side(&disk.state(), &folder, Answer::Defaults);
        app.app.update(cx, |app, cx| app.read_keys_again(cx));
    })
    .unwrap();
    app.settle_layout(cx);

    assert_eq!(lines(&folder), ["linux.probe-window = f9", "macos.probe-window = f11"]);
}

/// Another window answers the question that stands in this one, which is then looked at before Restore Settings.
fn restore_after_another_window(answer: Answer, cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let (folder, app) = pulled(&disk, cx);
    answer_side(&disk.state(), &folder, answer);
    activate(&app, cx);

    app.press_button("arrived-restore", cx);

    assert_eq!(lines(&folder), ["linux.probe-window = f9", "macos.probe-window = f11"]);
}

// Breaks (bug): with its question open, a window forgets the keys to restore once another window stays on the defaults.
#[gpui_kit::test]
fn restore_after_another_window_stayed_writes_what_this_one_holds(cx: &mut TestAppContext) {
    restore_after_another_window(Answer::Defaults, cx);
}

// Breaks (bug): with its question open, a window takes the keys another window accepted for its own.
#[gpui_kit::test]
fn restore_after_another_window_used_the_pull_writes_what_this_one_holds(cx: &mut TestAppContext) {
    restore_after_another_window(Answer::Accept, cx);
}

// Breaks (bug): an unreadable file that the user refused in another window is written over unasked.
#[gpui_kit::test]
fn unreadable_keys_refused_in_another_window_are_not_written_over(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let folder = disk.known("project", "linux.probe-window = f9\n");
    let _home = disk.start(cx);
    let app = disk.window(&folder, cx);
    let file = write_keys(&folder, "<<<<<<< HEAD\n");
    let conflicted = fs::read(&file).unwrap();
    answer_side(&disk.state(), &folder, Answer::Defaults);

    let side_files = app.ports(cx).side_files;
    cx.update(|cx| side_files.arrived(cx));
    app.settle_layout(cx);

    assert_eq!(app.arrived_lines(cx), None);
    assert_eq!(fs::read(&file).unwrap(), conflicted);
}

// Breaks (bug): a deleted file that comes back after another window's answer comes back without a word.
#[gpui_kit::test]
fn keys_written_again_after_another_windows_answer_are_told_of(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let folder = disk.known("project", "linux.probe-window = f9\n");
    let _home = disk.start(cx);
    let app = disk.window(&folder, cx);
    fs::remove_file(folder.join(".side/keys")).unwrap();

    let side_files = app.ports(cx).side_files;
    cx.update(|cx| side_files.arrived(cx));
    app.settle_layout(cx);

    assert_eq!(lines(&folder), ["linux.probe-window = f9"]);
    assert_eq!(app.notices(cx), [RESTORED]);
}

// Breaks (bug): the notice still says that the default keys are used after a change made the file good.
#[gpui_kit::test]
fn a_change_that_makes_the_projects_file_good_takes_the_notice_away(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let folder = disk.known("project", "linux.probe-window = nonsense\n");
    let _home = disk.start(cx);
    let app = disk.window(&folder, cx);
    assert_eq!(app.notices_with(CANNOT_READ, cx), 1);

    change_project(&app, "probe-window", "f9", cx);

    assert_eq!(in_window(cx), ["f9"]);
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Breaks (bug): the second deletion of the keys in one window is silent.
#[gpui_kit::test]
fn keys_deleted_again_after_they_came_back_are_told_of_again(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let (folder, app) = deleted(&disk, cx);
    write_keys(&folder, "linux.probe-window = f9\n");
    activate(&app, cx);
    dismiss_all(&app, cx);

    fs::remove_file(folder.join(".side/keys")).unwrap();
    activate(&app, cx);

    assert_eq!(app.notices(cx), [GONE]);
}

const PULLED_OVER: &str = "linux.probe-window = f9\nmacos.probe-window = f11\n";

/// The file that `changed_over_a_pull` pulled over is known, so a write of the waiting change would go into it.
fn assert_still_waits(folder: &Path, cx: &mut TestAppContext) {
    assert_eq!(keys_of(InTree.name(), cx), ["f12"], "no read passes the change");
    assert_eq!(lines(folder), ["linux.probe-window = f9", "macos.probe-window = f11"]);
}

// Break (bug): the change is tried while the question stands, so the answer no longer finds it to drop.
#[gpui_kit::test]
fn a_change_that_waits_is_held_while_the_question_is_open(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let (folder, app) = changed_over_a_pull(&disk, cx);
    write_keys(&folder, PULLED_OVER);

    activate(&app, cx);

    assert_still_waits(&folder, cx);
}

// Break (bug): the change is written while the answer that drops it is being kept.
#[gpui_kit::test]
fn a_change_that_waits_is_held_while_the_answer_is_kept(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    let (folder, app) = changed_over_a_pull(&disk, cx);
    app.wait_for_buttons(cx);

    cx.update_window(app.window.into(), |_, window, cx| {
        window.click("arrived-stay", cx);
        write_keys(&folder, PULLED_OVER);
        app.app.update(cx, |app, cx| app.read_keys_again(cx));
    })
    .unwrap();
    app.settle_layout(cx);

    assert_eq!(app.arrived_lines(cx), None);
    assert_eq!(lines(&folder), ["linux.probe-window = f9", "macos.probe-window = f11"]);
}

// Break (bug): a key set before the project had a file cannot be kept when a pull brought the first one.
#[gpui_kit::test]
fn restore_keeps_a_first_change_made_over_a_pull(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let folder = disk.project("project");
    let _home = disk.start(cx);
    let app = disk.window(&folder, cx);
    write_keys(&folder, "linux.probe-window = f10\n");

    change_project(&app, "probe-tree-row", "f12", cx);
    assert_eq!(buttons(&app, cx), ["Restore Settings", USE, STAY]);
    app.press_button("arrived-restore", cx);

    assert_eq!(lines(&folder), ["linux.probe-tree-row = f12"]);
    assert_eq!(keys_of(InTree.name(), cx), ["f12"]);
}

// Break (bug): a change that is dropped because the answer could not be kept goes without a word.
#[cfg(unix)]
#[gpui_kit::test]
fn a_change_dropped_with_an_answer_that_cannot_be_kept_is_told(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;

    let disk = Disk::new();
    let _home = disk.start(cx);
    let (folder, app) = changed_over_a_pull(&disk, cx);
    // An answer is noted under this lock; the records stay readable.
    fs::set_permissions(disk.state().join("signed.lock"), fs::Permissions::from_mode(0o000)).unwrap();

    app.press_button("arrived-restore", cx);

    assert_eq!(in_window(cx), ["f6"]);
    assert_eq!(keys_of(InTree.name(), cx), ["f8"]);
    assert_eq!(lines(&folder), ["linux.probe-window = f10"]);
    let title = format!("{CANNOT_SAVE} {}: it was changed outside.", folder.join(".side/keys").display());
    let detail = format!("The change is taken back. Check that you can write to {}.", folder.display());
    assert!(shown(&app, cx).contains(&(title, detail)), "{:?}", shown(&app, cx));
}

// Break (bug): a failure of the key or the record is told as a damaged `.side/keys`.
#[cfg(unix)]
#[gpui_kit::test]
fn a_record_that_cannot_be_read_is_told_as_itself(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;

    let disk = Disk::new();
    let folder = disk.known("project", "linux.probe-window = f9\n");
    let _home = disk.start(cx);
    let app = disk.window(&folder, cx);
    let records = disk.state().join("signed");
    fs::set_permissions(&records, fs::Permissions::from_mode(0o000)).unwrap();

    activate(&app, cx);
    fs::set_permissions(&records, fs::Permissions::from_mode(0o700)).unwrap();

    assert_eq!(in_window(cx), DEFAULTS);
    let notices = app.notices(cx);
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert!(notices[0].starts_with("Cannot read the list of known settings "), "{notices:?}");
}

/// A window on a project whose `.side/keys`, or whole `.side`, is a link to another folder's: its key acts. Returns
/// the project, the link, the other folder and the window.
#[cfg(unix)]
fn linked(disk: &Disk, name: &str, whole_side: bool, cx: &mut TestAppContext) -> (PathBuf, PathBuf, PathBuf, Fixture) {
    let elsewhere = disk.project(&format!("{name}-elsewhere"));
    let target = write_keys(&elsewhere, "linux.probe-window = f9\nproject = /secret\n");
    let folder = disk.project(name);
    let link = if whole_side {
        let link = folder.join(".side");
        std::os::unix::fs::symlink(elsewhere.join(".side"), &link).unwrap();
        link
    } else {
        fs::create_dir(folder.join(".side")).unwrap();
        let link = folder.join(".side/keys");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        link
    };
    accept(disk.home.path(), &folder);
    let app = disk.window(&folder, cx);
    assert_eq!(in_window(cx), ["f9"]);
    (folder, link, elsewhere, app)
}

// Break (bug): lines of a file elsewhere are offered to be written into the project.
#[cfg(unix)]
#[gpui_kit::test]
fn keys_read_through_a_link_are_not_held(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    for (name, whole_side) in [("file", false), ("side", true)] {
        let (_, _, elsewhere, app) = linked(&disk, name, whole_side, cx);
        write_keys(&elsewhere, "linux.probe-window = f10\nproject = /secret\n");
        activate(&app, cx);

        assert_eq!(buttons(&app, cx), [USE, STAY], "{name}");
        cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
    }
}

// Break (bug): a link that is removed leaves its lines to be written as the project's own.
#[cfg(unix)]
#[gpui_kit::test]
fn a_change_after_a_link_was_removed_writes_none_of_its_lines(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let _home = disk.start(cx);
    for (name, whole_side) in [("file", false), ("side", true)] {
        let (folder, link, _, app) = linked(&disk, name, whole_side, cx);
        fs::remove_file(link).unwrap();
        activate(&app, cx);
        assert!(app.notices(cx).is_empty(), "{name}: {:?}", app.notices(cx));

        change_project(&app, "probe-tree-row", "f12", cx);

        assert_eq!(lines(&folder), ["linux.probe-tree-row = f12"], "{name}");
        cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
    }
}

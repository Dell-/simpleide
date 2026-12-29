//! Tests of `project_notices`: the two lines of each notice, and the ranges of their paths.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::*;
use crate::FolderErrorKind;
use crate::side::SIDE_FOLDER;
use crate::signed::KEY_FILE;
use crate::shortcuts::{LineFault, Refusal};

const HOME: &str = "/home/ann";
const LIST: &str = "/home/ann/.local/state/simple-ide/recent-projects";

fn home() -> Option<&'static Path> {
    Some(Path::new(HOME))
}

fn marked<'a>(text: &'a str, range: &Option<std::ops::Range<usize>>) -> Option<&'a str> {
    range.clone().map(|range| &text[range])
}

// Breaks: a bug when the title is wrong, `{reason}` is not the line number, the path is not shown with `~`, or
// the detail names the kept file by its path; the ranges mark exactly the path (title) and the kept name (line 2).
#[test]
fn the_list_cannot_be_read() {
    let error = RecentError::Format { path: PathBuf::from(LIST), line: 3 };
    let notice = cannot_read_list(Path::new(LIST), &error, "recent-projects.unreadable-1765324800", home());
    assert_eq!(
        notice.title,
        "Cannot read the recent projects list ~/.local/state/simple-ide/recent-projects: line 3 is not valid."
    );
    assert_eq!(notice.detail, "The list starts empty. The old file is kept as recent-projects.unreadable-1765324800.");
    assert_eq!(marked(&notice.title, &notice.path), Some("~/.local/state/simple-ide/recent-projects"));
    assert_eq!(marked(&notice.detail, &notice.detail_path), Some("recent-projects.unreadable-1765324800"));
}

// Breaks: a bug when `{folder}` is the file instead of its folder, or the lock's reason is another text.
#[test]
fn the_list_cannot_be_saved() {
    let error = RecentError::Write { path: PathBuf::from(LIST), kind: ErrorKind::PermissionDenied };
    let notice = cannot_save_list(Path::new(LIST), &error, home());
    assert_eq!(
        notice.title,
        "Cannot save the recent projects list ~/.local/state/simple-ide/recent-projects: permission denied."
    );
    assert_eq!(
        notice.detail,
        "The project is open, but the list does not change. Check that you can write to ~/.local/state/simple-ide."
    );
    assert_eq!(marked(&notice.title, &notice.path), Some("~/.local/state/simple-ide/recent-projects"));
    assert_eq!(marked(&notice.detail, &notice.detail_path), Some("~/.local/state/simple-ide"));

    let locked = cannot_save_list(Path::new(LIST), &RecentError::Lock, home());
    assert_eq!(
        locked.title,
        "Cannot save the recent projects list ~/.local/state/simple-ide/recent-projects: it stayed locked for 2 s."
    );
}

// Breaks: a bug when the notice for a folder gets a path range in line 2 (nothing there is a path), or its
// lines are wrong.
#[test]
fn a_row_cannot_be_opened() {
    let error = FolderError { path: PathBuf::from("/home/ann/gone"), kind: FolderErrorKind::NotFound };
    let notice = cannot_open_project(&error, home());
    assert_eq!(notice.title, "Cannot open folder ~/gone: no such folder.");
    assert_eq!(notice.detail, "Choose another project, or a folder with Open Folder…");
    assert_eq!(marked(&notice.title, &notice.path), Some("~/gone"));
    assert_eq!(notice.detail_path, None);

    let denied = FolderError { path: PathBuf::from("/srv/x"), kind: FolderErrorKind::Io(ErrorKind::PermissionDenied) };
    assert_eq!(cannot_open_project(&denied, home()).title, "Cannot open folder /srv/x: permission denied.");
}

// Breaks: a bug when line 2's `{path}` stays unmarked (drawn in the proportional font) or is not the title's `~` form.
#[test]
fn the_new_window_does_not_come_up() {
    let notice = cannot_start_instance(Path::new("/home/ann/proj"), "permission denied", home());
    assert_eq!(notice.title, "Cannot open ~/proj in a new window: permission denied.");
    assert_eq!(notice.detail, "This window keeps its folder. Try again, or run simple-ide ~/proj from a terminal.");
    assert_eq!(marked(&notice.title, &notice.path), Some("~/proj"));
    assert_eq!(marked(&notice.detail, &notice.detail_path), Some("~/proj"));
}

// Breaks: a bug when a reason that ends in a full stop gives ".." in the title.
#[test]
fn a_reason_with_its_own_full_stop_gets_one() {
    let notice = cannot_start_instance(Path::new("/home/ann/proj"), "permission denied.", home());
    assert_eq!(notice.title, "Cannot open ~/proj in a new window: permission denied.");
}

fn denied(path: &str) -> SideError {
    SideError::Read { path: PathBuf::from(path), kind: ErrorKind::PermissionDenied }
}

// Breaks: a bug when the key is called the record or the other way round, a failed write reads as a failed read,
// or line 2 names the file and not its folder.
#[test]
fn the_known_settings_cannot_be_used() {
    let shown = format!("~/.simple-ide/{KEY_FILE}");
    let key = denied(&format!("/home/ann/.simple-ide/{KEY_FILE}"));
    let notice = cannot_use_settings(&key, home());
    assert_eq!(notice.title, format!("Cannot read the installation key {shown}: permission denied."));
    assert_eq!(
        notice.detail,
        "Until then settings kept in projects are not used and not saved. Check that you can read and write \
         ~/.simple-ide."
    );
    assert_eq!(marked(&notice.title, &notice.path), Some(shown.as_str()));
    assert_eq!(marked(&notice.detail, &notice.detail_path), Some("~/.simple-ide"));

    let record = PathBuf::from("/home/ann/.simple-ide/signed/0a");
    let write = SideError::Write { path: record, kind: ErrorKind::PermissionDenied };
    assert_eq!(
        cannot_use_settings(&write, home()).title,
        "Cannot save the list of known settings ~/.simple-ide/signed/0a: permission denied."
    );
    let locked = SideError::Locked { path: PathBuf::from("/home/ann/.simple-ide/signed.lock") };
    assert_eq!(
        cannot_use_settings(&locked, home()).title,
        "Cannot read the list of known settings ~/.simple-ide/signed.lock: it stayed locked for 2 s."
    );
}

// Breaks: a bug when a passed bound reads as one bad file, or the other way round.
#[test]
fn not_all_of_the_folder_is_checked() {
    let project = Path::new("/work/aurora");
    let reason = "more than 200 files and folders".to_string();
    let bound = SideError::TooMuch { path: project.join(SIDE_FOLDER), reason };
    let notice = cannot_check_settings(project, &bound);
    assert_eq!(notice.title, "Cannot check all files in .side: more than 200 files and folders.");
    assert_eq!(
        notice.detail,
        "Shortcuts, panels and open folders are checked. Nothing else there is used. Remove what does not belong there."
    );
    assert_eq!(marked(&notice.title, &notice.path), Some(SIDE_FOLDER));

    let notice = cannot_check_settings(project, &denied("/work/aurora/.side/old/notes"));
    assert_eq!(notice.title, "Cannot check .side/old/notes: permission denied.");
    assert_eq!(notice.detail, "It is not used. The project's other settings are not affected.");
    assert_eq!(marked(&notice.title, &notice.path), Some(".side/old/notes"));
}

// Breaks: a name under `.side` that writes lines of its own into the notice, or makes it some thousand
// characters long.
#[test]
fn a_strangers_name_is_made_safe_in_the_notice() {
    let project = Path::new("/work/aurora");
    let name = format!("a\nb\u{202e}{}", "x".repeat(300));
    let path = project.join(SIDE_FOLDER).join(name);
    let notice = cannot_check_settings(project, &SideError::Read { path, kind: ErrorKind::PermissionDenied });
    assert!(!notice.title.contains(['\n', '\u{202e}']), "{}", notice.title);
    let shown = marked(&notice.title, &notice.path).unwrap();
    assert_eq!(shown, format!(".side/ab{}", "x".repeat(78)));
}

// Breaks: a bug when the files are joined wrongly, the verb does not follow their number, or several paths are set
// in the mono font.
#[test]
fn settings_that_are_gone() {
    let project = Path::new("/work/aurora");
    let one = settings_gone(project, &["layout"]);
    assert_eq!(one.title, "Settings of aurora are gone: .side/layout was deleted.");
    assert_eq!(one.detail, "The defaults are in use again.");
    assert_eq!(marked(&one.title, &one.path), Some(".side/layout"));
    let two = settings_gone(project, &["keys", "layout"]);
    assert_eq!(two.title, "Settings of aurora are gone: .side/keys and .side/layout were deleted.");
    assert_eq!(two.path, None);
    assert_eq!(
        settings_gone(project, &["keys", "layout", "tree"]).title,
        "Settings of aurora are gone: .side/keys, .side/layout and .side/tree were deleted."
    );
}

const KEYS: &str = "/home/ann/.simple-ide/keys";

// Breaks: a bug when a refused line is told by another reason than its own, or a fixed key does not name its row.
#[test]
fn each_refused_line_has_its_reason() {
    let line = || "linux.close-tab".to_string();
    let refused = |refusal| LineFault::Refused { line: line(), refusal };
    let cases = [
        (LineFault::Twice { line: line() }, "linux.close-tab is there twice"),
        (refused(Refusal::NotAKey), "linux.close-tab has something that is not a key"),
        (refused(Refusal::Alone), "linux.close-tab has a key that needs Ctrl, Alt or Cmd"),
        (refused(Refusal::Fixed { row: "cancel" }), "linux.close-tab has the key of cancel, which cannot be moved"),
        (LineFault::TooMany { line: line() }, "linux.close-tab has more than 8 keys"),
    ];
    for (fault, reason) in cases {
        assert_eq!(fault.reason(), reason);
    }
}

// Breaks: a bug when a line of a notice has other words, a path is not marked, or `{folder}` is the file.
#[test]
fn the_keys_cannot_be_read_or_saved() {
    let read = cannot_read_keys(Path::new(KEYS), "line 3 is not valid", home());
    assert_eq!(read.title, "Cannot read the keyboard shortcuts ~/.simple-ide/keys: line 3 is not valid.");
    assert_eq!(read.detail, "The default keys are used. The file is left as it is until you change a shortcut in Settings.");
    assert_eq!(marked(&read.title, &read.path), Some("~/.simple-ide/keys"));
    assert_eq!(marked(&read.detail, &read.detail_path), None);

    let save = cannot_save_keys(Path::new(KEYS), "permission denied", home());
    assert_eq!(save.title, "Cannot save the keyboard shortcuts ~/.simple-ide/keys: permission denied.");
    assert_eq!(save.detail, "The change is taken back. Check that you can write to ~/.simple-ide.");
    assert_eq!(marked(&save.title, &save.path), Some("~/.simple-ide/keys"));
    assert_eq!(marked(&save.detail, &save.detail_path), Some("~/.simple-ide"));
}

// Breaks: a bug when the file that was written again is not named, or the words are those of a deletion at an opening.
#[test]
fn settings_that_were_restored() {
    let notice = settings_restored(Path::new("/work/aurora"), "tree");
    assert_eq!(notice.title, "Settings of aurora were restored: .side/tree was deleted.");
    assert_eq!(notice.detail, "This window wrote the file again with what it has.");
    assert_eq!(marked(&notice.title, &notice.path), Some(".side/tree"));
}

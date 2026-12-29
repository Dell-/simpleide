//! The rows that only a project's `.side/keys` has: what signed, arrived and refused files give the reader and the
//! writer. A file can come from a clone or a pull, so a write never takes a line from a version that is not known here.

#[cfg(unix)]
use std::collections::BTreeMap;
use std::fs;
#[cfg(unix)]
use std::path::{Path, PathBuf};

use super::super::{Edit, Key, KeysError, Lines, ProjectKeys, ProjectWrite, System, read_project, write_project};
#[cfg(unix)]
use super::changes;
use super::home_tests::{At, Home, in_time};
use super::{file, table};
use crate::side::SideError;
use crate::signed::{self, Answer};

fn home() -> Home {
    let home = Home::new(At::Project);
    home.open(Answer::Accept);
    home
}

/// A project whose file holds these lines, accepted at its opening.
fn accepted(lines: &str) -> Home {
    Home::with(At::Project, &file(lines))
}

fn read(home: &Home) -> Result<ProjectKeys, KeysError> {
    let (places, project) = (home.places.clone(), home.project.clone());
    in_time(move || read_project(&places, &project))
}

fn write(home: &Home, held: &Lines, edits: &[Edit]) -> Result<ProjectWrite, KeysError> {
    let (places, project) = (home.places.clone(), home.project.clone());
    let (held, edits) = (held.clone(), edits.to_vec());
    in_time(move || write_project(&places, &project, &table(System::Linux), &held, &edits))
}

/// The answer of a write over a file that was not deleted.
fn answered(were: Vec<Edit>) -> Result<ProjectWrite, KeysError> {
    Ok(ProjectWrite { were, restored: false })
}

fn lines(pairs: &[(&str, &[u8])]) -> Lines {
    Lines(pairs.iter().map(|(name, value)| (name.to_string(), value.to_vec())).collect())
}

/// What the window holds of a last good read: lines of two systems and one that no build knows.
fn held() -> Lines {
    lines(&[("linux.close-tab", b"f4"), ("macos.save", b"cmd-a"), ("amiga.save", b"\xff")])
}

const HELD_TEXT: &str = "linux.close-tab = f4\nmacos.save = cmd-a\namiga.save = \\xff\n";

fn edit(row: &str, keys: &[&str]) -> Edit {
    let keys = keys.iter().map(|text| Key::parse(text).unwrap()).collect();
    Edit { row: row.to_string(), keys: Some(keys), moved: Vec::new() }
}

fn removal(row: &str) -> Edit {
    Edit { row: row.to_string(), keys: None, moved: Vec::new() }
}

fn text(home: &Home) -> String {
    String::from_utf8(fs::read(home.file()).unwrap()).unwrap()
}

/// The lines after the header and the format line, which must be the global file's.
fn body(home: &Home) -> Vec<String> {
    let text = text(home);
    let head = std::str::from_utf8(super::HEAD).unwrap();
    let body = text.strip_prefix(head).unwrap_or_else(|| panic!("another head: {text}"));
    body.lines().map(str::to_string).collect()
}

fn sorted(mut lines: Vec<String>) -> Vec<String> {
    lines.sort();
    lines
}

/// Whether nothing of `.side` waits for an answer and nothing in it is refused: what stands there is signed.
fn signed_here(home: &Home) -> bool {
    let look = signed::look(&home.places, &home.project).unwrap();
    look.arrived.is_empty() && look.refused.is_empty()
}

fn unsigned<T>(home: &Home) -> Result<T, KeysError> {
    Err(KeysError::File(SideError::Unsigned { path: home.file() }))
}

/// Every entry under `dir`, a link as its target.
#[cfg(unix)]
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut all = BTreeMap::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let meta = fs::symlink_metadata(&path).unwrap();
        if meta.is_dir() {
            all.extend(snapshot(&path));
            all.insert(path, Vec::new());
        } else if meta.is_symlink() {
            all.insert(path.clone(), fs::read_link(&path).unwrap().into_os_string().into_encoded_bytes());
        } else {
            let content = fs::read(&path).unwrap();
            all.insert(path, content);
        }
    }
    all
}

// Break: the writer of the global file is used for the project's, or the file is signed by nobody, so that the next read
// asks the user about the app's own write; or a first change makes a second file in the project.
#[test]
fn the_first_change_makes_a_signed_file_in_side() {
    let home = home();
    assert_eq!(write(&home, &Lines::default(), &[edit("save", &["f4"])]), answered(Vec::new()));
    assert_eq!(body(&home), ["linux.save = f4"]);
    assert_eq!(read(&home), Ok(ProjectKeys::Lines(lines(&[("linux.save", b"f4")]))));
    assert!(signed_here(&home));
    let names: Vec<_> = fs::read_dir(home.project.join(".side")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, ["keys"]);
}

// Break: looking, or resetting what was never changed, makes `.side` in the project (`signed::write` alone would), and
// `git status` shows it.
#[test]
fn nothing_held_and_nothing_to_say_makes_no_side_folder() {
    let home = home();
    assert_eq!(read(&home), Ok(ProjectKeys::Lines(Lines::default())));
    for edits in [vec![], vec![removal("save")]] {
        assert_eq!(write(&home, &Lines::default(), &edits), answered(Vec::new()), "{edits:?}");
        assert!(!home.project.join(".side").exists(), "{edits:?}");
    }
}

// Break: the write builds on the lines the window holds and not on the disk, so that a line another window wrote is
// dropped, or one that it removed comes back.
#[test]
fn a_change_is_made_to_the_lines_on_the_disk() {
    let home = home();
    write(&home, &Lines::default(), &[edit("save", &["f4"]), edit("close-tab", &["f5"])]).unwrap();
    let ProjectKeys::Lines(stale) = read(&home).unwrap() else { panic!("deleted") };
    write(&home, &stale, &[edit("split-right", &["f6"]), removal("close-tab")]).unwrap();
    write(&home, &stale, &[edit("tree-delete", &["f7"])]).unwrap();
    let expected = ["linux.save = f4", "linux.split-right = f6", "linux.tree-delete = f7"];
    assert_eq!(sorted(body(&home)), expected);
}

// Break: a change drops or rewrites the lines of other systems and unknown ones, keeps a refused line so that the level
// stays unused, drops the good lines with it, or answers nothing to undo with.
#[test]
fn a_change_keeps_every_other_line_and_takes_a_refused_one() {
    let others =
        ["macos.save = cmd-a", "windows.close-tab = f1, f2", "amiga.save = \\xff", "linux.run-script = ctrl-s"];
    for refused in ["", "linux.close-tab = nosuchkey\n"] {
        let [mac, windows, amiga, unknown] = others;
        let before =
            format!("{mac}\n{windows}\nlinux.save = f4\n{refused}{amiga}\nlinux.split-right = f6\n{unknown}\n");
        let home = accepted(&before);
        // Looking writes nothing.
        let read = read(&home);
        assert!(matches!(read, Ok(ProjectKeys::Lines(_))), "{read:?}");
        assert_eq!(text(&home).into_bytes(), file(&before));

        let answer = write(&home, &Lines::default(), &[edit("save", &["f9"])]).unwrap();
        let expected_were = if refused.is_empty() { vec![] } else { vec![edit("save", &["f4"])] };
        assert_eq!(Ok(answer.clone()), answered(expected_were), "{refused:?}");
        let written = body(&home);
        let kept: Vec<&str> =
            written.iter().map(String::as_str).filter(|line| !line.starts_with("linux.save ")).collect();
        assert_eq!(kept, [mac, windows, amiga, "linux.split-right = f6", unknown], "{refused:?}");
        assert!(written.contains(&"linux.save = f9".to_string()), "{written:?}");
        assert_eq!(written.len(), 6, "{written:?}");
        assert!(signed_here(&home));
        let names: Vec<_> = fs::read_dir(home.project.join(".side")).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["keys"]);

        if !refused.is_empty() {
            write(&home, &Lines::default(), &answer.were).unwrap();
            assert!(body(&home).contains(&"linux.save = f4".to_string()), "the undo brings the good line back");
        }
    }
}

// Break: a file that came by a pull or a clone and was not accepted is used, or written over with what the window holds.
#[test]
fn a_file_not_accepted_is_neither_used_nor_touched() {
    let home = home();
    home.put(&file("linux.save = f4\n"));
    assert_eq!(read(&home), unsigned(&home));
    for held in [Lines::default(), held()] {
        assert_eq!(write(&home, &held, &[edit("close-tab", &["f5"])]), unsigned(&home));
        assert_eq!(write(&home, &held, &[removal("save")]), unsigned(&home));
        assert_eq!(text(&home).into_bytes(), file("linux.save = f4\n"));
    }
    assert_eq!(read(&home), unsigned(&home));
}

// Break: conflict marks that a pull leaves in an open project are taken for a file that the opening found unreadable,
// and replaced with no question.
#[test]
fn conflict_marks_that_came_after_the_check_are_left() {
    let home = home();
    write(&home, &Lines::default(), &[edit("save", &["f4"])]).unwrap();
    let marks = file("<<<<<<< HEAD\nlinux.save = f4\n=======\nlinux.save = f5\n>>>>>>> other\n");
    home.put(&marks);
    assert_eq!(read(&home), unsigned(&home));
    assert_eq!(write(&home, &held(), &[edit("save", &["f6"])]), unsigned(&home));
    assert_eq!(fs::read(home.file()).unwrap(), marks);
}

// Break: a refused file gives lines; a later change merges into it, so that its lines are signed with the user's; or the
// undo revives a line of it.
#[test]
fn a_change_after_a_refusal_leaves_the_edit_alone_in_the_file() {
    let home = home();
    home.put(&file("linux.save = ctrl-k\nmacos.save = cmd-a\nlinux.close-tab = nosuchkey\n"));
    home.open(Answer::Defaults);
    assert_eq!(read(&home), Ok(ProjectKeys::Refused));

    assert_eq!(write(&home, &Lines::default(), &[edit("save", &["f4"])]), answered(Vec::new()));
    assert_eq!(body(&home), ["linux.save = f4"]);
    assert!(signed_here(&home));

    assert_eq!(write(&home, &lines(&[("linux.save", b"f4")]), &[removal("save")]), answered(Vec::new()));
    assert_eq!(body(&home), Vec::<String>::new());
    assert!(signed_here(&home));
}

// Break: Restore Settings merges the refused file into what the window holds and signs foreign lines, writes nothing
// because no edit came, or loses a colleague's system; a file found unreadable at the opening blocks every change.
#[test]
fn a_refused_or_unreadable_file_is_replaced_by_what_the_window_holds() {
    let refused = "linux.save = ctrl-k\nwindows.save = f2\nxx.y = z\n";
    let unreadable = "<<<<<<< HEAD\nlinux.save = ctrl-k\n";
    for found in [refused, unreadable] {
        let home = home();
        home.put(&file(found));
        home.open(Answer::Defaults);
        assert_eq!(write(&home, &held(), &[]), answered(Vec::new()), "{found}");
        assert_eq!(text(&home).into_bytes(), file(HELD_TEXT), "{found}");
        assert!(signed_here(&home), "{found}");

        home.put(&file(found));
        home.open(Answer::Defaults);
        assert_eq!(write(&home, &held(), &[edit("save", &["f9"])]), answered(Vec::new()), "{found}");
        let mut expected: Vec<String> = HELD_TEXT.lines().map(str::to_string).collect();
        expected.push("linux.save = f9".to_string());
        assert_eq!(sorted(body(&home)), sorted(expected), "{found}");
        assert!(signed_here(&home), "{found}");
    }
}

// Break: a deleted file reads as one that never was, so the window drops the keys without a word; or the next change
// writes the edit alone and the held lines are lost.
#[test]
fn a_deleted_file_is_told_and_made_again_of_what_is_held() {
    let home = home();
    write(&home, &Lines::default(), &[edit("close-tab", &["f4"])]).unwrap();
    fs::remove_file(home.file()).unwrap();
    assert_eq!(read(&home), Ok(ProjectKeys::Deleted));

    let restored = ProjectWrite { were: Vec::new(), restored: true };
    assert_eq!(write(&home, &held(), &[edit("save", &["f9"])]), Ok(restored));
    let mut expected: Vec<String> = HELD_TEXT.lines().map(str::to_string).collect();
    expected.push("linux.save = f9".to_string());
    assert_eq!(sorted(body(&home)), sorted(expected));
    assert!(signed_here(&home));
    assert!(matches!(read(&home), Ok(ProjectKeys::Lines(_))));
}

// Break: a link at the file is written through, and a file outside the project changes.
#[test]
#[cfg(unix)]
fn a_link_at_the_projects_file_is_read_and_replaced() {
    let home = Home::new(At::Project);
    let outside = home.scratch.path().join("outside");
    fs::write(&outside, file("linux.save = f4\n")).unwrap();
    std::os::unix::fs::symlink(&outside, home.file()).unwrap();
    home.accept();
    let lines = home.read().unwrap();
    assert_eq!(table(System::Linux).read(&lines), Ok(changes(&[("save", &["f4"])])));

    write(&home, &lines, &[edit("close-tab", &["f5"])]).unwrap();
    assert_eq!(fs::read(&outside).unwrap(), file("linux.save = f4\n"));
    assert!(fs::symlink_metadata(home.file()).unwrap().is_file());
    assert!(body(&home).contains(&"linux.close-tab = f5".to_string()));
    assert!(signed_here(&home));
}

// Break: a change copies the lines of a file elsewhere on this machine into the project, where a commit takes them.
#[test]
#[cfg(unix)]
fn a_change_of_a_linked_file_copies_none_of_its_lines() {
    let elsewhere = "macos.save = cmd-a\nlinux.save = f4\namiga.save = z\n";
    let cases: [(&str, Edit, &[&str]); 3] = [
        ("", edit("split-right", &["f6"]), &["linux.split-right = f6"]),
        ("linux.close-tab = nosuchkey\n", edit("split-right", &["f6"]), &["linux.split-right = f6"]),
        ("", removal("save"), &[]),
    ];
    for (refused, change, expected) in cases {
        let home = Home::new(At::Project);
        let outside = home.scratch.path().join("outside");
        let target = file(&format!("{elsewhere}{refused}"));
        fs::write(&outside, &target).unwrap();
        std::os::unix::fs::symlink(&outside, home.file()).unwrap();
        home.accept();
        let held = home.read().unwrap();

        assert_eq!(write(&home, &held, &[change]), answered(Vec::new()), "{refused:?}");
        assert_eq!(body(&home), expected, "{refused:?}");
        assert!(fs::symlink_metadata(home.file()).unwrap().is_file());
        assert_eq!(fs::read(&outside).unwrap(), target);
        assert!(signed_here(&home));
    }
}

// Break: `.side` as a link is not read at all, or a change is written into the folder it points to.
#[test]
#[cfg(unix)]
fn a_linked_side_folder_is_read_and_never_written() {
    let home = Home::new(At::Project);
    let outside = home.scratch.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("keys"), file("linux.save = f4\n")).unwrap();
    let side = home.project.join(".side");
    std::os::unix::fs::symlink(&outside, &side).unwrap();
    home.open(Answer::Accept);
    let lines = home.read().unwrap();
    assert_eq!(table(System::Linux).read(&lines), Ok(changes(&[("save", &["f4"])])));

    let before = snapshot(&outside);
    let error = write(&home, &lines, &[edit("close-tab", &["f5"])]).unwrap_err();
    assert!(matches!(&error, KeysError::File(SideError::Write { .. })), "{error:?}");
    assert_eq!(error.path(), side);
    assert_eq!(snapshot(&outside), before);
}

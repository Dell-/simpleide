//! The writer of the keys file: an edit by line under the lock.

use std::fs::{self, File};
use std::thread;
use std::time::{Duration, Instant};

use super::{
    Edit, Key, KeysError, Kind, Level, Levels, Place, PlaceRule, Row, System, Table, read_global, write_global,
};
use crate::places::Places;

const HEAD: &str = "# simple-ide: keyboard shortcuts\nformat = 1\n";
const ROWS: [&str; 11] = ["r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "split-right"];

fn table() -> Table {
    let places = vec![PlaceRule { id: "text", keeps: None, bare_delete: false }];
    let rows = ROWS.map(|id| Row { id, place: Place::In("text"), kind: Kind::Changeable, keys: Vec::new() });
    let (table, faults) = Table::new(System::Linux, places, rows.into());
    assert_eq!(faults, []);
    table
}

fn edit(row: &str, keys: &[&str]) -> Edit {
    let keys = keys.iter().map(|text| Key::parse(text).unwrap()).collect();
    Edit { row: row.to_string(), keys: Some(keys), moved: Vec::new() }
}

/// The edit of a row that only loses keys to a row that is given `moved`.
fn loser(row: &str, keys: &[&str], moved: &[&str]) -> Edit {
    Edit { moved: edit(row, moved).keys.unwrap(), ..edit(row, keys) }
}

fn removal(row: &str) -> Edit {
    Edit { row: row.to_string(), keys: None, moved: Vec::new() }
}

fn write(places: &Places, edits: &[Edit]) -> Result<Vec<Edit>, KeysError> {
    write_global(places, &table(), edits, Instant::now() + Duration::from_secs(10))
}

fn state_with(lines: &str) -> (tempfile::TempDir, Places) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("keys"), format!("{HEAD}{lines}")).unwrap();
    let places = Places::at(dir.path());
    (dir, places)
}

fn text(places: &Places) -> String {
    fs::read_to_string(places.state().join("keys")).unwrap()
}

fn names(places: &Places) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(places.state())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name != "keys.lock")
        .collect();
    names.sort();
    names
}

// Break: a change eats the user's other lines, or a removed line stays.
#[test]
fn only_the_lines_of_the_edits_change() {
    let others = "macos.r0 = cmd-a\nlinux.part-that-is-off = nosuchkey\namiga.r0 = \\xff\n";
    let (_dir, places) = state_with(&format!("linux.r0 = f1\n{others}linux.r1 = f2\nlinux.r2 = f3\n"));
    write(&places, &[edit("r0", &["f4", "ctrl-,"]), removal("r1"), edit("r3", &[])]).unwrap();
    let written = text(&places);
    let mut lines: Vec<&str> = written.strip_prefix(HEAD).unwrap().lines().collect();
    lines.sort();
    let mut expected: Vec<&str> = others.lines().collect();
    expected.extend(["linux.r0 = f4, ctrl-,", "linux.r2 = f3", "linux.r3 = "]);
    expected.sort();
    assert_eq!(lines, expected);
}

// Break: a key with a backslash is written so that the file no longer reads.
#[test]
fn a_backslash_is_written_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let places = Places::at(dir.path());
    write(&places, &[edit("split-right", &["ctrl-\\"])]).unwrap();
    let changes = table().read(&read_global(&places).unwrap()).unwrap();
    assert_eq!(changes.get("split-right"), Some([Key::parse("ctrl-\\").unwrap()].as_slice()));
}

// Break: the first change fails for want of the folder, or the file is open to others.
#[test]
fn the_first_write_makes_the_folder_and_a_private_file() {
    let dir = tempfile::tempdir().unwrap();
    let places = Places::at(&dir.path().join("not-yet"));
    write(&places, &[edit("r0", &["f1"])]).unwrap();
    assert_eq!(text(&places), format!("{HEAD}linux.r0 = f1\n"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &std::path::Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(places.state()), 0o700);
        assert_eq!(mode(&places.state().join("keys")), 0o600);
    }
}

// Break: a writer builds on what it read before the lock, and another writer's line is gone.
#[test]
fn writers_at_the_same_time_lose_no_line() {
    let dir = tempfile::tempdir().unwrap();
    let places = Places::at(dir.path());
    thread::scope(|scope| {
        for row in &ROWS[..8] {
            let places = &places;
            scope.spawn(move || {
                for key in ["f1", "f2", "f3", "f4", "f5"] {
                    write(places, &[edit(row, &[key])]).unwrap();
                }
            });
        }
    });
    let changes = table().read(&read_global(&places).unwrap()).unwrap();
    assert_eq!(changes.rows().collect::<Vec<_>>(), &ROWS[..8]);
    for row in &ROWS[..8] {
        assert_eq!(changes.get(row), Some([Key::parse("f5").unwrap()].as_slice()), "{row}");
    }
}

// Break: two windows that give one key to two rows leave a file that is refused, or both rows act on the key.
#[test]
fn one_key_given_to_two_rows_by_two_writers_reads_and_one_row_has_it() {
    let dir = tempfile::tempdir().unwrap();
    let places = Places::at(dir.path());
    write(&places, &[edit("r1", &["f1"])]).unwrap();
    write(&places, &[edit("r0", &["f1"])]).unwrap();
    let levels = Levels { global: table().read(&read_global(&places).unwrap()).unwrap(), ..Levels::default() };
    let held = |row| table().keys(row, &levels, Level::Project).0.len();
    assert_eq!((held("r0"), held("r1")), (1, 0));
}

// Break: looking, or resetting what was never changed, creates a file.
#[test]
fn an_edit_that_would_only_create_an_empty_file_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let places = Places::at(dir.path());
    for edits in [vec![], vec![removal("r0")]] {
        write(&places, &edits).unwrap();
        assert!(!places.state().join("keys").exists(), "{edits:?}");
    }
}

// Break: a file that is not lines is overwritten and lost, or blocks every later change.
#[test]
fn a_file_that_is_not_lines_is_set_aside() {
    let (_dir, places) = state_with("<<<<<<< HEAD\nlinux.r0 = f1\n");
    let before = text(&places);
    write(&places, &[edit("r1", &["f2"])]).unwrap();
    assert_eq!(text(&places), format!("{HEAD}linux.r1 = f2\n"));
    let names = names(&places);
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names[1].starts_with("keys.unreadable-"), "{names:?}");
    assert_eq!(fs::read_to_string(places.state().join(&names[1])).unwrap(), before);
}

// Break: one bad line costs all the others, or stays and keeps the level unused; a copy is made for it.
#[test]
fn a_refused_line_goes_with_the_next_edit_and_only_it() {
    let line = |row: usize| format!("linux.r{row} = f{}\n", row + 1);
    let lines: String = (0..10).map(|row| if row == 4 { "linux.r4 = nosuchkey\n".into() } else { line(row) }).collect();
    let good = |edited: usize| -> String { (0..10).filter(|row| *row != 4 && *row != edited).map(line).collect() };

    for edited in [0, 4] {
        let (_dir, places) = state_with(&lines);
        write(&places, &[edit(ROWS[edited], &["f12"])]).unwrap();
        let written = text(&places);
        let mut kept: Vec<&str> = written.strip_prefix(HEAD).unwrap().lines().collect();
        kept.sort();
        let mut expected: Vec<String> = good(edited).lines().map(str::to_string).collect();
        expected.push(format!("linux.r{edited} = f12"));
        expected.sort();
        assert_eq!(kept, expected, "r{edited}");
        assert_eq!(names(&places), ["keys"]);
        assert!(table().read(&read_global(&places).unwrap()).is_ok());
    }
}

// Break: a writer waits for ever for a lock that another window holds, or writes without it.
#[test]
fn a_lock_that_is_not_free_in_time_leaves_the_file() {
    let (dir, places) = state_with("linux.r0 = f1\n");
    let lock = File::create(dir.path().join("keys.lock")).unwrap();
    lock.lock().unwrap();
    let error = write_global(&places, &table(), &[edit("r0", &["f2"])], Instant::now()).unwrap_err();
    assert_eq!(error, KeysError::Lock { path: places.state().join("keys") });
    assert_eq!(text(&places), format!("{HEAD}linux.r0 = f1\n"));
}

// Break: a link at the file is written through, and a file elsewhere changes.
#[test]
#[cfg(unix)]
fn a_link_at_the_file_is_replaced_and_its_target_left() {
    let (target_dir, target) = state_with("linux.r0 = f1\n");
    let dir = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(target_dir.path().join("keys"), dir.path().join("keys")).unwrap();
    let places = Places::at(dir.path());
    write(&places, &[edit("r1", &["f2"])]).unwrap();
    assert_eq!(text(&target), format!("{HEAD}linux.r0 = f1\n"));
    assert_eq!(text(&places), format!("{HEAD}linux.r0 = f1\nlinux.r1 = f2\n"));
    assert!(!fs::symlink_metadata(places.state().join("keys")).unwrap().is_symlink());
}

// Break: a link at the lock is followed, and opening it creates a file elsewhere.
#[test]
#[cfg(unix)]
fn a_link_at_the_lock_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let target = elsewhere.path().join("made");
    std::os::unix::fs::symlink(&target, dir.path().join("keys.lock")).unwrap();
    let places = Places::at(dir.path());
    assert!(matches!(write(&places, &[edit("r0", &["f1"])]), Err(KeysError::File(_))));
    assert!(!target.exists());
    assert!(!places.state().join("keys").exists());
}

// Break: the line of a row that merely loses a key is rebuilt from what the window showed, the defaults, and a key the
// user gave it is gone for good.
#[test]
fn a_refused_file_keeps_the_line_of_a_row_that_loses_a_key_less_that_key() {
    let lines = "linux.r0 = ctrl-k, f5\nlinux.r1 = super-j\nlinux.r2 = f5\nlinux.r9 = nosuchkey\n";
    let (_dir, places) = state_with(lines);
    let edits =
        [edit("r3", &["f5"]), loser("r0", &[], &["f5"]), loser("r1", &[], &["f5"]), loser("r2", &["f6"], &["f5"])];
    write(&places, &edits).unwrap();
    let written = text(&places);
    let mut kept: Vec<&str> = written.strip_prefix(HEAD).unwrap().lines().collect();
    kept.sort();
    assert_eq!(kept, ["linux.r0 = ctrl-k", "linux.r1 = super-j", "linux.r2 = ", "linux.r3 = f5"]);
}

// Break: the undo of a change after a refused file knows only the defaults and cannot bring the good lines back.
#[test]
fn the_good_lines_of_the_edited_rows_of_a_refused_file_are_answered() {
    let good = "linux.r0 = ctrl-k\nlinux.r1 = f2\nlinux.r2 = f3\n";
    let (_dir, places) = state_with(&format!("{good}linux.r9 = nosuchkey\n"));
    let edits = [edit("r0", &["f9"]), loser("r1", &[], &["f9"]), removal("r2"), removal("r3")];
    let were = write(&places, &edits).unwrap();
    assert_eq!(were, [edit("r0", &["ctrl-k"]), edit("r1", &["f2"]), edit("r2", &["f3"])]);
    write(&places, &were).unwrap();
    let levels = Levels { global: table().read(&read_global(&places).unwrap()).unwrap(), ..Levels::default() };
    for (row, key) in [("r0", "ctrl-k"), ("r1", "f2"), ("r2", "f3")] {
        assert_eq!(levels.global.get(row), Some([Key::parse(key).unwrap()].as_slice()), "{row}");
    }
    assert_eq!(write(&places, &[edit("r0", &["f9"])]).unwrap(), [], "the file reads: the window knows its values");
}

// Break: a reset of every row leaves the line of a row because the file was refused.
#[test]
fn a_reset_of_all_rows_of_a_refused_file_removes_their_lines() {
    let (_dir, places) = state_with("linux.r0 = f1\nlinux.r1 = nosuchkey\nmacos.r0 = cmd-a\n");
    write(&places, &ROWS.map(removal)).unwrap();
    assert_eq!(text(&places), format!("{HEAD}macos.r0 = cmd-a\n"));
}

// Break: a crafted file with one name many thousand times holds the lock for minutes.
#[test]
fn a_file_of_repeated_names_is_written_in_time() {
    let lines = "linux.r0 = f4\n".repeat(32_000) + &"a =\n".repeat(130_000);
    let (_dir, places) = state_with(&lines);
    let start = Instant::now();
    write(&places, &[edit("r1", &["f1"])]).unwrap();
    assert!(start.elapsed() < Duration::from_secs(20), "{:?}", start.elapsed());
}

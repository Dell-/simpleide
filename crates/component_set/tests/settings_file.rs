//! The settings file, with scratch folders only.
use std::fs;
use std::path::Path;

use component_set::Choices;
use component_set::settings::{self, Settings};

fn dir_entries(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

// Break: the round trip loses a choice, or writes another format (`format = 1`, `<id> = off`, id order). A bug.
#[test]
fn a_saved_file_reads_back_to_the_same_choices() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("components");
    let s = Settings::default().with_choices(Choices::off(&["b", "a"]));
    settings::save(&path, &s).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "format = 1\na = off\nb = off\n");
    assert_eq!(settings::load(&path).unwrap().choices(), &Choices::off(&["a", "b"]));
    assert_eq!(dir_entries(dir.path()), ["components"], "no temporary file is left behind");
}

// Break: a save drops another version's unknown lines or ids, moves them, or keeps the off line of an id
// that was switched on. A bug.
#[test]
fn a_save_keeps_unknown_lines_and_ids_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("components");
    fs::write(&path, "# my note\nformat = 1\nfuture = yes\nb = off\nghost = off\nweird line\n").unwrap();
    let loaded = settings::load(&path).unwrap();
    assert_eq!(loaded.choices(), &Choices::off(&["b", "ghost"]));
    // b is switched on, a is switched off; ghost (an id this build lacks) is not touched.
    settings::save(&path, &loaded.with_choices(Choices::off(&["ghost", "a"]))).unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "# my note\nformat = 1\nfuture = yes\nghost = off\nweird line\na = off\n"
    );
}

// Break: an unreadable file is read as "all on" without an error, or the failed read rewrites the file. A bug.
#[test]
fn an_unreadable_file_is_an_error_and_stays_untouched() {
    let dir = tempfile::tempdir().unwrap();
    for (name, bytes) in [
        ("garbage", vec![0xffu8, 0xfe, 0x00, 0x80, b'\n']),
        ("wrong-format", b"format = 2\nb = off\n".to_vec()),
    ] {
        let path = dir.path().join(name);
        fs::write(&path, &bytes).unwrap();
        assert!(settings::load(&path).is_err(), "{name} must be an error");
        assert_eq!(fs::read(&path).unwrap(), bytes, "{name} is left as it was");
    }
    assert_eq!(dir_entries(dir.path()), ["garbage", "wrong-format"]);
    // The same reader accepts a good file next to them (an always-failing reader is not "unreadable-file handling").
    let good = dir.path().join("good");
    fs::write(&good, "format = 1\na = off\n").unwrap();
    assert_eq!(settings::load(&good).unwrap().choices(), &Choices::off(&["a"]));
}

// Break: the file is written in place, so a failed write truncates or half-writes the old one. A bug.
#[test]
fn a_failed_save_leaves_the_old_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("components");
    fs::write(&path, "format = 1\nb = off\n").unwrap();
    // The target is a folder: the rename cannot succeed, whatever the user running the test.
    let target = dir.path().join("as-folder");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("inner"), "x").unwrap();
    let s = Settings::default().with_choices(Choices::off(&["a"]));
    assert!(settings::save(&target, &s).is_err());
    assert_eq!(dir_entries(&target), ["inner"]);
    assert_eq!(dir_entries(dir.path()), ["as-folder", "components"], "no temporary file is left behind");
    // A save that can succeed replaces the old file whole (an always-failing save is not "failure handling").
    settings::save(&path, &s).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "format = 1\na = off\n");

    // A folder that cannot be written (skipped visibly when the user is root, who can write anywhere).
    use std::os::unix::fs::PermissionsExt;
    let ro = tempfile::tempdir().unwrap();
    let p = ro.path().join("components");
    fs::write(&p, "format = 1\nb = off\n").unwrap();
    fs::set_permissions(ro.path(), fs::Permissions::from_mode(0o555)).unwrap();
    if fs::write(ro.path().join("probe"), "x").is_ok() {
        eprintln!("SKIPPED read-only part of a_failed_save_leaves_the_old_file: the user can write to a 0555 folder");
    } else {
        assert!(settings::save(&p, &s).is_err());
        assert_eq!(fs::read_to_string(&p).unwrap(), "format = 1\nb = off\n");
    }
    fs::set_permissions(ro.path(), fs::Permissions::from_mode(0o755)).unwrap();
}

// Break: a first launch writes a settings file the user never asked for, or a file with nothing the set
// understands is an error / is rewritten. A bug.
#[test]
fn a_missing_file_or_one_with_only_unknown_lines_means_every_part_on_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("components");
    let s = settings::load(&missing).unwrap();
    assert_eq!(s.choices(), &Choices::all_on());
    assert_eq!(dir_entries(dir.path()), Vec::<String>::new(), "no file is created");

    let unknown = dir.path().join("other");
    fs::write(&unknown, "# only a note\nhello world\n").unwrap();
    let s = settings::load(&unknown).unwrap();
    assert_eq!(s.choices(), &Choices::all_on());
    assert_eq!(fs::read_to_string(&unknown).unwrap(), "# only a note\nhello world\n");
    assert_eq!(dir_entries(dir.path()), ["other"]);
}

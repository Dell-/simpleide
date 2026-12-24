//! `save` on Windows: the replace keeps what belongs to the file, and a refused one leaves the old file whole.
#![cfg(windows)]

use std::fs::{self, OpenOptions};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use editor::disk::Seen;
use editor::file::{self, Opened};
use editor::save::{Base, SaveMode, SaveReason, save};

const HIDDEN: u32 = 0x2;
const SHARE_READ: u32 = 0x1;
const SHARE_WRITE: u32 = 0x2;

fn seen(path: &Path) -> Seen {
    match file::open(path) {
        Ok(Opened::Text { seen, .. }) => seen,
        other => panic!("expected text, got {other:?}"),
    }
}

fn old_file(dir: &tempfile::TempDir) -> (PathBuf, Seen) {
    let path = dir.path().join("\u{444}\u{430}\u{439}\u{43B}.txt");
    fs::write(&path, "old bytes").unwrap();
    let seen = seen(&path);
    (path, seen)
}

/// The old bytes, and no temporary or set-aside file beside them.
fn assert_untouched(path: &Path) {
    assert_eq!(fs::read(path).unwrap(), b"old bytes");
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1, "a file is left beside the target");
}

// Breaks: every save of an existing file fails; what `save` returns is not the file on disk, so the next save
// asks about a change nobody made. Bugs.
#[test]
fn an_existing_file_is_saved_twice_in_a_row() {
    let dir = tempfile::tempdir().unwrap();
    let (path, first) = old_file(&dir);
    let second = save(&path, b"new", Base::Seen(first), SaveMode::Checked).unwrap();
    let read = seen(&path);
    assert_eq!((&second.stamp, second.hash), (&read.stamp, read.hash));
    save(&path, b"newer", Base::Seen(second), SaveMode::Checked).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"newer");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn a_file_that_is_gone_is_written_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("new.txt");
    save(&path, b"new", Base::Gone, SaveMode::Checked).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"new");
}

// Breaks: the file's own attributes are lost at the first save. A bug.
#[test]
fn a_hidden_file_stays_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hidden.txt");
    fs::write(&path, "old bytes").unwrap();
    assert!(std::process::Command::new("attrib").arg("+h").arg(&path).status().unwrap().success());
    assert_ne!(fs::metadata(&path).unwrap().file_attributes() & HIDDEN, 0);
    save(&path, b"new", Base::Seen(seen(&path)), SaveMode::Checked).unwrap();
    assert_ne!(fs::metadata(&path).unwrap().file_attributes() & HIDDEN, 0);
}

/// The entries of the file's access list that it does not have from its folder, as `icacls` prints them.
fn own_entries(path: &Path) -> Vec<String> {
    let out = std::process::Command::new("icacls").arg(path).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8_lossy(&out.stdout).replace(&*path.to_string_lossy(), "");
    text.lines().map(str::trim).filter(|line| line.contains(":(") && !line.contains("(I)")).map(str::to_string).collect()
}

// Breaks: the file is replaced by a plain rename or without its access list, so a restricted file gets the rights of
// its folder at the first save. A bug. Wine keeps no access lists.
#[test]
fn the_access_list_stays() {
    let dir = tempfile::tempdir().unwrap();
    // `icacls` prints in the console's code page: an ASCII name.
    let path = dir.path().join("own.txt");
    fs::write(&path, "old bytes").unwrap();
    let made_with = own_entries(&path);
    // `S-1-1-0` is Everyone, in any language of the system.
    let granted = std::process::Command::new("icacls").arg(&path).args(["/grant", "*S-1-1-0:(RX)"]).status().unwrap();
    assert!(granted.success());
    let before = own_entries(&path);
    // A new file may have entries of its own (on GitHub's runner it does), so a file that lost its list has them too.
    let added: Vec<_> = before.iter().filter(|entry| !made_with.contains(entry)).collect();
    assert_eq!(added.len(), 1, "{made_with:?}, then {before:?}");
    save(&path, b"new", Base::Seen(seen(&path)), SaveMode::Checked).unwrap();
    let after = own_entries(&path);
    assert!(before.iter().all(|entry| after.contains(entry)), "{before:?}, then {after:?}");
}

// Breaks: the file's alternate streams (a download's mark, a program's notes) are lost at the first save. A bug.
#[test]
fn an_alternate_stream_stays() {
    let dir = tempfile::tempdir().unwrap();
    let (path, seen) = old_file(&dir);
    let mut stream = path.clone().into_os_string();
    stream.push(":note");
    fs::write(&stream, "kept").unwrap();
    let saved = save(&path, b"new", Base::Seen(seen), SaveMode::Overwrite).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"new");
    assert_eq!(saved.stamp, self::seen(&path).stamp, "the next save would ask about a change nobody made");
    assert_eq!(fs::read(&stream).unwrap(), b"kept");
}

// Breaks: a path over 260 characters opens and cannot be saved. A bug.
#[test]
fn a_file_at_a_long_path_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("a".repeat(100)).join("b".repeat(100)).join("c".repeat(100));
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("f.txt");
    fs::write(&path, "old bytes").unwrap();
    save(&path, b"new", Base::Seen(seen(&path)), SaveMode::Checked).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"new");
}

#[test]
fn a_read_only_file_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (path, seen) = old_file(&dir);
    let mut permissions = fs::metadata(&path).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions.clone()).unwrap();
    let got = save(&path, b"new", Base::Seen(seen), SaveMode::Overwrite);
    assert_eq!(got.unwrap_err().reason, SaveReason::PermissionDenied);
    assert_untouched(&path);
    permissions.set_readonly(false);
    fs::set_permissions(&path, permissions).unwrap();
}

// Breaks: a file another program holds is lost, half replaced, or its refusal is told as a success. A bug.
#[test]
fn a_file_another_program_holds_is_refused_and_stays_whole() {
    let dir = tempfile::tempdir().unwrap();
    let (path, seen) = old_file(&dir);
    let held = OpenOptions::new().read(true).share_mode(SHARE_READ | SHARE_WRITE).open(&path).unwrap();
    save(&path, b"new", Base::Seen(seen.clone()), SaveMode::Checked).unwrap_err();
    assert_untouched(&path);
    drop(held);
    save(&path, b"new", Base::Seen(seen), SaveMode::Checked).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"new");
}

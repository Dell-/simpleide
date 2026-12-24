//! `editor::save` on real files in temporary folders (public API only). The hook tests are
//! the unit tests in `src/save_tests.rs`. No test waits for the clock: modified times are set with `set_modified`.
#![cfg(unix)]

mod common;

use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::Path;
use std::sync::{Arc, Barrier, mpsc};
use std::time::{Duration, SystemTime};

use common::{is_root, names, seen_of, set_modified, stamp_of, write};
use editor::disk::{self, Seen};
use editor::file::{self, Opened};
use editor::save::{Base, SaveError, SaveMode, SaveReason, save};

/// A file written 10 s ago (outside the racy window) and opened.
fn old_file(dir: &Path, name: &str, bytes: &[u8]) -> (std::path::PathBuf, Seen) {
    let path = write(dir, name, bytes);
    set_modified(&path, SystemTime::now() - Duration::from_secs(10));
    let seen = seen_of(&path);
    (path, seen)
}

fn reason(r: Result<Seen, SaveError>) -> SaveReason {
    r.expect_err("expected the save to fail").reason
}

// Break: a stamp read before the rename, or a hash of other bytes, so the own write looks like a change on disk;
// the bytes not written as given. A bug.
#[test]
fn a_save_writes_the_bytes_and_returns_the_seen_of_the_file_it_wrote() {
    let dir = tempfile::tempdir().unwrap();
    let (path, seen) = old_file(dir.path(), "a.txt", b"old");
    let got = save(&path, b"new text\n", Base::Seen(seen), SaveMode::Checked).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"new text\n");
    assert_eq!(got.stamp, stamp_of(&path));
    assert_eq!(got.hash, seen_of(&path).hash);
    assert!(!disk::changed(&path, &got, &stamp_of(&path)).unwrap(), "the own save must not look like a change");
    // The returned Seen is the next base: a second save of the same bytes writes the same file.
    let again = save(&path, b"new text\n", Base::Seen(got), SaveMode::Checked).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"new text\n");
    assert_eq!(again.hash, seen_of(&path).hash);
    assert_eq!(names(dir.path()), ["a.txt"]);
}

// Break: the atomic replace creating the new file with mode 0644 (a script loses its x bit). A bug.
#[test]
fn the_mode_survives_a_save() {
    let dir = tempfile::tempdir().unwrap();
    let (path, seen) = old_file(dir.path(), "run.sh", b"#!/bin/sh\n");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    save(&path, b"#!/bin/sh\necho\n", Base::Seen(seen), SaveMode::Checked).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().mode() & 0o7777, 0o755);
    let (p2, s2) = old_file(dir.path(), "ro.txt", b"x");
    fs::set_permissions(&p2, fs::Permissions::from_mode(0o640)).unwrap();
    save(&p2, b"y", Base::Seen(s2), SaveMode::Overwrite).unwrap();
    assert_eq!(fs::metadata(&p2).unwrap().mode() & 0o7777, 0o640);
}

// Break: the owner / group of the file not kept (a file of a shared group moves to the user's own group). A bug.
// Visibly skipped where the user has no second group to move the file to.
#[test]
fn the_group_survives_a_save() {
    let out = std::process::Command::new("id").arg("-G").output().unwrap();
    let groups: Vec<u32> =
        String::from_utf8_lossy(&out.stdout).split_whitespace().filter_map(|g| g.parse().ok()).collect();
    let dir = tempfile::tempdir().unwrap();
    let (path, seen) = old_file(dir.path(), "g.txt", b"old");
    let current = fs::metadata(&path).unwrap().gid();
    let Some(other) = groups.into_iter().find(|g| *g != current) else {
        common::skipped("the_group_survives_a_save", "the user has no second group");
        return;
    };
    std::os::unix::fs::chown(&path, None, Some(other)).unwrap();
    save(&path, b"new", Base::Seen(seen), SaveMode::Overwrite).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().gid(), other);
}

// Break: the rename replacing the link by a regular file (a link or a link to a link not followed). A bug.
#[test]
fn a_link_stays_a_link_and_its_target_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let (real, seen) = old_file(dir.path(), "real.txt", b"old");
    let link = dir.path().join("link");
    symlink("real.txt", &link).unwrap(); // a relative link
    let link2 = dir.path().join("link2");
    symlink(&link, &link2).unwrap(); // a link to a link
    save(&link, b"via link", Base::Seen(seen.clone()), SaveMode::Checked).unwrap();
    assert_eq!(fs::read(&real).unwrap(), b"via link");
    assert_eq!(fs::read_link(&link).unwrap(), Path::new("real.txt"));
    let seen2 = seen_of(&real);
    save(&link2, b"via two links", Base::Seen(seen2), SaveMode::Checked).unwrap();
    assert_eq!(fs::read(&real).unwrap(), b"via two links");
    assert_eq!(fs::read_link(&link2).unwrap(), link);
    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    assert_eq!(names(dir.path()), ["link", "link2", "real.txt"]);
}

// Break: a dangling link failing for good, or `Seen` writing a file that is gone; the link replaced by a file. A bug.
#[test]
fn a_link_whose_file_is_gone_is_the_missing_target() {
    let dir = tempfile::tempdir().unwrap();
    let (_, seen) = old_file(dir.path(), "other.txt", b"x");
    let link = dir.path().join("dangling");
    symlink("missing.txt", &link).unwrap();
    assert_eq!(reason(save(&link, b"t", Base::Seen(seen), SaveMode::Checked)), SaveReason::ChangedOnDisk);
    assert!(!dir.path().join("missing.txt").exists());
    save(&link, b"written again", Base::Gone, SaveMode::Checked).unwrap();
    assert_eq!(fs::read(dir.path().join("missing.txt")).unwrap(), b"written again");
    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    assert_eq!(names(dir.path()), ["dangling", "missing.txt", "other.txt"]);
}

// Break: a link into a folder that is gone creating folders or failing with another reason. A bug.
#[test]
fn a_link_whose_folder_is_gone_is_folder_gone() {
    let dir = tempfile::tempdir().unwrap();
    let link = dir.path().join("deep");
    symlink("nodir/x.txt", &link).unwrap();
    for mode in [SaveMode::Checked, SaveMode::Overwrite] {
        assert_eq!(reason(save(&link, b"t", Base::Gone, mode)), SaveReason::FolderGone);
    }
    assert_eq!(names(dir.path()), ["deep"]);
}

// Break: writing in place when the folder refuses (a half-saved file), a temporary file left, the wrong reason. A bug.
#[test]
fn a_folder_that_cannot_be_written_refuses_and_changes_nothing() {
    if is_root() {
        common::skipped(
            "a_folder_that_cannot_be_written_refuses_and_changes_nothing",
            "running as root, the mode refuses nothing",
        );
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("ro");
    fs::create_dir(&sub).unwrap();
    let (path, seen) = old_file(&sub, "f.txt", b"old bytes");
    fs::set_permissions(&sub, fs::Permissions::from_mode(0o555)).unwrap();
    let got = save(&path, b"new bytes", Base::Seen(seen), SaveMode::Checked);
    let listing = names(&sub);
    let bytes = fs::read(&path).unwrap();
    fs::set_permissions(&sub, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(reason(got), SaveReason::PermissionDenied);
    assert_eq!(bytes, b"old bytes");
    assert_eq!(listing, ["f.txt"]);
}

// Break: writing into the shared inode, so the other link changes under its reader (a save detaches the
// hard link, on purpose).
#[test]
fn a_second_hard_link_keeps_the_old_text() {
    let dir = tempfile::tempdir().unwrap();
    let (a, seen) = old_file(dir.path(), "a.txt", b"old");
    let b = dir.path().join("b.txt");
    fs::hard_link(&a, &b).unwrap();
    save(&a, b"new", Base::Seen(seen), SaveMode::Checked).unwrap();
    assert_eq!(fs::read(&a).unwrap(), b"new");
    assert_eq!(fs::read(&b).unwrap(), b"old");
}

// Break (each row its own file): no guard; a guard that only compares lengths; Overwrite refusing; a deleted then
// recreated file overwritten by a stale tab. A bug.
#[test]
fn checked_refuses_a_same_length_rewrite_inside_the_racy_window() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "racy.txt", b"aaaa"); // modified now: inside the window
    let seen = seen_of(&path);
    fs::write(&path, b"bbbb").unwrap(); // same length, same inode
    set_modified(&path, seen.stamp.modified); // the stamps are equal; only the content differs
    assert_eq!(stamp_of(&path), seen.stamp);
    assert_eq!(reason(save(&path, b"mine", Base::Seen(seen.clone()), SaveMode::Checked)), SaveReason::ChangedOnDisk);
    assert_eq!(fs::read(&path).unwrap(), b"bbbb");
    assert_eq!(names(dir.path()), ["racy.txt"]);
    save(&path, b"mine", Base::Seen(seen), SaveMode::Overwrite).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"mine");
}

#[test]
fn checked_refuses_a_changed_target_and_overwrite_writes() {
    let dir = tempfile::tempdir().unwrap();
    let (path, seen) = old_file(dir.path(), "ch.txt", b"old");
    fs::write(&path, b"someone else's longer text").unwrap();
    assert_eq!(reason(save(&path, b"mine", Base::Seen(seen.clone()), SaveMode::Checked)), SaveReason::ChangedOnDisk);
    assert_eq!(fs::read(&path).unwrap(), b"someone else's longer text");
    assert_eq!(names(dir.path()), ["ch.txt"]);
    save(&path, b"mine", Base::Seen(seen), SaveMode::Overwrite).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"mine");
}

#[test]
fn checked_refuses_a_missing_target_and_overwrite_writes_it() {
    let dir = tempfile::tempdir().unwrap();
    let (path, seen) = old_file(dir.path(), "gone.txt", b"old");
    fs::remove_file(&path).unwrap();
    assert_eq!(reason(save(&path, b"mine", Base::Seen(seen.clone()), SaveMode::Checked)), SaveReason::ChangedOnDisk);
    assert!(!path.exists());
    save(&path, b"mine", Base::Seen(seen), SaveMode::Overwrite).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"mine");
}

#[test]
fn checked_with_gone_refuses_a_target_that_is_back_and_overwrite_writes() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "back.txt", b"recreated elsewhere");
    assert_eq!(reason(save(&path, b"stale tab", Base::Gone, SaveMode::Checked)), SaveReason::ChangedOnDisk);
    assert_eq!(fs::read(&path).unwrap(), b"recreated elsewhere");
    assert_eq!(names(dir.path()), ["back.txt"]);
    save(&path, b"stale tab", Base::Gone, SaveMode::Overwrite).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"stale tab");
}

// Break: a save after an external delete failing for good; a folder created for a target whose folder is gone. A bug.
#[test]
fn gone_and_missing_writes_the_file_again_and_gone_folder_creates_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("again.txt");
    let got = save(&path, b"back", Base::Gone, SaveMode::Checked).unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"back");
    assert_eq!(got.stamp, stamp_of(&path));
    assert_eq!(got.hash, seen_of(&path).hash);
    assert!(matches!(file::open(&path), Ok(Opened::Text { .. })));
    let lost = dir.path().join("lost").join("f.txt");
    assert_eq!(reason(save(&lost, b"t", Base::Gone, SaveMode::Checked)), SaveReason::FolderGone);
    assert_eq!(names(dir.path()), ["again.txt"]);
}

// Break: removing a directory (or replacing it) when the target became a folder. A bug.
#[test]
fn a_target_replaced_by_a_folder_is_an_error_and_the_folder_stays() {
    let dir = tempfile::tempdir().unwrap();
    let (path, seen) = old_file(dir.path(), "was_file", b"old");
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    fs::write(path.join("inner.txt"), b"inner").unwrap();
    for (base, mode) in
        [(Base::Seen(seen), SaveMode::Checked), (Base::Gone, SaveMode::Checked), (Base::Gone, SaveMode::Overwrite)]
    {
        assert_eq!(save(&path, b"t", base, mode).unwrap_err().reason, SaveReason::Other(ErrorKind::IsADirectory));
        assert_eq!(fs::read(path.join("inner.txt")).unwrap(), b"inner");
        assert_eq!(names(dir.path()), ["was_file"]);
        assert_eq!(names(&path), ["inner.txt"]);
    }
}

// Break: a shared temporary name (two saves in one folder clobber each other). A bug.
#[test]
fn two_saves_in_one_folder_at_once_both_land_whole() {
    const ROUNDS: u32 = 50;
    let dir = tempfile::tempdir().unwrap();
    let barrier = Arc::new(Barrier::new(2));
    let (tx, rx) = mpsc::channel();
    for name in ["one.txt", "two.txt"] {
        let (path, barrier, tx) = (dir.path().join(name), barrier.clone(), tx.clone());
        std::thread::spawn(move || {
            for round in 0..ROUNDS {
                barrier.wait();
                let bytes = format!("{name} round {round} {}", "x".repeat(20_000)).into_bytes();
                let result = save(&path, &bytes, Base::Gone, SaveMode::Overwrite)
                    .map_err(|e| format!("{name} round {round}: {e:?}"))
                    .and_then(|_| {
                        if fs::read(&path).unwrap() == bytes {
                            Ok(())
                        } else {
                            Err(format!("{name} round {round}: bytes differ"))
                        }
                    });
                let failed = result.is_err();
                if tx.send(result).is_err() || failed {
                    return;
                }
            }
        });
    }
    // A save syncs the disk, which takes a second each on a slow one: the bound is on each save, not on all of them.
    for _ in 0..2 * ROUNDS {
        rx.recv_timeout(Duration::from_secs(10)).expect("no save finished in 10 s").unwrap();
    }
    assert_eq!(names(dir.path()), ["one.txt", "two.txt"]);
}

// Break: a folder further up that cannot be searched told as a folder that is gone. A bug.
#[test]
fn a_folder_above_that_cannot_be_searched_is_a_refused_permission() {
    if is_root() {
        common::skipped("a_folder_above_that_cannot_be_searched_is_a_refused_permission", "root searches any folder");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let above = dir.path().join("above");
    fs::create_dir_all(above.join("src")).unwrap();
    let (path, seen) = old_file(&above.join("src"), "a.txt", b"old");
    fs::set_permissions(&above, fs::Permissions::from_mode(0o600)).unwrap();
    let got = save(&path, b"new", Base::Seen(seen), SaveMode::Checked);
    fs::set_permissions(&above, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(reason(got), SaveReason::PermissionDenied);
    assert_eq!(fs::read(&path).unwrap(), b"old");
}

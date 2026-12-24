//! Unit tests of `save` that need the test hook (`save::hook`): every failure path removes its temporary file,
//! and the kill tests. Registered in `save.rs` by `#[cfg(test)] #[path = "save_tests.rs"] mod save_tests;`.
//! The kill tests re-run this test binary: the child is the test `kill_child`, which does nothing unless the
//! environment variable `SAVE_KILL_CHILD` ("<kind>:<folder>") is set.
#![cfg(unix)]

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant, SystemTime};

use super::hook::{self, Step};
use super::*;
use crate::file::{self, Opened};

fn names(dir: &Path) -> Vec<String> {
    let mut all: Vec<String> =
        fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    all.sort();
    all
}

/// A file 10 s old with `bytes`, opened.
fn old_file(dir: &Path, bytes: &[u8]) -> (PathBuf, Seen) {
    let path = dir.join("f.txt");
    fs::write(&path, bytes).unwrap();
    let f = fs::File::options().write(true).open(&path).unwrap();
    f.set_times(fs::FileTimes::new().set_modified(SystemTime::now() - Duration::from_secs(10))).unwrap();
    match file::open(&path) {
        Ok(Opened::Text { seen, .. }) => (path, seen),
        other => panic!("expected text, got {other:?}"),
    }
}

fn fail_at(step: Step, kind: io::ErrorKind) {
    hook::set(Some(Box::new(move |s| if s == step { Err(io::Error::from(kind)) } else { Ok(()) })));
}

// Break: a failure path that leaves `.<name>.<pid>.<n>.save` behind or touches the target. A bug. One row per
// injection point; the full disk is the first row and has its own reason.
#[test]
fn every_failure_path_removes_the_temporary_file() {
    let rows = [
        (Step::Write, io::ErrorKind::StorageFull, Some(SaveReason::DiskFull)),
        (Step::Write, io::ErrorKind::PermissionDenied, Some(SaveReason::PermissionDenied)),
        (Step::SyncFile, io::ErrorKind::Other, None),
        (Step::Rename, io::ErrorKind::Other, None),
        (Step::Rename, io::ErrorKind::StorageFull, Some(SaveReason::DiskFull)),
    ];
    for (step, kind, expected) in rows {
        let dir = tempfile::tempdir().unwrap();
        let (path, seen) = old_file(dir.path(), b"old bytes");
        fail_at(step, kind);
        let got = save(&path, b"new bytes", Base::Seen(seen), SaveMode::Checked);
        hook::set(None);
        let err = got.expect_err(&format!("{step:?} {kind:?}: the save must fail"));
        if let Some(reason) = expected {
            assert_eq!(err.reason, reason, "{step:?} {kind:?}");
        }
        assert_eq!(fs::read(&path).unwrap(), b"old bytes", "{step:?}: the target must be untouched");
        assert_eq!(names(dir.path()), ["f.txt"], "{step:?} {kind:?}: a temporary file is left");
    }
}

// Break: the second stamp check missing or its failure leaving the temporary file: someone changes the target after the
// first check, before the rename. A bug.
#[test]
fn a_target_changed_after_the_first_check_is_refused_and_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (path, seen) = old_file(dir.path(), b"old bytes");
    let target = path.clone();
    hook::set(Some(Box::new(move |s| {
        if s == Step::Recheck {
            fs::write(&target, b"someone else wrote a longer text").unwrap();
        }
        Ok(())
    })));
    let got = save(&path, b"new bytes", Base::Seen(seen), SaveMode::Checked);
    hook::set(None);
    assert_eq!(got.expect_err("must refuse").reason, SaveReason::ChangedOnDisk);
    assert_eq!(fs::read(&path).unwrap(), b"someone else wrote a longer text");
    assert_eq!(names(dir.path()), ["f.txt"]);
}

// Break: the file of a save going on has a name that the file tree does not know (`file_tree`'s `is_own_save`), so its row
// blinks with every save.
#[test]
fn the_file_of_a_save_going_on_has_the_name_the_tree_leaves_out() {
    let dir = tempfile::tempdir().unwrap();
    let (path, seen) = old_file(dir.path(), b"old bytes");
    let (folder, found) = (dir.path().to_path_buf(), std::rc::Rc::new(std::cell::RefCell::new(Vec::new())));
    let during = found.clone();
    hook::set(Some(Box::new(move |s| {
        if s == Step::Write {
            *during.borrow_mut() = names(&folder);
        }
        Ok(())
    })));
    save(&path, b"new bytes", Base::Seen(seen), SaveMode::Checked).unwrap();
    hook::set(None);
    let found = found.borrow();
    let own = found.iter().find(|name| *name != "f.txt").expect("a save writes a file of its own");
    let number =
        own.strip_prefix(&format!(".f.txt.{}.", std::process::id())).and_then(|rest| rest.strip_suffix(".save"));
    assert!(number.is_some_and(|number| number.parse::<u64>().is_ok()), "{own}");
}

// Break: a file made read-only while its new bytes were being written is replaced all the same.
#[cfg(unix)]
#[test]
fn a_target_made_read_only_during_the_write_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    if rustix::process::geteuid().is_root() {
        skipped("a_target_made_read_only_during_the_write_is_refused", "root may write a 0444 file");
        return;
    }
    for mode in [SaveMode::Checked, SaveMode::Overwrite] {
        let dir = tempfile::tempdir().unwrap();
        let (path, seen) = old_file(dir.path(), b"old bytes");
        let target = path.clone();
        hook::set(Some(Box::new(move |s| {
            if s == Step::Write {
                fs::set_permissions(&target, fs::Permissions::from_mode(0o444))?;
            }
            Ok(())
        })));
        let got = save(&path, b"new bytes", Base::Seen(seen), mode);
        hook::set(None);
        assert_eq!(got.expect_err("must refuse").reason, SaveReason::PermissionDenied, "{mode:?}");
        assert_eq!(fs::read(&path).unwrap(), b"old bytes");
        assert_eq!(names(dir.path()), ["f.txt"]);
    }
}

// Break: the folder sync failing after the rename leaving a temporary file or reporting nothing. A bug.
#[test]
fn a_failed_folder_sync_is_an_error_and_leaves_no_temporary_file() {
    let dir = tempfile::tempdir().unwrap();
    let (path, seen) = old_file(dir.path(), b"old bytes");
    let reached = std::rc::Rc::new(std::cell::Cell::new(false));
    let flag = reached.clone();
    hook::set(Some(Box::new(move |s| {
        if s == Step::SyncFolder {
            flag.set(true);
            return Err(io::Error::from(io::ErrorKind::Other));
        }
        Ok(())
    })));
    let got = save(&path, b"new bytes", Base::Seen(seen), SaveMode::Checked);
    hook::set(None);
    assert!(reached.get(), "the folder sync must be a step of the save");
    assert!(got.is_err());
    assert_eq!(names(dir.path()), ["f.txt"]);
    let bytes = fs::read(&path).unwrap();
    assert!(bytes == b"old bytes" || bytes == b"new bytes", "a mixed file: {bytes:?}");
}

// ---- The kill tests ----

const BIG: usize = 4 * 1024 * 1024;

/// Kills the child on drop, so a failed assertion leaves no process.
struct Guard(Child);
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn spawn_child(kind: &str, dir: &Path) -> Guard {
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "save::save_tests::kill_child", "--nocapture", "--test-threads", "1"])
        .env("SAVE_KILL_CHILD", format!("{kind}:{}", dir.display()))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    Guard(child)
}

/// Waits (bounded by 10 s, a failure on the bound) for the marker file.
fn wait_for(marker: &Path) {
    let start = Instant::now();
    while !marker.exists() {
        assert!(start.elapsed() < Duration::from_secs(10), "the child never wrote {}", marker.display());
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The child process of the kill tests; a pass at once in a normal run.
#[test]
fn kill_child() {
    let Ok(spec) = std::env::var("SAVE_KILL_CHILD") else { return };
    let (kind, dir) = spec.split_once(':').unwrap();
    let (dir, marker) = (PathBuf::from(dir), PathBuf::from(dir).join("marker"));
    let target = dir.join("target.txt");
    let started = Instant::now();
    if kind == "stop" {
        // Stops after the temporary file is written and synced, before the rename.
        let m = marker.clone();
        hook::set(Some(Box::new(move |s| {
            if s == Step::Rename {
                fs::write(&m, b"here").unwrap();
                while started.elapsed() < Duration::from_secs(60) {
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
            Ok(())
        })));
        save(&target, &vec![b'b'; BIG], Base::Gone, SaveMode::Overwrite).unwrap();
    } else {
        fs::write(&marker, b"started").unwrap();
        let (a, b) = (vec![b'a'; BIG], vec![b'b'; BIG]);
        let mut round = 0;
        while started.elapsed() < Duration::from_secs(20) {
            let bytes = if round % 2 == 0 { &b } else { &a };
            save(&target, bytes, Base::Gone, SaveMode::Overwrite).unwrap();
            round += 1;
        }
    }
}

// Break: a write in place (the old bytes are gone when the child dies before the rename); a rename before the data is
// written. A bug.
#[test]
fn a_save_killed_before_the_rename_leaves_the_old_bytes_in_full() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("w");
    fs::create_dir(&work).unwrap();
    let target = work.join("target.txt");
    fs::write(&target, vec![b'a'; BIG]).unwrap();
    let mut child = spawn_child("stop", &work);
    wait_for(&work.join("marker"));
    child.0.kill().unwrap();
    child.0.wait().unwrap();
    assert!(fs::read(&target).unwrap() == vec![b'a'; BIG], "the target must hold the old bytes in full");
    // The next save in the folder works whatever the dead save left behind.
    save(&target, b"after", Base::Gone, SaveMode::Overwrite).expect("a later save must work");
    assert_eq!(fs::read(&target).unwrap(), b"after");
}

// Break: a write in place, or a rename before the sync (a mix of old and new after a kill at any moment). A bug.
// The kill moment (seeded, 0-50 ms after the child started) decides only how much of a save is covered.
#[test]
fn a_save_killed_at_any_moment_leaves_the_old_or_the_new_bytes_never_a_mix() {
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move || {
        seed ^= seed >> 12;
        seed ^= seed << 25;
        seed ^= seed >> 27;
        seed.wrapping_mul(0x2545_F491_4F6C_DD1D)
    };
    let dir = tempfile::tempdir().unwrap();
    for round in 0..30 {
        let work = dir.path().join(format!("r{round}"));
        fs::create_dir(&work).unwrap();
        let target = work.join("target.txt");
        fs::write(&target, vec![b'a'; BIG]).unwrap();
        let started = Instant::now();
        let mut child = spawn_child("loop", &work);
        wait_for(&work.join("marker"));
        std::thread::sleep(Duration::from_millis((next() >> 11) % 51));
        assert!(child.0.try_wait().unwrap().is_none(), "round {round}: the child died by itself (its save failed?)");
        child.0.kill().unwrap();
        child.0.wait().unwrap();
        assert!(started.elapsed() < Duration::from_secs(10), "round {round} took too long");
        let bytes = fs::read(&target).unwrap();
        let (all_a, all_b) = (bytes == vec![b'a'; BIG], bytes == vec![b'b'; BIG]);
        assert!(all_a || all_b, "round {round}: a mixed or short file ({} bytes)", bytes.len());
    }
}

// ---- The group of a file that belongs to another user ----

fn skipped(test: &str, reason: &str) {
    use std::io::Write;
    let line = format!("SKIPPED {test}: {reason}");
    eprintln!("{line}");
    if let Some(log) = std::env::var_os("SKIP_LOG") {
        let mut f = fs::File::options().append(true).create(true).open(log).unwrap();
        writeln!(f, "{line}").unwrap();
    }
}

/// A file (found by looking, never changed) owned by another user whose group is one the user belongs to: the state
/// in which `chown(uid, gid)` fails with EPERM as a whole while the group change alone is allowed.
fn foreign_file_in_my_group() -> Option<fs::Metadata> {
    use std::os::unix::fs::MetadataExt;
    let me = fs::metadata("/proc/self").ok()?.uid();
    let out = Command::new("id").arg("-G").output().ok()?;
    let groups: Vec<u32> =
        String::from_utf8_lossy(&out.stdout).split_whitespace().filter_map(|g| g.parse().ok()).collect();
    let mut todo: Vec<(PathBuf, u8)> =
        ["/", "/etc", "/usr", "/var", "/run", "/opt", "/srv", "/home", "/work", "/ccache", "/dev", "/mnt"]
            .iter()
            .map(|p| (PathBuf::from(p), 0))
            .collect();
    while let Some((dir, depth)) = todo.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten().take(400) {
            let Ok(meta) = fs::symlink_metadata(entry.path()) else { continue };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.uid() != me && groups.contains(&meta.gid()) && meta.gid() != 0 {
                return Some(meta);
            }
            if meta.is_dir() && depth < 2 {
                todo.push((entry.path(), depth + 1));
            }
        }
    }
    None
}

// Break: `chown(uid, gid)` tried as one call, its EPERM swallowed, so the group is never set although the process may
// set it (a teammate's group-writable file moves to the saver's own group and the teammate loses write access). A bug.
// Needs a file of another user in a group of this user; a visible SKIPPED where the machine has none.
#[test]
fn the_group_is_kept_when_the_owner_cannot_be_set() {
    use std::os::unix::fs::MetadataExt;
    let Some(original) = foreign_file_in_my_group() else {
        skipped("the_group_is_kept_when_the_owner_cannot_be_set", "no file of another user in a group of this user");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.save");
    let file = fs::File::create(&path).unwrap();
    crate::os::copy_attributes(&file, &path, &original).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().gid(), original.gid());
}

/// Runs `copy_attributes` on a fresh file with `original` = the file's own metadata, the hook failing the first `chown`
/// call with `first` (and letting every later one pass); returns the result and the number of `chown` calls.
fn copy_with_failing_first_chown(first: io::ErrorKind) -> (io::Result<()>, usize) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.save");
    let file = fs::File::create(&path).unwrap();
    let original = fs::metadata(&path).unwrap();
    let calls = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let seen = calls.clone();
    hook::set(Some(Box::new(move |s| {
        if s != Step::Chown {
            return Ok(());
        }
        seen.set(seen.get() + 1);
        if seen.get() == 1 { Err(io::Error::from(first)) } else { Ok(()) }
    })));
    let got = crate::os::copy_attributes(&file, &path, &original);
    hook::set(None);
    (got, calls.get())
}

// The same bug as above, pinned where a test user with one group cannot make the state (the seam: `Step::Chown`, one
// call per `chown`): when the call that sets owner and group is refused (EPERM), the group alone is tried next, and a
// refusal of that too is not an error (the file just keeps the user's own group). Break: no second call (the group is
// lost), or the refusal turned into an error (every save of a foreign file fails). A bug.
#[test]
fn a_refused_owner_change_is_followed_by_a_group_only_change() {
    let (got, calls) = copy_with_failing_first_chown(io::ErrorKind::PermissionDenied);
    got.unwrap();
    assert_eq!(calls, 2, "the group alone must be tried after the refusal");
}

// Break (data loss): a save given up while the disk was slow still replaces the file, or leaves its temporary file.
#[test]
fn a_save_given_up_leaves_the_file_alone() {
    for (step, mode) in
        [(Step::Access, SaveMode::Checked), (Step::Recheck, SaveMode::Checked), (Step::Recheck, SaveMode::Overwrite)]
    {
        let dir = tempfile::tempdir().unwrap();
        let (path, seen) = old_file(dir.path(), b"old bytes");
        let given_up = std::sync::Arc::new(AtomicBool::new(false));
        let flag = given_up.clone();
        hook::set(Some(Box::new(move |s| {
            if s == step {
                flag.store(true, Ordering::SeqCst);
            }
            Ok(())
        })));
        let got = save_unless(&given_up, &path, b"new bytes", Base::Seen(seen), mode);
        hook::set(None);
        assert_eq!(got.expect_err("must stop").reason, SaveReason::GivenUp, "{step:?} {mode:?}");
        assert_eq!(fs::read(&path).unwrap(), b"old bytes");
        assert_eq!(names(dir.path()), ["f.txt"]);
    }
}

// Break: a refusal that is not a permission refusal (an I/O error) swallowed. A bug.
#[test]
fn another_chown_error_is_an_error() {
    let (got, calls) = copy_with_failing_first_chown(io::ErrorKind::Other);
    assert!(got.is_err());
    assert_eq!(calls, 1);
}

// Break: a file system mounted read-only told as the file's own permissions. A bug.
#[test]
fn a_read_only_file_system_is_named_as_itself() {
    let dir = tempfile::tempdir().unwrap();
    let (path, seen) = old_file(dir.path(), b"old bytes");
    fail_at(Step::Access, io::ErrorKind::ReadOnlyFilesystem);
    let got = save(&path, b"new bytes", Base::Seen(seen), SaveMode::Checked);
    hook::set(None);
    let refused = got.expect_err("must refuse").reason;
    assert_eq!(refused, SaveReason::Other(io::ErrorKind::ReadOnlyFilesystem));
    assert_eq!(names(dir.path()), ["f.txt"]);
}

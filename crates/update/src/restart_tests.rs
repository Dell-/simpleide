//! The deadline's decision without a process. Registered in `restart.rs`.
#![cfg(unix)]

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use super::{RestartCause, decide};

/// What `decide` answered and, when it ended the child, whether the restart file was still there at that moment.
type Decided = (Option<Result<(), RestartCause>>, Option<bool>);

fn decided(restart_file: &Path, waited: io::Result<Option<ExitStatus>>, overdue: bool) -> Decided {
    let mut file_at_end = None;
    let outcome = decide(restart_file, waited, overdue, || file_at_end = Some(restart_file.exists()));
    (outcome, file_at_end)
}

fn written() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("1234");
    fs::write(&file, "format = 1\n").unwrap();
    (dir, file)
}

fn exited() -> io::Result<Option<ExitStatus>> {
    Ok(Some(ExitStatus::from_raw(3 << 8)))
}

fn lost() -> io::Result<Option<ExitStatus>> {
    Err(io::Error::other("no child"))
}

fn failures() -> [(&'static str, io::Result<Option<ExitStatus>>, bool); 3] {
    [("deadline", Ok(None), true), ("exited", exited(), false), ("lost", lost(), false)]
}

#[test]
fn a_child_within_its_time_is_awaited_and_its_file_left() {
    let (_dir, file) = written();
    assert_eq!(decided(&file, Ok(None), false), (None, None));
    assert!(file.exists());
}

#[test]
fn a_failure_removes_the_file_before_it_ends_the_child() {
    let gone_at_end = Some(false);
    for (name, waited, overdue) in failures() {
        let (_dir, file) = written();
        let (outcome, file_at_end) = decided(&file, waited, overdue);
        match name {
            "deadline" => assert_eq!(outcome, Some(Err(RestartCause::Timeout)), "{name}"),
            _ => assert!(matches!(outcome, Some(Err(RestartCause::Exited(_)))), "{name}: {outcome:?}"),
        }
        assert_eq!(file_at_end, gone_at_end, "{name}");
    }
}

#[test]
fn a_file_already_gone_means_the_new_window_committed_and_the_child_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("1234");
    for (name, waited, overdue) in failures() {
        assert_eq!(decided(&file, waited, overdue), (Some(Ok(())), None), "{name}");
    }
}

#[test]
fn a_file_that_cannot_be_removed_is_a_failure_and_ends_the_child() {
    let dir = tempfile::tempdir().unwrap();
    // A folder under the file's name: there, and `remove_file` refuses it.
    let file = dir.path().join("1234");
    fs::create_dir(&file).unwrap();
    assert_eq!(decided(&file, Ok(None), true), (Some(Err(RestartCause::Timeout)), Some(true)));
}

#[test]
fn an_unreadable_folder_is_a_failure_and_ends_the_child() {
    let (dir, file) = written();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o000)).unwrap();
    let readable_anyway = fs::metadata(&file).is_ok();
    let (outcome, file_at_end) = decided(&file, Ok(None), true);
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
    if readable_anyway {
        eprintln!("SKIPPED: running as root, a folder without permissions is still readable");
        return;
    }
    assert_eq!(outcome, Some(Err(RestartCause::Timeout)));
    assert!(file_at_end.is_some(), "the child was left alive");
}

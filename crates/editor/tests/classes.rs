//! The table of what is not text.

mod common;

use std::fs;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use common::{open, text_of, write};
use editor::file::{self, HEAD, OpenError, OpenReason, Opened};

// Bug caught: UTF-16 guessed without a mark (only a mark makes UTF-16), or such a file said to
// hold a zero byte like any binary (it has a line of its own).
#[test]
fn utf16_without_a_mark_is_not_text_and_says_which_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let text = "naïve café €";
    let le: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let be: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
    for (name, bytes) in [("le.txt", le), ("be.txt", be)] {
        assert_eq!(open(&write(dir.path(), name, &bytes)).unwrap_err().reason, OpenReason::Utf16NoMark, "{name}");
    }
    // Zeros on both sides of the pairs, or a few among many, are any binary's.
    for (name, bytes) in [("both", &b"a\0\0b"[..]), ("few", b"abcdefg\0hijklmnop")] {
        assert_eq!(open(&write(dir.path(), name, bytes)).unwrap_err().reason, OpenReason::NotText, "{name}");
    }
}

// Bug caught: a zero byte after the head taken for binary, or one inside the head ignored (an off-by-one at HEAD).
#[test]
fn a_zero_byte_in_the_first_head_is_not_text_and_one_after_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let mut inside = vec![b'a'; HEAD + 10];
    inside[HEAD - 1] = 0;
    let err = open(&write(dir.path(), "inside", &inside)).unwrap_err();
    assert_eq!(err.reason, OpenReason::NotText);
    let mut after = vec![b'a'; HEAD + 10];
    after[HEAD] = 0;
    let (text, _) = text_of(&write(dir.path(), "after", &after));
    assert_eq!(text.len(), HEAD + 10);
}

// Bug caught: one reason for all errors, or the path missing from the error.
#[test]
fn a_missing_file_and_a_folder_are_errors_with_their_path_and_their_own_reason() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("nope.txt");
    assert_eq!(open(&missing).unwrap_err(), OpenError { path: missing.clone(), reason: OpenReason::Gone });
    let folder = dir.path().join("sub");
    fs::create_dir(&folder).unwrap();
    assert_eq!(open(&folder).unwrap_err(), OpenError { path: folder.clone(), reason: OpenReason::NotRegular });
}

/// `file::open` on a helper thread; the test fails when it does not return in 5 s (never hangs).
fn open_bounded(path: &Path) -> Result<Opened, OpenError> {
    let (tx, rx) = mpsc::channel();
    let path = path.to_path_buf();
    std::thread::spawn(move || {
        let _ = tx.send(file::open(&path));
    });
    rx.recv_timeout(Duration::from_secs(5)).expect("open did not return within 5 s (blocked on a pipe?)")
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    // Bug caught: the open blocking on a named pipe (no writer) instead of refusing it.
    #[test]
    fn a_named_pipe_is_not_regular_and_open_returns() {
        let dir = tempfile::tempdir().unwrap();
        let fifo = dir.path().join("pipe");
        assert!(Command::new("mkfifo").arg(&fifo).status().unwrap().success());
        let err = open_bounded(&fifo).unwrap_err();
        assert_eq!(err, OpenError { path: fifo, reason: OpenReason::NotRegular });
    }

    // Bug caught: a file that cannot be read shown as not text.
    #[test]
    fn a_file_without_read_permission_is_unreadable() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(dir.path(), "secret.txt", b"hello");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::File::open(&path).is_ok() {
            eprintln!("SKIPPED: the process can read a mode 000 file (root): Unreadable not tested");
            return;
        }
        assert_eq!(open(&path).unwrap_err(), OpenError { path, reason: OpenReason::Unreadable });
    }
}

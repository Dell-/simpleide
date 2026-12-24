//! The disk version of a read file. No test waits for the clock: modified times are set with
//! `File::set_modified`, and "the content is not read" is shown by a rewrite the stamps cannot see.

mod common;

use std::fs::{self, File, FileTimes};
use std::path::Path;
use std::time::{Duration, SystemTime};

use common::write;
use editor::disk::{self, Seen, Stamp};
use editor::file::{self, Opened};

fn set_modified(path: &Path, at: SystemTime) {
    let f = File::options().write(true).open(path).unwrap();
    f.set_times(FileTimes::new().set_modified(at)).unwrap();
}

/// A file with `bytes`, modified `ago` before now, opened: its `Seen`.
fn seen_file(dir: &Path, bytes: &[u8], ago: Duration) -> (std::path::PathBuf, Seen) {
    let path = write(dir, "f.txt", bytes);
    set_modified(&path, SystemTime::now() - ago);
    match file::open(&path) {
        Ok(Opened::Text { seen, .. }) => (path, seen),
        other => panic!("expected text, got {other:?}"),
    }
}

// Bug caught: a Seen made of placeholders: the stamp of the opened handle, the time of the read, a hash of the bytes.
#[test]
fn open_records_the_stamp_the_time_of_the_read_and_a_content_hash() {
    let dir = tempfile::tempdir().unwrap();
    let before = SystemTime::now();
    let (path, seen) = seen_file(dir.path(), b"hello world", Duration::from_secs(10));
    let after = SystemTime::now();
    let meta = fs::metadata(&path).unwrap();
    assert_eq!(seen.stamp.len, 11);
    assert_eq!(seen.stamp.modified, meta.modified().unwrap());
    assert!(seen.read_at >= before && seen.read_at <= after, "read_at {:?}", seen.read_at);
    let (_, same) = seen_file(dir.path(), b"hello world", Duration::from_secs(10));
    let (_, other) = seen_file(dir.path(), b"hello w0rld", Duration::from_secs(10));
    assert_eq!(seen.hash, same.hash);
    assert_ne!(seen.hash, other.hash);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(seen.stamp.id, Some(meta.ino()));
    }
}

// Bug caught: a change of length, modified time or file identity taken as no change.
#[test]
fn a_different_length_modified_time_or_id_is_a_change() {
    let dir = tempfile::tempdir().unwrap();
    let (path, seen) = seen_file(dir.path(), b"hello world", Duration::from_secs(10));
    let now = |f: &dyn Fn(&mut Stamp)| {
        let mut s = seen.stamp.clone();
        f(&mut s);
        disk::changed(&path, &seen, &s).unwrap()
    };
    assert!(now(&|s| s.len += 1));
    assert!(now(&|s| s.modified += Duration::from_secs(1)));
    assert!(now(&|s| s.id = Some(s.id.map_or(1, |i| i + 1))));
}

// Bug caught: a same-second rewrite taken as unchanged, losing an external edit (equal length, equal modified time).
#[test]
fn inside_the_racy_window_the_bytes_decide() {
    let dir = tempfile::tempdir().unwrap();
    let (path, mut seen) = seen_file(dir.path(), b"abcd", Duration::from_secs(10));
    seen.read_at = seen.stamp.modified + Duration::from_secs(1); // modified 1 s before the read
    assert!(!disk::changed(&path, &seen, &seen.stamp.clone()).unwrap()); // same bytes
    fs::write(&path, b"abXd").unwrap();
    set_modified(&path, seen.stamp.modified);
    assert!(disk::changed(&path, &seen, &seen.stamp.clone()).unwrap()); // other bytes, same length

    // Modified after the read, as a write between the two or a clock set back leaves it.
    seen.read_at = seen.stamp.modified - Duration::from_secs(1);
    assert!(disk::changed(&path, &seen, &seen.stamp.clone()).unwrap());
}

// Bug caught: the window longer than 2 s (a read on every check of an older file).
#[test]
fn modified_3_seconds_before_the_read_is_outside_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let (path, mut seen) = seen_file(dir.path(), b"abcd", Duration::from_secs(10));
    seen.read_at = seen.stamp.modified + Duration::from_secs(3);
    fs::write(&path, b"abXd").unwrap();
    set_modified(&path, seen.stamp.modified);
    assert!(!disk::changed(&path, &seen, &seen.stamp.clone()).unwrap());
}

// Bug caught: a vanished file reported as unchanged or as a bare error without the path.
#[test]
fn a_gone_file_inside_the_racy_window_is_an_error_naming_the_path() {
    let dir = tempfile::tempdir().unwrap();
    let (path, mut seen) = seen_file(dir.path(), b"abcd", Duration::from_secs(10));
    seen.read_at = seen.stamp.modified + Duration::from_secs(1);
    fs::remove_file(&path).unwrap();
    let err = disk::changed(&path, &seen, &seen.stamp.clone()).unwrap_err();
    assert!(err.to_string().contains(&path.display().to_string()), "{err}");
}

//! Tests of the record of a project. Scratch folders only; the projects are paths that need not exist.

use super::key::Signature;
use super::record::{Line, Mark, Record, append, file, signed_elsewhere};
use crate::places::Places;
use crate::private_file;
use crate::side::SideError;
use crate::test_limits::in_bounds;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

const ONE: Signature = Signature([0x11; 16]);
const TWO: Signature = Signature([0x22; 16]);
const THREE: Signature = Signature([0x33; 16]);

fn line(concern: Option<&'static str>, mark: Mark) -> Line {
    Line { concern, mark }
}

fn number(n: u128) -> Signature {
    Signature(n.to_be_bytes())
}

fn record(places: &Places, project: &Path) -> Record {
    Record::of(places, project).unwrap().expect("a record")
}

// The record's format, pinned once: a record written by this build is read by the next.
// Bugs: a project without a record taken as one with an empty one (or the reverse); a lost mark.
#[test]
fn the_record_is_one_line_per_version_and_an_empty_append_makes_it() {
    let scratch = tempfile::tempdir().unwrap();
    let places = Places::at(&scratch.path().join("state"));
    let (first, second) = (Path::new("/work/first"), Path::new("/work/second"));
    assert!(Record::of(&places, first).unwrap().is_none());

    append(&places, first, &[]).unwrap();
    assert!(Record::of(&places, first).unwrap().is_some());
    assert!(Record::of(&places, second).unwrap().is_none(), "each project has its own");

    append(&places, first, &[line(Some("layout"), Mark::Signed(ONE)), line(Some("keys"), Mark::Refused(TWO))]).unwrap();
    append(&places, first, &[line(None, Mark::Signed(THREE)), line(Some("keys"), Mark::Gone)]).unwrap();
    let kept = file(&places, first);
    assert_eq!(kept.parent(), Some(scratch.path().join("state/signed").as_path()));
    let text = format!("layout + {}\nkeys - {}\n* + {}\nkeys x\n", "11".repeat(16), "22".repeat(16), "33".repeat(16));
    assert_eq!(fs::read_to_string(kept).unwrap(), text);
}

// Bugs: the first line about a version wins (an old refusal beats the acceptance); `last` by version or across
// concerns; one bad line loses the record; a line cut off by a crash swallows the next one.
#[test]
fn the_last_line_about_a_version_counts_and_a_broken_line_is_skipped() {
    let scratch = tempfile::tempdir().unwrap();
    let places = Places::at(&scratch.path().join("state"));
    let project = Path::new("/work/first");
    append(&places, project, &[line(Some("layout"), Mark::Refused(ONE)), line(Some("layout"), Mark::Signed(ONE))])
        .unwrap();

    let mut bytes = fs::read(file(&places, project)).unwrap();
    bytes.extend_from_slice(b"\nnonsense\nlayout ? 22222222222222222222222222222222\nlayout + 2222\n");
    bytes.extend_from_slice(b"layout + zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz\nother + 22222222222222222222222222222222\n");
    bytes.extend_from_slice(b"\xff\xfe\n");
    bytes.extend_from_slice(format!("tree - {}\nlayout + 3333", "22".repeat(16)).as_bytes());
    fs::write(file(&places, project), bytes).unwrap();
    append(&places, project, &[line(None, Mark::Signed(THREE))]).unwrap();

    let read = record(&places, project);
    assert_eq!(read.version(Some("layout"), ONE), Some(Mark::Signed(ONE)));
    assert_eq!(read.version(Some("layout"), TWO), None, "another concern's line, and broken ones");
    assert_eq!(read.version(Some("tree"), TWO), Some(Mark::Refused(TWO)));
    assert_eq!(read.version(Some("tree"), ONE), None);
    assert_eq!(read.version(None, THREE), Some(Mark::Signed(THREE)), "a torn line does not eat the next");
    assert_eq!(read.version(Some("layout"), THREE), None);
    assert_eq!(read.last("layout"), Some(Mark::Signed(ONE)));
    assert_eq!(read.last("tree"), Some(Mark::Refused(TWO)));
    assert_eq!(read.last("keys"), None);

    append(&places, project, &[line(Some("layout"), Mark::Gone)]).unwrap();
    assert_eq!(record(&places, project).last("layout"), Some(Mark::Gone));
    assert_eq!(record(&places, project).version(Some("layout"), ONE), Some(Mark::Signed(ONE)));
}

// Bugs: a record that grows without end; a bound over all lines, so that drags of `layout` push out the user's own
// versions of other files; a cut that reaches another project.
#[test]
fn over_50000_lines_of_one_word_the_newest_25000_stay() {
    let scratch = tempfile::tempdir().unwrap();
    let places = Places::at(&scratch.path().join("state"));
    let (project, neighbour) = (Path::new("/work/first"), Path::new("/work/second"));
    append(&places, neighbour, &[line(Some("layout"), Mark::Signed(ONE))]).unwrap();
    let neighbours = fs::read(file(&places, neighbour)).unwrap();

    // The other words stand first, so a cut over all lines would drop them.
    let mut text = format!("keys + {0}\ntree - {0}\n* + {0}\n", "11".repeat(16));
    for n in 0..49_999u128 {
        text.push_str(&format!("layout + {n:032x}\n"));
    }
    fs::write(file(&places, project), text).unwrap();
    let layout_lines =
        || fs::read_to_string(file(&places, project)).unwrap().lines().filter(|l| l.starts_with("layout ")).count();

    append(&places, project, &[line(Some("layout"), Mark::Signed(number(49_999)))]).unwrap();
    let read = record(&places, project);
    assert_eq!(read.version(Some("layout"), number(0)), Some(Mark::Signed(number(0))), "50,000 are not over");
    assert_eq!(layout_lines(), 50_000);

    append(&places, project, &[line(Some("layout"), Mark::Signed(number(50_000)))]).unwrap();
    let read = record(&places, project);
    assert_eq!(layout_lines(), 25_000);
    assert_eq!(read.version(Some("layout"), number(25_000)), None);
    for n in [25_001, 50_000] {
        assert_eq!(read.version(Some("layout"), number(n)), Some(Mark::Signed(number(n))), "{n}");
    }
    assert_eq!(read.last("layout"), Some(Mark::Signed(number(50_000))));
    assert_eq!(read.version(Some("keys"), ONE), Some(Mark::Signed(ONE)));
    assert_eq!(read.version(Some("tree"), ONE), Some(Mark::Refused(ONE)));
    assert_eq!(read.version(None, ONE), Some(Mark::Signed(ONE)));
    assert_eq!(fs::read(file(&places, neighbour)).unwrap(), neighbours);
}

// Bugs: a refusal, the project's own record or another concern counted as "signed elsewhere"; a moved project that
// finds nothing.
#[test]
fn only_a_signed_line_of_another_projects_record_counts_elsewhere() {
    let scratch = tempfile::tempdir().unwrap();
    let places = Places::at(&scratch.path().join("state"));
    let (project, neighbour) = (Path::new("/work/first"), Path::new("/work/second"));
    let elsewhere = |concern, signature| signed_elsewhere(&places, project, concern, signature).unwrap();
    assert!(!elsewhere(Some("layout"), ONE), "no record at all");

    append(&places, project, &[line(Some("layout"), Mark::Signed(ONE))]).unwrap();
    assert!(!elsewhere(Some("layout"), ONE), "its own record is not another");
    append(&places, neighbour, &[line(Some("layout"), Mark::Signed(TWO)), line(None, Mark::Signed(THREE))]).unwrap();
    append(&places, neighbour, &[line(Some("tree"), Mark::Refused(ONE))]).unwrap();
    assert!(elsewhere(Some("layout"), TWO));
    assert!(elsewhere(None, THREE));
    assert!(!elsewhere(Some("tree"), TWO));
    assert!(!elsewhere(Some("tree"), ONE), "a refusal is not a signature");
}

// Bugs: an unreadable record taken as none (a listed project would then be signed again without a question); a line
// appended past a held lock; a wait without end.
#[cfg(unix)]
#[test]
fn a_record_that_cannot_be_used_is_an_error_that_names_a_file() {
    if !in_bounds(module_path!(), "a_record_that_cannot_be_used_is_an_error_that_names_a_file") {
        return;
    }
    let scratch = tempfile::tempdir().unwrap();
    let state = scratch.path().join("state");
    let places = Places::at(&state);
    let project = Path::new("/work/first");
    let signed = [line(Some("layout"), Mark::Signed(ONE))];
    append(&places, project, &signed).unwrap();
    let before = fs::read(file(&places, project)).unwrap();

    let deadline = Instant::now() + Duration::from_secs(1);
    let other = private_file::lock(&state.join("signed.lock"), deadline).unwrap().expect("the lock is free");
    let error = append(&places, project, &signed).expect_err("the lock is not free");
    assert!(matches!(error, SideError::Locked { .. }), "{error:?}");
    assert_eq!(fs::read(file(&places, project)).unwrap(), before);
    drop(other);

    let kept = file(&places, project);
    fs::remove_file(&kept).unwrap();
    std::os::unix::fs::symlink(&kept, &kept).unwrap();
    let error = Record::of(&places, project).err().expect("not readable is not missing");
    assert_eq!(error.path(), kept);
    assert_eq!(append(&places, project, &signed).expect_err("cannot append").path(), kept);
}

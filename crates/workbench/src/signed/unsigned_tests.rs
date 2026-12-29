//! Tests of what the store does with a file that nobody signed or that was refused, when its lock is held elsewhere
//! and when another window writes at the same time. Scratch folders only.

use crate::places::Places;
use crate::private_file;
use crate::side::{Document, Found, Seal, SideError, Standing};
use crate::signed::key::{self, Message};
use crate::signed::record::{self, Line, Mark};
use crate::signed::{Answer, Read, Recorded, answer, check, look, read, write};
use crate::test_limits::in_bounds;
use std::cell::Cell;
use std::fs;
use std::time::{Duration, Instant};

// Bug: an unreadable file that the opening noted read as "refused": its notice loses the reason.
#[test]
fn a_noted_unreadable_file_reads_as_its_format_error() {
    let scratch = tempfile::tempdir().unwrap();
    let places = Places::at(&scratch.path().join("home"));
    let project = scratch.path().join("project");
    fs::create_dir_all(project.join(".side")).unwrap();
    fs::write(project.join(".side/layout"), "panel = a\n").unwrap();
    assert!(check(&places, &project).unwrap().arrived.is_empty());

    let answered = read(&places, &project, "layout");
    let path = project.join(".side/layout");
    assert_eq!(answered, Err(SideError::Format { path, line: 0, reason: "no format line".to_string() }));
}

// Bugs: a look or a read that waits for the lock and fails; an opening with nothing to note that does.
#[test]
fn a_held_lock_stops_only_what_has_a_line_to_note() {
    if !in_bounds(module_path!(), "a_held_lock_stops_only_what_has_a_line_to_note") {
        return;
    }
    let scratch = tempfile::tempdir().unwrap();
    let places = Places::at(&scratch.path().join("home"));
    let [project, clone] = ["project", "clone"].map(|name| scratch.path().join(name));
    fs::create_dir(&project).unwrap();
    check(&places, &project).unwrap();
    let document = Document::new("# layout", &["panel"], vec![("panel".to_string(), b"a".to_vec())]);
    write(&places, &project, "layout", &document, None).unwrap();
    // Known from the other project's record alone, so a read would note it.
    fs::create_dir_all(clone.join(".side")).unwrap();
    fs::copy(project.join(".side/layout"), clone.join(".side/layout")).unwrap();
    let lock = places.state().join("signed.lock");
    let _other = private_file::lock(&lock, Instant::now() + Duration::from_secs(1)).unwrap().expect("the lock is free");

    for folder in [&project, &clone] {
        assert!(look(&places, folder).unwrap().arrived.is_empty());
        assert!(matches!(read(&places, folder, "layout"), Ok(Read::File(_))));
    }
    assert!(check(&places, &project).is_ok(), "nothing to note");
    assert!(matches!(check(&places, &clone), Err(SideError::Locked { .. })));
}

const PULLED: &[u8] = b"# layout\nformat = 1\npanel = a\n";

fn panel_a() -> Document {
    Document::new("# layout", &["panel"], vec![("panel".to_string(), b"a".to_vec())])
}

/// A clone that brought `.side/layout`, answered with the defaults.
fn refused_layout(scratch: &std::path::Path) -> (Places, std::path::PathBuf) {
    let places = Places::at(&scratch.join("home"));
    let project = scratch.join("project");
    fs::create_dir_all(project.join(".side")).unwrap();
    fs::write(project.join(".side/layout"), PULLED).unwrap();
    let arrived = check(&places, &project).unwrap().arrived;
    answer(&places, &project, &arrived, Answer::Defaults).unwrap();
    (places, project)
}

// Bug: the user's setting that equals the refused file is never signed and is lost at the next opening.
#[test]
fn a_refused_file_that_the_window_writes_again_is_signed() {
    let scratch = tempfile::tempdir().unwrap();
    let (places, project) = refused_layout(scratch.path());

    write(&places, &project, "layout", &panel_a(), None).unwrap();

    assert!(matches!(read(&places, &project, "layout"), Ok(Read::File(_))));
    let next = check(&places, &project).unwrap();
    assert!(next.arrived.is_empty() && next.refused.is_empty());
}

// Bug: a write over a refused file fails, the file is deleted, and the opening tells of a deleted setting.
#[test]
fn a_write_that_fails_over_a_refused_file_tells_of_no_deletion() {
    let scratch = tempfile::tempdir().unwrap();
    let places = Places::at(&scratch.path().join("home"));
    let project = scratch.path().join("project");
    // A folder in the file's place: it is refused as unreadable, and no rename replaces it.
    let file = project.join(".side/layout");
    fs::create_dir_all(&file).unwrap();
    check(&places, &project).unwrap();
    assert!(matches!(write(&places, &project, "layout", &panel_a(), None), Err(SideError::Write { .. })));
    fs::remove_dir(&file).unwrap();

    assert!(check(&places, &project).unwrap().gone.is_empty());
}

// Bug: another window signs and renames between the read of the record and of the file: the app asks about its own write.
#[test]
fn a_version_signed_after_the_record_was_read_is_known() {
    let scratch = tempfile::tempdir().unwrap();
    let places = Places::at(&scratch.path().join("home"));
    let project = scratch.path().join("project");
    fs::create_dir(&project).unwrap();
    check(&places, &project).unwrap();
    let held = record::Record::of(&places, &project).unwrap();
    let key = key::load(&places).unwrap();
    let signature = key.sign(Message::Concern { concern: "layout", found: Found::Lines(PULLED) });
    record::append(&places, &project, &[Line { concern: Some("layout"), mark: Mark::Signed(signature) }]).unwrap();
    let seal = Recorded {
        places: &places,
        project: &project,
        concern: "layout",
        key,
        record: held,
        stood: Cell::new(false),
        signed: Cell::new(false),
    };

    assert!(matches!(seal.standing(Found::Lines(PULLED)), Standing::Signed));
}

// Bug: every file that the app does not read, and that nobody signed, reads the whole record again.
#[test]
fn a_look_reads_the_record_once_however_many_strays_arrived() {
    let scratch = tempfile::tempdir().unwrap();
    let places = Places::at(&scratch.path().join("home"));
    let project = scratch.path().join("project");
    fs::create_dir_all(project.join(".side")).unwrap();
    check(&places, &project).unwrap();
    for at in 0..20 {
        fs::write(project.join(format!(".side/stray{at}")), "x").unwrap();
    }

    let before = record::reads();
    let arrived = look(&places, &project).unwrap().arrived;
    assert_eq!((arrived.names().count(), record::reads() - before), (20, 1));
}

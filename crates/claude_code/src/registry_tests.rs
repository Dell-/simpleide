//! Unit tests of `registry::read_with`: which files the reader opens.

use std::cell::RefCell;
use std::fs;
use std::path::Path;

use super::home::ClaudeHome;
use super::registry::{read_with, Known};

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        if entry.path().is_dir() {
            copy(&entry.path(), &to.join(entry.file_name()));
        } else {
            fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
        }
    }
}

/// Break: the reader opening every file of `sessions/` (a `<pid>.<hex>.key` file holds a token), or
/// any name that is not `<digits>.json` (a temp file, a name that only ends in `.json`). A bug (privacy).
#[test]
fn only_digit_json_files_are_opened() {
    let tmp = tempfile::tempdir().unwrap();
    copy(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/2.1.346"), tmp.path());
    let sessions = tmp.path().join("sessions");
    for planted in ["12.json.tmp", "abc.json", ".json", "12.json.bak", "x12.json", "12.JSON"] {
        fs::write(sessions.join(planted), "{\"pid\":12}").unwrap();
    }
    let opened = RefCell::new(Vec::<String>::new());
    let open = |path: &Path| {
        opened.borrow_mut().push(path.file_name().unwrap().to_string_lossy().into_owned());
        fs::read(path)
    };
    let registry = read_with(&ClaudeHome::at(tmp.path()), &Known::default(), &|_| Some(100_000), &open);

    let mut names = opened.into_inner();
    names.sort();
    assert_eq!(names, ["101.json", "102.json", "103.json", "104.json", "105.json", "3.json"]);
    assert_eq!(registry.entries.len(), 6);
}

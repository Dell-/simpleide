//! What a release says on a system where the app installs nothing. The fake download writes into the folder it is given.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use update::{Release, UpdateState, Updates, Version, latest_release};

const MANIFEST: &str = "format = 1\nversion = 0.4.0\ncommit = 0123456789abcdef\npublished = 2026-12-11 14:05\n\
                        binary = simple-ide-0.4.0\nsize = 5\nnote = First.\nnote = Second.\n";

fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

fn release(version: &str) -> Release {
    Release { version: v(version), commit: None, published: None, notes: Vec::new() }
}

#[test]
fn the_latest_release_is_read_from_its_one_manifest_and_leaves_no_file() {
    let asked = RefCell::new(PathBuf::new());
    let found = latest_release(|version, name, into: &Path| {
        assert_eq!((version, name), (None, "simple-ide-linux-x86_64.2.manifest"));
        *asked.borrow_mut() = into.to_path_buf();
        std::fs::write(into.join(name), MANIFEST).is_ok()
    });
    let expected = Release {
        version: v("0.4.0"),
        commit: Some("0123456789abcdef".into()),
        published: Some("2026-12-11 14:05".into()),
        notes: vec!["First.".into(), "Second.".into()],
    };
    assert_eq!(found, Some(expected));
    assert!(asked.borrow().is_absolute() && !asked.borrow().exists(), "the folder of the download is gone");
}

#[test]
fn no_connection_and_a_manifest_that_cannot_be_read_are_quiet() {
    assert_eq!(latest_release(|_, _, _| false), None);
    assert_eq!(latest_release(|_, _, _| true), None, "the download says yes and writes nothing");
    assert_eq!(latest_release(|_, name, into| std::fs::write(into.join(name), "<html>").is_ok()), None);
}

#[test]
fn the_page_is_that_of_the_version() {
    assert_eq!(release("0.4.0").page(), "https://github.com/Dell-/simpleide/releases/tag/v0.4.0");
}

#[test]
fn only_a_newer_release_is_offered_and_it_is_reported_once() {
    let mut updates = Updates::new(v("0.3.0"));
    assert!(!updates.released(release("0.3.0")));
    assert!(!updates.released(release("0.2.9")));
    assert_eq!(updates.state(), &UpdateState::Current);
    assert!(updates.released(release("0.10.0")));
    assert!(!updates.released(release("0.10.0")));
    assert_eq!(updates.state(), &UpdateState::Released(release("0.10.0")));
}

fn decoded(text: &str) -> String {
    let mut bytes = text.bytes();
    let mut out = Vec::new();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let hex = [bytes.next().unwrap(), bytes.next().unwrap()];
            out.push(u8::from_str_radix(std::str::from_utf8(&hex).unwrap(), 16).unwrap());
        } else {
            out.push(byte);
        }
    }
    String::from_utf8(out).unwrap()
}

// Breaks (bug): a label that gives the user a 404, a broken or cut issue, a text that adds a parameter of its own.
#[test]
fn new_issue_page_fills_in_the_title_and_the_text_and_nothing_else() {
    let (title, body) = ("[Trash] Not built for Windows", "0.5.87+a b&x=1#y%z\nsecond é");
    let page = update::new_issue_page(title, body);
    assert!(page.starts_with("https://github.com/Dell-/simpleide/issues/new?title="), "{page}");
    let query = page.split_once('?').unwrap().1;
    assert!(query.chars().all(|c| c.is_ascii_alphanumeric() || "-._~%=&".contains(c)), "{query}");
    let parameters: Vec<(&str, String)> =
        query.split('&').map(|pair| pair.split_once('=').unwrap()).map(|(name, value)| (name, decoded(value))).collect();
    assert_eq!(parameters, [("title", title.to_string()), ("body", body.to_string())]);
}

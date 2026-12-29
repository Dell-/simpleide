//! Tests of the walk over `.side`. Scratch projects only.

use super::fixtures_tests::{age, project};
use super::{Kind, Listing, SideError, entries};
use crate::test_limits::in_bounds;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const MIB: usize = 1024 * 1024;

/// Puts `bytes` at `.side/<path>`, with the folders on the way.
fn add(project: &Path, path: &str, bytes: impl AsRef<[u8]>) {
    let file = project.join(".side").join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, bytes).unwrap();
}

/// The entries of a listing that saw everything, sorted by path.
fn listed(project: &Path) -> Vec<(PathBuf, Kind, Vec<u8>)> {
    let listing = entries(project);
    assert_eq!(listing.unseen, None);
    sorted(listing)
}

fn sorted(listing: Listing) -> Vec<(PathBuf, Kind, Vec<u8>)> {
    let mut all: Vec<_> = listing.entries.into_iter().map(|entry| (entry.path, entry.kind, entry.content)).collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));
    all
}

fn file(path: &str, content: &str) -> (PathBuf, Kind, Vec<u8>) {
    (PathBuf::from(path), Kind::File, content.as_bytes().to_vec())
}

fn paths(project: &Path) -> Vec<PathBuf> {
    listed(project).into_iter().map(|entry| entry.0).collect()
}

// Bugs: only the three files looked at; hidden files or subfolders passed by; an empty folder listed; a concern name
// in a subfolder taken for the concern.
#[test]
fn every_file_at_every_depth_is_listed_by_its_path() {
    let project = project();
    for concern in ["keys", "layout", "tree"] {
        add(project.path(), concern, "mine");
    }
    add(project.path(), "notes", "n");
    add(project.path(), ".gitignore", "g");
    add(project.path(), "old/layout", "o");
    add(project.path(), "old/deeper/x", "x");
    fs::create_dir(project.path().join(".side/empty")).unwrap();
    assert_eq!(
        listed(project.path()),
        [file(".gitignore", "g"), file("notes", "n"), file("old/deeper/x", "x"), file("old/layout", "o")]
    );
}

// Bugs: a link followed or passing for a file; a pipe or an endless device opened.
#[cfg(unix)]
#[test]
fn links_pipes_and_sockets_are_listed_and_never_opened() {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::symlink;
    if !in_bounds(module_path!(), "links_pipes_and_sockets_are_listed_and_never_opened") {
        return;
    }
    let project = project();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("secret"), "secret").unwrap();
    let side = project.path().join(".side");
    fs::create_dir(&side).unwrap();
    symlink(outside.path().join("secret"), side.join("to-file")).unwrap();
    symlink(outside.path(), side.join("to-folder")).unwrap();
    symlink("/dev/zero", side.join("to-zero")).unwrap();
    assert!(std::process::Command::new("mkfifo").arg(side.join("pipe")).status().unwrap().success());
    let _socket = std::os::unix::net::UnixListener::bind(side.join("socket")).unwrap();

    let link = |name: &str, target: &Path| (PathBuf::from(name), Kind::Link, target.as_os_str().as_bytes().to_vec());
    let bare = |name: &str, kind| (PathBuf::from(name), kind, Vec::new());
    assert_eq!(
        listed(project.path()),
        [
            bare("pipe", Kind::Pipe),
            bare("socket", Kind::Socket),
            link("to-file", &outside.path().join("secret")),
            link("to-folder", outside.path()),
            link("to-zero", Path::new("/dev/zero")),
        ]
    );
}

// Bugs: a folder elsewhere walked through a linked `.side`; an error for a `.side` that is a file or is not there.
#[test]
fn a_linked_side_is_one_entry_and_a_file_or_nothing_is_none() {
    let project = project();
    assert_eq!(listed(project.path()), []);

    let side = project.path().join(".side");
    fs::write(&side, "not a folder").unwrap();
    assert_eq!(listed(project.path()), []);

    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let outside = tempfile::tempdir().unwrap();
        for name in ["layout", "notes"] {
            fs::write(outside.path().join(name), "x").unwrap();
        }
        fs::remove_file(&side).unwrap();
        std::os::unix::fs::symlink(outside.path(), &side).unwrap();
        let target = outside.path().as_os_str().as_bytes().to_vec();
        assert_eq!(listed(project.path()), [(PathBuf::from(".side"), Kind::Link, target)]);
    }
}

// Bug: another spelling taken for the concern, so it is never asked about.
#[cfg(target_os = "linux")]
#[test]
fn another_letter_case_is_a_stray_file() {
    let project = project();
    add(project.path(), "KEYS", "k");
    assert_eq!(listed(project.path()), [file("KEYS", "k")]);
}

// Bugs: the app asks about its own rest; every `.tmp`, or one in a subfolder or as a link, passes unasked.
#[test]
fn only_the_apps_own_temporary_files_are_left_out() {
    let project = project();
    let side = project.path().join(".side");
    let own = [".keys.1.0.tmp", ".keys.1.tmp", ".layout.4194304.12.tmp", ".tree.7.tmp"];
    for name in own {
        add(project.path(), name, "rest");
    }
    let foreign = [
        ".keys.tmp",
        ".keys..tmp",
        ".keys.x.tmp",
        ".keys.1.2.3.tmp",
        ".keys.1.0.tmp.x",
        ".notes.1.0.tmp",
        "keys.1.0.tmp",
        "sub/.keys.1.0.tmp",
    ];
    for name in foreign {
        add(project.path(), name, "rest");
    }
    let mut expected: Vec<PathBuf> = foreign.iter().map(PathBuf::from).collect();
    expected.sort();
    assert_eq!(paths(project.path()), expected, "new ones");

    for name in own {
        age(&side.join(name), Duration::from_secs(100_000));
    }
    assert_eq!(paths(project.path()), expected, "old ones");

    #[cfg(unix)]
    {
        fs::remove_file(side.join(".keys.1.0.tmp")).unwrap();
        std::os::unix::fs::symlink("notes", side.join(".keys.1.0.tmp")).unwrap();
        expected.push(PathBuf::from(".keys.1.0.tmp"));
        expected.sort();
        assert_eq!(paths(project.path()), expected, "a link of that name");
    }
}

fn over_a_bound(project: &Path, case: &str) {
    let listing = entries(project);
    assert_eq!(sorted(listing.clone()), [], "{case}");
    match listing.unseen {
        Some(SideError::TooMuch { path, reason }) => {
            assert_eq!(path, project.join(".side"), "{case}");
            assert!(!reason.is_empty(), "{case}");
        }
        other => panic!("{case}: {other:?}"),
    }
}

// Break: the store's own temporary names are passed over uncounted (bug: a clone full of them holds the opening up).
#[test]
fn over_1000_temporary_names_nothing_is_listed() {
    let project = project();
    for n in 0..1000 {
        add(project.path(), &format!(".keys.1.{n}.tmp"), "rest");
    }
    assert_eq!(entries(project.path()), Listing { entries: Vec::new(), unseen: None });
    add(project.path(), ".tree.1.tmp", "rest");
    over_a_bound(project.path(), "1001 temporary files");
}

// Bugs: an endless walk; a huge file read into memory; folders not counted; a bound for each file and not for all;
// the app's own files counted.
#[test]
fn over_200_entries_or_4_mib_nothing_is_listed() {
    if !in_bounds(module_path!(), "over_200_entries_or_4_mib_nothing_is_listed") {
        return;
    }
    let count = project();
    for n in 0..200 {
        add(count.path(), &format!("f{n}"), "x");
    }
    for concern in ["keys", "layout", "tree"] {
        add(count.path(), concern, vec![b'#'; MIB]);
    }
    assert_eq!(listed(count.path()).len(), 200);
    add(count.path(), "one-more", "x");
    over_a_bound(count.path(), "201 files");

    let folders = project();
    for n in 0..199 {
        add(folders.path(), &format!("sub/f{n}"), "x");
    }
    assert_eq!(listed(folders.path()).len(), 199);
    add(folders.path(), "sub/one-more", "x");
    over_a_bound(folders.path(), "200 files and their folder");

    let deep = project();
    add(deep.path(), &format!("{}x", "d/".repeat(300)), "x");
    over_a_bound(deep.path(), "deep folders");

    let size = project();
    add(size.path(), "a", vec![0u8; 2 * MIB]);
    add(size.path(), "b", vec![0u8; 2 * MIB]);
    assert_eq!(listed(size.path()).len(), 2);
    add(size.path(), "c", "x");
    over_a_bound(size.path(), "4 MiB and one byte");

    let huge = project();
    add(huge.path(), "huge", "");
    let handle = fs::File::options().write(true).open(huge.path().join(".side/huge")).unwrap();
    handle.set_len(8 * 1024 * MIB as u64).unwrap();
    over_a_bound(huge.path(), "8 GiB");
}

// Bug: one entry that cannot be read hides all the others, or passes unsaid.
#[cfg(unix)]
#[test]
fn an_entry_without_permission_is_named_and_the_others_listed() {
    use std::os::unix::fs::PermissionsExt;
    for locked in ["locked", "shut/inside"] {
        let project = project();
        add(project.path(), "notes", "n");
        add(project.path(), locked, "l");
        // The file itself, or the folder it is in.
        let name = locked.split('/').next().unwrap();
        let shut = project.path().join(".side").join(name);
        let mode = if shut.is_dir() { 0o700 } else { 0o600 };
        fs::set_permissions(&shut, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::read(project.path().join(".side").join(locked)).is_ok() {
            eprintln!("SKIPPED: permissions do not stop this user (root)");
            return;
        }
        let listing = entries(project.path());
        fs::set_permissions(&shut, fs::Permissions::from_mode(mode)).unwrap();
        let unseen = listing.unseen.clone().expect("said");
        assert_eq!(unseen.path(), shut, "{unseen:?}");
        let names: Vec<_> = sorted(listing).into_iter().map(|entry| entry.0).collect();
        assert_eq!(names, [PathBuf::from("notes")]);
    }
}

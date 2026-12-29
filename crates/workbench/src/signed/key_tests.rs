//! Tests of the installation key and its signatures. Scratch folders only.

use super::key::{Message, Signature, load, make};
use crate::places::Places;
use crate::private_file;
use crate::side::{Found, Kind, SideError};
use crate::test_limits::in_bounds;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const SECRET: &str = "0f1e2d3c4b5a69788796a5b4c3d2e1f00123456789abcdeffedcba9876543210";

/// A scratch folder and the places of an installation whose state folder is not there yet.
fn installation() -> (tempfile::TempDir, Places, PathBuf) {
    let scratch = tempfile::tempdir().unwrap();
    let state = scratch.path().join("state");
    let places = Places::at(&state);
    (scratch, places, state)
}

fn probe() -> Message<'static> {
    Message::Concern { concern: "layout", found: Found::Lines(b"panel = a\n") }
}

fn key_file(state: &Path) -> PathBuf {
    state.join("installation-key")
}

fn made(places: &Places) -> Signature {
    make(places).map_err(|error| format!("{error:?}")).map(|key| key.sign(probe())).expect("a key is made")
}

fn loaded(places: &Places) -> Signature {
    load(places).map_err(|error| format!("{error:?}")).map(|key| key.sign(probe())).expect("a key is read")
}

fn is_key_text(bytes: &[u8]) -> bool {
    bytes.len() == 64 && bytes.iter().all(u8::is_ascii_hexdigit)
}

/// The names in `state` that are copies set aside.
fn set_aside(state: &Path) -> Vec<PathBuf> {
    fs::read_dir(state)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.file_name().unwrap().to_string_lossy().starts_with("installation-key.unreadable-"))
        .collect()
}

// Bugs: a key that others can read; a new key at each use; `load` making a key; the key kept in a variable.
#[test]
fn the_first_making_keeps_a_private_key_that_is_read_at_each_use() {
    let (_scratch, places, state) = installation();
    let error = load(&places).err().expect("no key yet");
    assert_eq!(error.path(), key_file(&state));
    assert!(!key_file(&state).exists(), "load makes no key");

    let first = made(&places);
    let bytes = fs::read(key_file(&state)).unwrap();
    assert!(is_key_text(&bytes), "64 hex characters, got {} bytes", bytes.len());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&key_file(&state)), 0o600);
        assert_eq!(mode(&state), 0o700);
    }
    assert_eq!(loaded(&places), first);
    assert_eq!(made(&places), first);
    assert_eq!(fs::read(key_file(&state)).unwrap(), bytes);

    fs::write(key_file(&state), SECRET).unwrap();
    assert_ne!(loaded(&places), first, "the key on the disk signs, not one kept from before");
}

// Bugs: a damaged key taken as a key (empty, short, not hex); `load` moving it; `make` losing the old bytes.
#[test]
fn a_damaged_key_is_refused_by_load_and_set_aside_by_make() {
    let short = &SECRET[..63];
    let long = format!("{SECRET}a");
    let not_hex = format!("{short}g");
    for damaged in [b"".as_slice(), short.as_bytes(), long.as_bytes(), not_hex.as_bytes(), &[0xff; 64]] {
        let (_scratch, places, state) = installation();
        fs::create_dir_all(&state).unwrap();
        fs::write(key_file(&state), damaged).unwrap();

        let error = load(&places).err().expect("a damaged key is no key");
        assert_eq!(error.path(), key_file(&state), "{damaged:?}");
        assert_eq!(fs::read(key_file(&state)).unwrap(), damaged);
        assert!(set_aside(&state).is_empty());

        let new = made(&places);
        assert!(is_key_text(&fs::read(key_file(&state)).unwrap()), "{damaged:?}");
        assert_eq!(loaded(&places), new);
        let kept = set_aside(&state);
        assert_eq!(kept.len(), 1, "{damaged:?}");
        assert_eq!(fs::read(&kept[0]).unwrap(), damaged);
    }
}

// Bug: two first uses at once make two keys (no lock, or no second look under it), and each window then asks about
// what the other wrote. The test holds the lock as the other window and writes its key before it lets go.
#[test]
fn a_key_made_by_another_window_meanwhile_is_the_one_used() {
    let (_scratch, places, state) = installation();
    fs::create_dir_all(&state).unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    let other = private_file::lock(&state.join("signed.lock"), deadline).unwrap().expect("the lock is free");

    let (sender, receiver) = mpsc::channel();
    let second = places.clone();
    std::thread::spawn(move || {
        let signature = make(&second).map_err(|error| format!("{error:?}")).map(|key| key.sign(probe()));
        sender.send(signature).unwrap();
    });
    std::thread::sleep(Duration::from_millis(300));
    fs::write(key_file(&state), SECRET).unwrap();
    drop(other);

    let signature = receiver.recv_timeout(Duration::from_secs(10)).expect("make ends").expect("a key");
    assert_eq!(fs::read(key_file(&state)).unwrap(), SECRET.as_bytes(), "the other window's key stays");
    assert_eq!(signature, loaded(&places));
}

// Bug: a lock that stays taken is waited for without end, or passed by and a key made.
#[test]
fn a_lock_held_for_two_seconds_is_an_error_and_no_key() {
    if !in_bounds(module_path!(), "a_lock_held_for_two_seconds_is_an_error_and_no_key") {
        return;
    }
    let (_scratch, places, state) = installation();
    fs::create_dir_all(&state).unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    let _other = private_file::lock(&state.join("signed.lock"), deadline).unwrap().expect("the lock is free");

    let start = Instant::now();
    let error = make(&places).err().expect("the lock is not free");
    assert!(start.elapsed() < Duration::from_secs(10));
    assert!(matches!(error, SideError::Locked { .. }), "{error:?}");
    assert_eq!(error.path().parent(), Some(state.as_path()));
    assert!(!key_file(&state).exists());
}

// Bug: "cannot read the key" taken as "the key is lost": a new one replaces it and every project asks again.
#[cfg(unix)]
#[test]
fn a_key_that_cannot_be_read_is_an_error_and_stays() {
    use std::os::unix::fs::PermissionsExt;
    let fails_on_the_key = |places: &Places, state: &Path| {
        for error in [make(places).err().expect("make"), load(places).err().expect("load")] {
            assert_eq!(error.path(), key_file(state), "{error:?}");
        }
        assert!(set_aside(state).is_empty());
    };

    // A link to itself: unreadable also for root.
    let (_scratch, places, state) = installation();
    fs::create_dir_all(&state).unwrap();
    std::os::unix::fs::symlink("installation-key", key_file(&state)).unwrap();
    fails_on_the_key(&places, &state);
    assert_eq!(fs::read_link(key_file(&state)).unwrap(), Path::new("installation-key"));

    let (_scratch, places, state) = installation();
    fs::create_dir_all(&state).unwrap();
    fs::write(key_file(&state), SECRET).unwrap();
    fs::set_permissions(key_file(&state), fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(key_file(&state)).is_ok() {
        eprintln!("SKIPPED: permissions do not stop this user (root)");
        return;
    }
    fails_on_the_key(&places, &state);
    fs::set_permissions(key_file(&state), fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(fs::read(key_file(&state)).unwrap(), SECRET.as_bytes());
}

// Bugs: `keys` passing for `layout`; an unused file passing for a used one; unreadable bytes passing for read
// ones; a link passing for a file; path and content run together; a signature that another key would give too; a
// checkout with CRLF that asks.
#[test]
fn every_kind_of_thing_signs_differently_and_crlf_signs_as_lf() {
    let (_scratch, places, _state) = installation();
    let key = make(&places).map_err(|error| format!("{error:?}")).expect("a key");
    let concern = |concern, found| key.sign(Message::Concern { concern, found });
    let other = |kind, path, content| key.sign(Message::Other { kind, path: Path::new(path), content });
    let bytes: &[u8] = b"a = 1\nb = 2\n";

    let all = [
        ("layout", concern("layout", Found::Lines(bytes))),
        ("tree", concern("tree", Found::Lines(bytes))),
        ("keys", concern("keys", Found::Lines(bytes))),
        ("other bytes", concern("layout", Found::Lines(b"a = 1\nb = 3\n"))),
        ("a lone CR", concern("layout", Found::Lines(b"a = 1\nb = 2\r"))),
        ("unreadable", concern("layout", Found::Unreadable(bytes))),
        ("no bytes", concern("layout", Found::NoBytes("it is not a regular file"))),
        ("no bytes, other reason", concern("layout", Found::NoBytes("the file is too large"))),
        ("stray file", other(Kind::File, "layout", bytes)),
        ("stray link", other(Kind::Link, "layout", bytes)),
        ("stray pipe", other(Kind::Pipe, "layout", bytes)),
        ("another path", other(Kind::File, "old/layout", bytes)),
        ("path ab", other(Kind::File, "ab", b"c")),
        ("path a", other(Kind::File, "a", b"bc")),
    ];
    for (index, (name, signature)) in all.iter().enumerate() {
        for (later, second) in &all[index + 1..] {
            assert_ne!(signature, second, "{name} and {later}");
        }
    }

    assert_eq!(concern("layout", Found::Lines(bytes)), all[0].1, "the same thing signs the same");
    assert_eq!(concern("layout", Found::Lines(b"a = 1\r\nb = 2\r\n")), all[0].1);
    assert_eq!(concern("layout", Found::Unreadable(b"a = 1\r\nb = 2\r\n")), all[5].1);

    let (_second_scratch, second, _) = installation();
    let second = make(&second).map_err(|error| format!("{error:?}")).expect("a key");
    assert_ne!(second.sign(Message::Concern { concern: "layout", found: Found::Lines(bytes) }), all[0].1);
}

// Bug: the key in a log, through an error's text (the damaged file's content quoted) or a `Debug` of the key.
#[test]
fn no_failure_shows_the_key() {
    // Does not compile when `Key` gets a `Debug`: the name `check` would be ambiguous.
    trait NotDebug<A> {
        fn check() {}
    }
    impl<T: ?Sized> NotDebug<()> for T {}
    struct IsDebug;
    impl<T: ?Sized + std::fmt::Debug> NotDebug<IsDebug> for T {}
    let _ = <super::key::Key as NotDebug<_>>::check;

    let (_scratch, places, state) = installation();
    fs::create_dir_all(&state).unwrap();
    // All but the last character of a key: damaged, and still nearly the whole secret.
    fs::write(key_file(&state), &SECRET[..63]).unwrap();
    let error = load(&places).err().expect("damaged");
    let shown = format!("{error:?} {}", error.reason()).to_lowercase();
    for start in 0..=63 - 8 {
        assert!(!shown.contains(&SECRET[start..start + 8]), "{shown}");
    }
    assert!(!shown.contains("15, 30, 45, 60"), "the key's bytes: {shown}");
}

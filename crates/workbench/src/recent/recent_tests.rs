//! Tests of `recent`. Scratch folders only: no test touches the user's real list.

use super::*;
use std::collections::BTreeSet;
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const LIST: &str = "recent-projects";
const LOCK: &str = "recent-projects.lock";

fn p(text: &str) -> PathBuf {
    PathBuf::from(text)
}

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(10)
}

/// A state folder inside a scratch folder; the state folder itself does not exist yet.
fn scratch() -> (tempfile::TempDir, Places) {
    let dir = tempfile::tempdir().unwrap();
    let place = Places::at(&dir.path().join("state"));
    (dir, place)
}

/// A state folder that exists, with `content` as the list.
fn scratch_with_list(content: &[u8]) -> (tempfile::TempDir, Places) {
    let (dir, place) = scratch();
    fs::create_dir_all(place.state()).unwrap();
    fs::write(list_file(&place), content).unwrap();
    (dir, place)
}

fn names(dir: &Path) -> BTreeSet<String> {
    fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect()
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn paths(list: &RecentList) -> Vec<PathBuf> {
    list.entries().iter().map(|e| e.path.clone()).collect()
}

fn loaded(place: &Places) -> RecentList {
    let (list, error) = load(&list_file(place));
    assert_eq!(error, None, "the list is readable");
    list
}

/// Root ignores modes, as in many containers: those halves print SKIPPED there.
#[cfg(unix)]
fn user_ignores_modes(dir: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let probe = dir.join("probe-modes");
    fs::create_dir(&probe).unwrap();
    fs::set_permissions(&probe, fs::Permissions::from_mode(0o500)).unwrap();
    let writable = fs::write(probe.join("x"), b"").is_ok();
    fs::set_permissions(&probe, fs::Permissions::from_mode(0o755)).unwrap();
    fs::remove_dir_all(&probe).unwrap();
    writable
}

const GARBAGE: &[&[u8]] = &[
    b"<<<<<<< HEAD\nformat = 1\n=======\nformat = 1\n>>>>>>> other\n",
    &[0xff, 0xfe, 0x00, 0x01, 0x02],
    b"format = 2\nproject = /a\nopened = 1\n",
    b"project = /a\nopened = 1\n",
    b"format = 1\nopened = 5\n",
    b"format = 1\nproject = \nopened = 1\n",
];

// Break (bug): a reopened project is listed twice or keeps its old time; the file grows without bound; the
// oldest is dropped instead of the newest, or the new one goes to the bottom.
#[test]
fn opened_moves_or_inserts_at_the_top_one_entry_per_path_at_most_50() {
    let mut list = RecentList::default();
    list.opened(&p("/p/a"), 10);
    list.opened(&p("/p/b"), 20);
    list.opened(&p("/p/c"), 30);
    assert_eq!(paths(&list), [p("/p/c"), p("/p/b"), p("/p/a")]);
    list.opened(&p("/p/a"), 40);
    assert_eq!(paths(&list), [p("/p/a"), p("/p/c"), p("/p/b")]);
    assert_eq!(list.entries()[0].opened, 40, "the reopened project carries the new time");
    assert_eq!(list.entries()[1].opened, 30);

    let mut full = RecentList::default();
    for i in 0..50u64 {
        full.opened(&p(&format!("/q/{i}")), i);
    }
    assert_eq!(full.entries().len(), 50);
    full.opened(&p("/q/new"), 99);
    assert_eq!(full.entries().len(), 50, "the 51st does not grow the list");
    assert_eq!(full.entries()[0].path, p("/q/new"));
    assert_eq!(full.entries()[49].path, p("/q/1"), "the oldest, /q/0, dropped");
    assert!(!paths(&full).contains(&p("/q/0")));
    full.opened(&p("/q/1"), 100);
    assert_eq!(full.entries().len(), 50, "reopening a listed path at the limit drops nothing");
    assert!(paths(&full).contains(&p("/q/2")));
}

// Break (bug): `removed` removes the wrong row (an index slip, a prefix match) or every row.
#[test]
fn removed_takes_that_entry_only() {
    let mut list = RecentList::default();
    for (path, at) in [("/p/a", 1), ("/p/ab", 2), ("/p/b", 3)] {
        list.opened(&p(path), at);
    }
    list.removed(&p("/p/a"));
    assert_eq!(paths(&list), [p("/p/b"), p("/p/ab")]);
    list.removed(&p("/p/never-listed"));
    assert_eq!(paths(&list), [p("/p/b"), p("/p/ab")], "an unlisted path changes nothing");
}

// Break (bug): the match is case sensitive ("ET" not finding "beta"), looks only at the name, or only at the
// full path (not the shown `~` path), or the order changes, or empty text keeps nothing.
#[test]
fn filter_matches_name_shown_path_and_full_path_ignoring_case_in_list_order() {
    let mut list = RecentList::default();
    list.opened(&p("/work/alpha"), 1);
    list.opened(&p("/home/ann/notes"), 2);
    list.opened(&p("/home/ann/src/beta"), 3);
    // The list order is: beta, notes, alpha.
    let home = Some(Path::new("/home/ann"));
    let found = |text: &str, home| list.filter(text, home).iter().map(|e| e.path.clone()).collect::<Vec<_>>();
    assert_eq!(found("ET", home), [p("/home/ann/src/beta")], "name, letter case ignored");
    assert_eq!(found("~/no", home), [p("/home/ann/notes")], "the shown path with ~");
    assert_eq!(found("~/no", None), Vec::<PathBuf>::new(), "without a home nothing is shown as ~");
    assert_eq!(found("/WORK/al", home), [p("/work/alpha")], "the full path");
    assert_eq!(found("A", home), [p("/home/ann/src/beta"), p("/home/ann/notes"), p("/work/alpha")], "order kept");
    assert_eq!(found("", home).len(), 3, "empty text keeps all");
    assert_eq!(found("zzz", home), Vec::<PathBuf>::new());
}

// Break (bug): `update` rewrites the file from its own model and loses what a newer build wrote (unknown
// top-level keys, unknown keys of a group), or moves a group's unknown keys away from their project.
#[test]
fn unknown_keys_survive_an_update_in_place() {
    let original = "# simple-ide: recently opened projects (state kept by the app)\nformat = 1\nfuture = top\n\
                    project = /p/a\nopened = 100\ncolor = red\nproject = /p/b\nopened = 50\nnote = hello\n";
    let (_dir, place) = scratch_with_list(original.as_bytes());
    assert_eq!(update(&place, Op::Opened(p("/p/b"), 200), soon()), Ok(None));
    let text = fs::read_to_string(list_file(&place)).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let at = |line: &str| lines.iter().position(|l| *l == line).unwrap_or_else(|| panic!("{line:?} lost in {text}"));
    assert!(at("format = 1") < at("future = top"), "{text}");
    assert!(at("future = top") < at("project = /p/b"), "a top-level key stays above the groups: {text}");
    assert!(at("future = top") < at("project = /p/a"), "{text}");
    // Each unknown key sits after its own project line and before the next project line.
    assert!(at("project = /p/b") < at("note = hello") && at("note = hello") < at("project = /p/a"), "{text}");
    assert!(at("project = /p/a") < at("color = red"), "{text}");
    let list = loaded(&place);
    assert_eq!(paths(&list), [p("/p/b"), p("/p/a")]);
    assert_eq!(list.entries()[0].opened, 200);

    // A removal keeps the rest of the file as well.
    assert_eq!(update(&place, Op::Removed(p("/p/b")), soon()), Ok(None));
    let text = fs::read_to_string(list_file(&place)).unwrap();
    assert!(text.contains("future = top\n") && text.contains("color = red\n"), "{text}");
    assert!(!text.contains("note = hello") && !text.contains("/p/b"), "the removed group goes whole: {text}");
}

// Break (bug): the path is written raw, so a name with a line break or a backslash splits or corrupts the
// list, or another folder is read back.
#[test]
fn odd_paths_survive_a_write_and_a_read() {
    let (_dir, place) = scratch();
    let odd = p("/p/line\nbreak\\and back");
    assert_eq!(update(&place, Op::Opened(odd.clone(), 7), soon()), Ok(None));
    assert_eq!(update(&place, Op::Opened(p("/p/plain"), 8), soon()), Ok(None));
    let list = loaded(&place);
    assert_eq!(paths(&list), [p("/p/plain"), odd]);
    assert_eq!(list.entries()[1].opened, 7);
}

// Break (bug): a window's change is lost to another's (read-apply-write without the lock); a write in
// place lets a reader see a half-written list and take it for an unreadable one.
#[test]
fn two_writers_lose_nothing_and_a_reader_never_sees_a_partial_list() {
    let (_dir, place) = scratch();
    let done = AtomicBool::new(false);
    let limit = Instant::now() + Duration::from_secs(20);
    let (reads, errors, shrank) = std::thread::scope(|scope| {
        let reader = scope.spawn(|| {
            let (mut reads, mut errors, mut shrank, mut last) = (0u32, Vec::new(), false, 0usize);
            while !done.load(Ordering::SeqCst) && reads < 200_000 && Instant::now() < limit {
                let (list, error) = load(&list_file(&place));
                errors.extend(error);
                shrank |= list.entries().len() < last;
                last = list.entries().len();
                reads += 1;
            }
            (reads, errors, shrank)
        });
        let writers: Vec<_> = (0..2)
            .map(|t| {
                let place = &place;
                scope.spawn(move || {
                    for i in 0..25u64 {
                        let deadline = Instant::now() + Duration::from_secs(15);
                        update(place, Op::Opened(p(&format!("/w{t}/p{i}")), i), deadline).expect("update");
                    }
                })
            })
            .collect();
        for writer in writers {
            writer.join().unwrap();
        }
        done.store(true, Ordering::SeqCst);
        reader.join().unwrap()
    });
    assert!(reads > 0);
    assert_eq!(errors, Vec::new(), "a reader never meets an error");
    assert!(!shrank, "a reader never sees fewer entries than it saw before");
    let list = loaded(&place);
    let got: BTreeSet<PathBuf> = paths(&list).into_iter().collect();
    let want: BTreeSet<PathBuf> = (0..2).flat_map(|t| (0..25).map(move |i| p(&format!("/w{t}/p{i}")))).collect();
    assert_eq!(list.entries().len(), 50);
    assert_eq!(got, want, "all 50 openings are there, none lost");
}

// Break (bug): a window hangs for good under a held lock, or writes anyway, or leaves a temporary file, or
// the lock stays taken after a failed attempt.
#[test]
fn a_held_lock_gives_lock_at_the_deadline_and_writes_nothing() {
    let original = b"format = 1\nproject = /p/a\nopened = 1\n";
    let (_dir, place) = scratch_with_list(original);
    let lock_path = place.state().join(LOCK);
    let holder = fs::OpenOptions::new().create(true).truncate(false).write(true).open(&lock_path).unwrap();
    holder.try_lock().expect("the test holds the lock");
    let started = Instant::now();
    let result = update(&place, Op::Opened(p("/p/b"), 2), started + Duration::from_millis(200));
    assert_eq!(result, Err(RecentError::Lock));
    assert!(started.elapsed() < Duration::from_secs(5), "it gives up at the deadline, it does not hang");
    assert_eq!(fs::read(list_file(&place)).unwrap(), original, "nothing written");
    assert_eq!(names(place.state()), set(&[LIST, LOCK]), "no temporary file");

    drop(holder);
    assert_eq!(update(&place, Op::Opened(p("/p/b"), 2), soon()), Ok(None), "the lock is free once released");
    assert_eq!(paths(&loaded(&place)), [p("/p/b"), p("/p/a")]);
}

// Break (bug): `load` repairs, truncates or overwrites a list it cannot read, or reports success with
// an empty list, or accepts a list of a newer format.
#[test]
fn a_garbage_list_gives_the_error_and_an_empty_list_and_keeps_its_bytes() {
    for bytes in GARBAGE {
        let (_dir, place) = scratch_with_list(bytes);
        let file = list_file(&place);
        let (list, error) = load(&file);
        assert!(list.entries().is_empty(), "{bytes:?}");
        match error {
            Some(RecentError::Format { path, .. }) => assert_eq!(path, file),
            other => panic!("{bytes:?}: expected Format, got {other:?}"),
        }
        assert_eq!(fs::read(&file).unwrap(), *bytes, "untouched");
        assert_eq!(names(place.state()), set(&[LIST]), "nothing else made");
    }
}

// Break (bug): a missing list is an error (the first start would show the
// unreadable-list notice) or `load` creates the file.
#[test]
fn a_missing_list_is_an_empty_list_without_error() {
    let (_dir, place) = scratch();
    let (list, error) = load(&list_file(&place));
    assert_eq!((list.entries().len(), error), (0, None));
    assert!(!place.state().exists(), "load makes nothing");
}

fn kept_seconds(kept: &Path) -> u64 {
    let name = kept.file_name().unwrap().to_string_lossy().into_owned();
    let tail = name.strip_prefix("recent-projects.unreadable-").unwrap_or_else(|| panic!("name {name}"));
    tail.parse().unwrap_or_else(|_| panic!("seconds in {name}"))
}

fn now_seconds() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
}

// Break (bug): the kept copy is lost (copy-less delete, wrong name, unreadable list left in place), or a
// second set-aside replaces an earlier kept file.
#[test]
fn set_aside_moves_the_list_to_a_new_unreadable_name_and_never_replaces() {
    let (_dir, place) = scratch_with_list(b"first garbage\n");
    let before = now_seconds();
    let kept = set_aside(&place, soon()).expect("set aside").expect("a file was set aside");
    let after = now_seconds();
    assert_eq!(kept.parent(), Some(place.state()));
    assert!((before..=after).contains(&kept_seconds(&kept)), "the name carries the Unix seconds");
    assert_eq!(fs::read(&kept).unwrap(), b"first garbage\n");
    assert!(!list_file(&place).exists(), "the list is moved, not copied");

    // Names of the seconds around now are taken already; a second garbage list must not replace any of them.
    let now = now_seconds();
    for s in now.saturating_sub(3)..now + 6 {
        let taken = place.state().join(format!("recent-projects.unreadable-{s}"));
        if !taken.exists() {
            fs::write(taken, b"old kept").unwrap();
        }
    }
    fs::write(list_file(&place), b"second garbage\n").unwrap();
    let second = set_aside(&place, soon()).unwrap().expect("set aside again");
    assert_ne!(second, kept);
    assert_eq!(fs::read(&second).unwrap(), b"second garbage\n");
    assert_eq!(fs::read(&kept).unwrap(), b"first garbage\n", "the first kept file is intact");
    let old = names(place.state()).into_iter().filter(|n| n.starts_with("recent-projects.unreadable-")).count();
    assert!(old >= 10, "no kept file was replaced, found {old}");
    for entry in fs::read_dir(place.state()).unwrap() {
        let entry = entry.unwrap();
        let content = fs::read(entry.path()).unwrap();
        assert!(
            !entry.file_name().to_string_lossy().starts_with("recent-projects.unreadable-")
                || [&b"old kept"[..], b"first garbage\n", b"second garbage\n"].contains(&content.as_slice()),
            "{:?} was replaced",
            entry.path()
        );
    }
}

// Break (bug): a list that another window repaired (or a missing one) is set aside anyway.
#[test]
fn set_aside_leaves_a_readable_or_missing_list_alone_and_says_so() {
    let readable = b"format = 1\nproject = /p/a\nopened = 1\n";
    let (_dir, place) = scratch_with_list(readable);
    assert_eq!(set_aside(&place, soon()), Ok(None));
    assert_eq!(fs::read(list_file(&place)).unwrap(), readable);
    assert!(!names(place.state()).iter().any(|n| n.contains("unreadable")));

    let (_dir2, empty) = scratch();
    assert_eq!(set_aside(&empty, soon()), Ok(None));
    assert!(!list_file(&empty).exists());
}

// Break (bug): `update` overwrites an unreadable list without keeping it, or does not say which file
// it kept (no notice), or reports a kept file when it set nothing aside.
#[test]
fn update_sets_an_unreadable_list_aside_first_and_names_the_kept_file() {
    for bytes in GARBAGE {
        let (_dir, place) = scratch_with_list(bytes);
        let kept = update(&place, Op::Opened(p("/p/a"), 5), soon()).expect("update").expect("the kept file's name");
        assert_eq!(fs::read(&kept).unwrap(), *bytes, "{bytes:?}: the kept copy is the old bytes");
        kept_seconds(&kept);
        let list = loaded(&place);
        assert_eq!(paths(&list), [p("/p/a")], "the opening is recorded in the new list");
    }
    // Nothing set aside: a readable list and a missing one.
    let (_dir, place) = scratch_with_list(b"format = 1\n");
    assert_eq!(update(&place, Op::Opened(p("/p/a"), 5), soon()), Ok(None));
    let (_dir2, fresh) = scratch();
    assert_eq!(update(&fresh, Op::Opened(p("/p/a"), 5), soon()), Ok(None));
    assert_eq!(paths(&loaded(&fresh)), [p("/p/a")], "the state folder is made on the first write");
}

// Break (bug): when the unreadable list cannot be moved, `update` writes over it anyway or swallows the
// error (nothing is overwritten).
#[cfg(unix)]
#[test]
fn update_on_an_unreadable_list_that_cannot_be_set_aside_fails_and_keeps_its_bytes() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, place) = scratch_with_list(b"<<<<<<< garbage\n");
    if user_ignores_modes(dir.path()) {
        eprintln!("SKIPPED: the user writes into a read-only folder (root), the list cannot be made immovable");
        return;
    }
    fs::write(place.state().join(LOCK), b"").unwrap();
    fs::set_permissions(place.state(), fs::Permissions::from_mode(0o500)).unwrap();
    let result = update(&place, Op::Opened(p("/p/a"), 5), soon());
    let set_result = set_aside(&place, soon());
    fs::set_permissions(place.state(), fs::Permissions::from_mode(0o755)).unwrap();
    let write = Err(RecentError::Write { path: list_file(&place), kind: io::ErrorKind::PermissionDenied });
    assert_eq!(result, write, "the error names the list that could not be moved");
    assert_eq!(set_result, write);
    assert_eq!(fs::read(list_file(&place)).unwrap(), b"<<<<<<< garbage\n");
    assert_eq!(names(place.state()), set(&[LIST, LOCK]));
}

// Break (bug): a failure to make the state folder panics, is reported as success, or leaves debris.
#[test]
fn a_state_folder_under_a_regular_file_gives_write_and_creates_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let blocker = dir.path().join("blocker");
    fs::write(&blocker, b"i am a file").unwrap();
    let place = Places::at(&blocker.join("state"));
    let result = update(&place, Op::Opened(p("/p/a"), 1), soon());
    assert!(matches!(result, Err(RecentError::Write { .. })), "{result:?}");
    assert_eq!(names(dir.path()), set(&["blocker"]));
    assert_eq!(fs::read(&blocker).unwrap(), b"i am a file");
}

// Break (bug): a write that fails halfway damages the list or leaves a `.tmp` behind.
#[cfg(unix)]
#[test]
fn a_read_only_state_folder_gives_write_keeps_the_list_and_leaves_no_temporary_file() {
    use std::os::unix::fs::PermissionsExt;
    let original = b"format = 1\nproject = /p/a\nopened = 1\n";
    let (dir, place) = scratch_with_list(original);
    if user_ignores_modes(dir.path()) {
        eprintln!("SKIPPED: the user writes into a read-only folder (root), nothing to check");
        return;
    }
    fs::write(place.state().join(LOCK), b"").unwrap();
    fs::set_permissions(place.state(), fs::Permissions::from_mode(0o500)).unwrap();
    let result = update(&place, Op::Opened(p("/p/b"), 2), soon());
    fs::set_permissions(place.state(), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(matches!(result, Err(RecentError::Write { .. })), "{result:?}");
    assert_eq!(fs::read(list_file(&place)).unwrap(), original);
    assert_eq!(names(place.state()), set(&[LIST, LOCK]));
}

// Break (bug): the list of the user's folders is readable by others where the state folder is open to them; or the
// mode of a temporary file that was left behind stays on the new list.
#[cfg(unix)]
#[test]
fn the_list_and_its_lock_are_the_users_alone_in_an_open_state_folder() {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, place) = scratch();
    let open = fs::Permissions::from_mode(0o755);
    fs::create_dir(place.state()).unwrap();
    fs::set_permissions(place.state(), open.clone()).unwrap();
    let left = list_file(&place).with_extension("tmp");
    fs::write(&left, b"left").unwrap();
    fs::set_permissions(&left, open).unwrap();
    update(&place, Op::Opened(p("/p/a"), 1), soon()).unwrap();
    for name in [LIST, LOCK] {
        let mode = fs::metadata(place.state().join(name)).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{name}");
    }
}

// Break (bug): stray files (temporary, backup, extra locks) pile up in the user's state folder.
#[test]
fn after_a_run_the_lock_file_and_the_list_are_the_only_files() {
    let (_dir, place) = scratch();
    update(&place, Op::Opened(p("/p/a"), 1), soon()).unwrap();
    update(&place, Op::Opened(p("/p/b"), 2), soon()).unwrap();
    update(&place, Op::Removed(p("/p/a")), soon()).unwrap();
    assert_eq!(set_aside(&place, soon()), Ok(None));
    assert_eq!(names(place.state()), set(&[LIST, LOCK]));
    assert_eq!(paths(&loaded(&place)), [p("/p/b")]);
}

// Break (bug): `update` writes a group's unknown keys after `opened`, so a newer build's key between
// `project` and `opened` moves and the file differs from what that build wrote.
#[test]
fn an_unknown_key_between_project_and_opened_stays_there() {
    let original = "format = 1\nproject = /p/a\ncolor = red\nopened = 100\nproject = /p/b\nopened = 50\nnote = x\n";
    let (_dir, place) = scratch_with_list(original.as_bytes());
    assert_eq!(update(&place, Op::Opened(p("/p/b"), 200), soon()), Ok(None));
    let text = fs::read_to_string(list_file(&place)).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    let at = |line: &str| lines.iter().position(|l| *l == line).unwrap_or_else(|| panic!("{line:?} lost in {text}"));
    assert_eq!(at("color = red"), at("project = /p/a") + 1, "{text}");
    assert_eq!(at("opened = 100"), at("color = red") + 1, "{text}");
    assert_eq!(at("opened = 200"), at("project = /p/b") + 1, "the new time replaces the old value in place: {text}");
    assert_eq!(at("note = x"), at("opened = 200") + 1, "{text}");
}

// Breaks (bug): the list of an older build is lost at the update, or put back over the newer one.
#[test]
fn the_list_of_an_older_build_is_taken_over_once() {
    let dir = tempfile::tempdir().unwrap();
    let (new, old) = (Places::at(&dir.path().join("new")), Places::at(&dir.path().join("old")));
    adopt(&new, &old).unwrap();
    assert!(!list_file(&new).exists());

    let later = || Instant::now() + Duration::from_secs(5);
    update(&old, Op::Opened("/work/a".into(), 1), later()).unwrap();
    adopt(&new, &old).unwrap();
    assert_eq!(load(&list_file(&new)).0, load(&list_file(&old)).0);

    update(&new, Op::Removed("/work/a".into()), later()).unwrap();
    adopt(&new, &old).unwrap();
    assert!(load(&list_file(&new)).0.entries().is_empty());
}

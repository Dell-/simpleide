//! Tests of the store of signed settings, through its public functions. Scratch folders only.

use crate::places::Places;
use crate::private_file;
use crate::recent::{self, Op};
use crate::side::{Document, SideError, Written};
use crate::signed::{Answer, Look, Read, Versions, answer, check, look, read, shown_name, write};
use crate::test_limits::in_bounds;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const ALL: [&str; 4] = ["keys", "layout", "tree", "hidden"];
const CONFLICT: &[u8] = b"<<<<<<< HEAD\npanel = a\n=======\npanel = b\n>>>>>>> other\n";

/// A scratch installation and the projects beside it.
struct Home {
    scratch: tempfile::TempDir,
    places: Places,
}

impl Home {
    fn new() -> Home {
        let scratch = tempfile::tempdir().unwrap();
        let places = Places::at(&scratch.path().join("home"));
        Home { scratch, places }
    }

    fn project(&self, name: &str) -> PathBuf {
        let project = self.scratch.path().join(name);
        fs::create_dir(&project).unwrap();
        project
    }

    /// A project that was opened once: the key and its record are made.
    fn opened(&self, name: &str) -> PathBuf {
        let project = self.project(name);
        self.check(&project);
        project
    }

    fn check(&self, project: &Path) -> Look {
        check(&self.places, project).unwrap()
    }

    fn look(&self, project: &Path) -> Look {
        look(&self.places, project).unwrap()
    }

    /// The opening with this answer to its question.
    fn answer_all(&self, project: &Path, choice: Answer) {
        let arrived = self.check(project).arrived;
        assert!(!arrived.is_empty(), "there is a question to answer");
        answer(&self.places, project, &arrived, choice).unwrap();
    }

    fn read(&self, project: &Path, concern: &'static str) -> Result<Read, SideError> {
        read(&self.places, project, concern)
    }

    /// The window writes `panel = <value>`.
    fn write(&self, project: &Path, concern: &'static str, value: &str) -> Result<Written, SideError> {
        let pairs = vec![("panel".to_string(), value.as_bytes().to_vec())];
        let document = Document::new(&format!("# {concern}"), &["panel"], pairs);
        write(&self.places, project, concern, &document, None)
    }

    fn key(&self) -> PathBuf {
        self.places.state().join("installation-key")
    }

    fn records(&self) -> Vec<PathBuf> {
        fs::read_dir(self.places.state().join("signed")).unwrap().map(|entry| entry.unwrap().path()).collect()
    }
}

/// What `write` makes of `panel = <value>`, and what a clone would bring.
fn bytes(concern: &str, value: &str) -> Vec<u8> {
    format!("# {concern}\nformat = 1\npanel = {value}\n").into_bytes()
}

fn path(project: &Path, name: &str) -> PathBuf {
    project.join(".side").join(name)
}

fn put(project: &Path, name: &str, content: impl AsRef<[u8]>) {
    let file = path(project, name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, content).unwrap();
}

fn delete(project: &Path, name: &str) {
    fs::remove_file(path(project, name)).unwrap();
}

fn names(versions: &Versions) -> Vec<String> {
    versions.names().map(str::to_string).collect()
}

fn value(read: Result<Read, SideError>) -> String {
    match read {
        Ok(Read::File(document)) => String::from_utf8(document.pairs()[0].1.clone()).unwrap(),
        other => panic!("expected the file, got {other:?}"),
    }
}

fn unsigned<T>(project: &Path, name: &str) -> Result<T, SideError> {
    Err(SideError::Unsigned { path: path(project, name) })
}

fn quiet(look: &Look) -> bool {
    look.arrived.is_empty() && look.refused.is_empty() && look.gone.is_empty() && look.unseen.is_none()
}

/// Every file under `dir` with its bytes.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut all = BTreeMap::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            all.extend(snapshot(&path));
            all.insert(path, Vec::new());
        } else {
            let content = fs::read(&path).unwrap();
            all.insert(path, content);
        }
    }
    all
}

// A moved project keeps its settings. Bugs: the app asks about what it wrote itself, at the next opening, after git changed the line endings, or
// after the project was moved; a version known elsewhere not noted in this project's record.
#[test]
fn what_the_app_wrote_is_never_asked_about() {
    let home = Home::new();
    let project = home.opened("project");
    for concern in ALL {
        assert!(matches!(home.write(&project, concern, "mine"), Ok(Written::Created(_))), "{concern}");
        assert_eq!(fs::read(path(&project, concern)).unwrap(), bytes(concern, "mine"));
    }
    let asks_nothing = |project: &Path| {
        for _ in 0..2 {
            let look = home.check(project);
            assert!(quiet(&look), "{look:?}");
        }
        for concern in ALL {
            assert_eq!(value(home.read(project, concern)), "mine", "{concern}");
        }
    };
    asks_nothing(&project);
    for concern in ALL {
        let crlf = String::from_utf8(bytes(concern, "mine")).unwrap().replace('\n', "\r\n");
        put(&project, concern, crlf);
    }
    asks_nothing(&project);

    let old_records = home.records();
    assert_eq!(old_records.len(), 1);
    let moved = home.scratch.path().join("moved");
    fs::rename(&project, &moved).unwrap();
    asks_nothing(&moved);
    fs::remove_file(&old_records[0]).unwrap();
    asks_nothing(&moved);
}

// Bug: an answer about a file that nothing reads lets it in as `keys` once it is renamed.
#[test]
fn an_accepted_unused_file_renamed_to_keys_is_asked_about() {
    let stray: &[&str] =
        if cfg!(target_os = "linux") { &[".old.1.0.tmp", "notes", "KEYS"] } else { &[".old.1.0.tmp", "notes"] };
    for name in stray {
        let home = Home::new();
        let project = home.project("project");
        put(&project, name, bytes("keys", "theirs"));
        let arrived = home.check(&project).arrived;
        assert!(!arrived.has("keys"), "{name}");
        answer(&home.places, &project, &arrived, Answer::Accept).unwrap();
        assert!(quiet(&home.check(&project)), "{name}");

        fs::rename(path(&project, name), path(&project, "keys")).unwrap();
        assert!(home.look(&project).arrived.has("keys"), "{name}");
        assert_eq!(home.read(&project, "keys"), unsigned(&project, "keys"), "{name}");
        assert!(home.check(&project).arrived.has("keys"), "{name}");
    }
}

// Bug: the file is judged, then read again, and a pull in between is returned as signed.
#[test]
fn a_read_returns_only_the_bytes_that_it_judged() {
    let home = Home::new();
    let project = home.opened("project");
    home.write(&project, "layout", "mine").unwrap();
    // A long record, so that judging takes a while and the file changes meanwhile.
    let record = home.records().remove(0);
    let mut lines = fs::read_to_string(&record).unwrap();
    for n in 0..20_000 {
        lines.push_str(&format!("tree + {n:032x}\n"));
    }
    fs::write(&record, lines).unwrap();

    let stop = AtomicBool::new(false);
    let next = home.scratch.path().join("next");
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for content in [bytes("layout", "mine"), bytes("layout", "theirs")].iter().cycle() {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                fs::write(&next, content).unwrap();
                fs::rename(&next, path(&project, "layout")).unwrap();
            }
        });
        let start = Instant::now();
        let (mut signed, mut refused, mut wrong) = (0, 0, None);
        while (signed == 0 || refused == 0 || signed + refused < 300) && start.elapsed() < Duration::from_secs(20) {
            match home.read(&project, "layout") {
                Ok(Read::File(document)) if document.pairs()[0].1 == b"mine" => signed += 1,
                Err(SideError::Unsigned { .. }) => refused += 1,
                other => {
                    wrong = Some(format!("{other:?}"));
                    break;
                }
            }
        }
        // Before any assertion: a panic with the writer still running would never end.
        stop.store(true, Ordering::Relaxed);
        assert_eq!(wrong, None);
        assert!(signed > 0 && refused > 0, "both versions were met: {signed} and {refused}");
    });
}

// An older build's copy counts only while the project never had the file. Bugs: the older build's layout lost at the second opening, or back after a deletion or a refusal; a
// read that signs what it was asked to judge.
#[test]
fn a_read_says_whether_the_project_ever_had_the_file() {
    let home = Home::new();
    let project = home.opened("fresh");
    let never = Ok(Read::Missing { was_here: false });
    let had = Ok(Read::Missing { was_here: true });
    assert_eq!(home.read(&project, "layout"), never);
    home.check(&project);
    home.check(&project);
    home.write(&project, "tree", "mine").unwrap();
    put(&project, "notes", "stray");
    home.answer_all(&project, Answer::Accept);
    assert_eq!(home.read(&project, "layout"), never, "lines of other files do not count");

    let written = home.opened("written");
    home.write(&written, "layout", "mine").unwrap();
    assert_eq!(value(home.read(&written, "layout")), "mine");
    delete(&written, "layout");
    assert_eq!(home.read(&written, "layout"), had);
    home.check(&written);
    assert_eq!(home.read(&written, "layout"), had, "after the deletion was noted");

    let accepted = home.project("accepted");
    put(&accepted, "layout", bytes("layout", "theirs"));
    home.answer_all(&accepted, Answer::Accept);
    assert_eq!(value(home.read(&accepted, "layout")), "theirs");
    delete(&accepted, "layout");
    assert_eq!(home.read(&accepted, "layout"), had);

    let refused = home.project("refused");
    put(&refused, "layout", bytes("layout", "refused"));
    home.answer_all(&refused, Answer::Defaults);
    assert_eq!(home.read(&refused, "layout"), Ok(Read::Refused));
    delete(&refused, "layout");
    assert_eq!(home.read(&refused, "layout"), had);

    put(&project, "layout", bytes("layout", "unknown"));
    for _ in 0..2 {
        assert_eq!(home.read(&project, "layout"), unsigned(&project, "layout"));
    }
}

// Bugs: a refused file asked about at each opening; a refused line kept and signed; one write lifting the refusal of
// other files; a refusal that counts in another project, or gives way to an acceptance there.
#[test]
fn a_refusal_holds_until_the_file_is_replaced_and_only_here() {
    let home = Home::new();
    let project = home.project("project");
    let theirs = b"# layout\nformat = 1\npanel = theirs\nforeign = line\n";
    put(&project, "layout", theirs);
    put(&project, "tree", bytes("tree", "theirs"));
    home.answer_all(&project, Answer::Defaults);
    for look in [home.check(&project), home.look(&project)] {
        assert!(look.arrived.is_empty(), "{look:?}");
        assert!(look.refused.has("layout") && look.refused.has("tree"), "{look:?}");
    }

    put(&project, "layout", bytes("layout", "newer"));
    let look = home.check(&project);
    assert_eq!(names(&look.arrived), ["layout"]);
    assert_eq!(names(&look.refused), ["tree"]);

    put(&project, "layout", theirs);
    assert!(matches!(home.write(&project, "layout", "mine"), Ok(Written::Replaced(_))));
    assert_eq!(fs::read(path(&project, "layout")).unwrap(), bytes("layout", "mine"));
    assert_eq!(value(home.read(&project, "layout")), "mine");
    assert_eq!(names(&home.check(&project).refused), ["tree"]);
    assert_eq!(fs::read(path(&project, "tree")).unwrap(), bytes("tree", "theirs"));

    let other = home.project("other");
    put(&other, "tree", bytes("tree", "theirs"));
    let look = home.check(&other);
    assert!(look.arrived.has("tree") && look.refused.is_empty(), "{look:?}");
    answer(&home.places, &other, &look.arrived, Answer::Accept).unwrap();
    assert_eq!(home.read(&project, "tree"), Ok(Read::Refused));
    assert!(home.check(&project).refused.has("tree"));
}

// Bugs: Restore Settings over a version that nobody was asked about; an answer that signs whatever stands there now,
// or what arrived after the question.
#[test]
fn an_answer_holds_for_the_versions_it_was_given() {
    for choice in [Answer::Accept, Answer::Defaults] {
        let home = Home::new();
        let project = home.opened("project");
        put(&project, "layout", bytes("layout", "shown"));
        let shown = home.look(&project).arrived;
        put(&project, "layout", bytes("layout", "later"));
        put(&project, "tree", bytes("tree", "later"));
        answer(&home.places, &project, &shown, choice).unwrap();

        assert_eq!(home.write(&project, "layout", "mine"), unsigned(&project, "layout"), "{choice:?}");
        assert_eq!(home.write(&project, "tree", "mine"), unsigned(&project, "tree"), "{choice:?}");
        assert_eq!(home.read(&project, "layout"), unsigned(&project, "layout"), "{choice:?}");
        assert_eq!(fs::read(path(&project, "layout")).unwrap(), bytes("layout", "later"));
        assert_eq!(fs::read(path(&project, "tree")).unwrap(), bytes("tree", "later"));
        let arrived = home.look(&project).arrived;
        assert!(arrived.has("layout") && arrived.has("tree"), "{choice:?}: {arrived:?}");

        put(&project, "layout", bytes("layout", "shown"));
        match choice {
            Answer::Accept => assert_eq!(value(home.read(&project, "layout")), "shown"),
            Answer::Defaults => assert_eq!(home.read(&project, "layout"), Ok(Read::Refused)),
        }
    }
}

// Bugs: one unsigned file stops the writes of all; a latch that keeps a file unsaved after a known version came back.
#[test]
fn each_write_judges_its_own_file_anew() {
    let home = Home::new();
    let project = home.opened("project");
    home.write(&project, "layout", "first").unwrap();
    put(&project, "tree", bytes("tree", "theirs"));
    assert!(matches!(home.write(&project, "layout", "second"), Ok(Written::Replaced(_))));

    put(&project, "layout", bytes("layout", "theirs"));
    assert_eq!(home.write(&project, "layout", "third"), unsigned(&project, "layout"));
    // `git checkout` brings back an older version of this window's own.
    put(&project, "layout", bytes("layout", "first"));
    assert!(matches!(home.write(&project, "layout", "third"), Ok(Written::Replaced(_))));
    assert_eq!(fs::read(path(&project, "layout")).unwrap(), bytes("layout", "third"));
}

// Bugs: a file that cannot be read asked about (there is nothing to accept), or never saved again; a pipe or an
// endless link opened.
#[test]
fn an_unreadable_file_is_noted_at_the_opening_and_replaced_by_the_next_write() {
    if !in_bounds(module_path!(), "an_unreadable_file_is_noted_at_the_opening_and_replaced_by_the_next_write") {
        return;
    }
    let mut cases = vec!["conflict marks", "too large"];
    if cfg!(unix) {
        cases.extend(["pipe", "endless link", "no permission"]);
    }
    for case in cases {
        let home = Home::new();
        let project = home.project("project");
        let layout = path(&project, "layout");
        put(&project, "layout", CONFLICT);
        match case {
            "too large" => fs::write(&layout, vec![b'#'; 1024 * 1024 + 1]).unwrap(),
            #[cfg(unix)]
            "pipe" => {
                fs::remove_file(&layout).unwrap();
                assert!(std::process::Command::new("mkfifo").arg(&layout).status().unwrap().success());
            }
            #[cfg(unix)]
            "endless link" => {
                fs::remove_file(&layout).unwrap();
                std::os::unix::fs::symlink("/dev/zero", &layout).unwrap();
            }
            #[cfg(unix)]
            "no permission" => {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&layout, fs::Permissions::from_mode(0o000)).unwrap();
                if fs::read(&layout).is_ok() {
                    eprintln!("SKIPPED: permissions do not stop this user (root)");
                    continue;
                }
            }
            _ => {}
        }
        let look = home.check(&project);
        assert!(look.arrived.is_empty() && look.refused.is_empty(), "{case}: {look:?}");
        assert!(matches!(home.write(&project, "layout", "mine"), Ok(Written::Replaced(_))), "{case}");
        assert_eq!(value(home.read(&project, "layout")), "mine", "{case}");
    }
}

// Bugs: conflict marks that a pull leaves under an open window written over; a readable version that follows a noted
// unreadable one taken as known.
#[test]
fn a_file_that_became_unreadable_later_is_unknown_and_a_readable_one_is_asked_about() {
    let home = Home::new();
    let project = home.opened("project");
    home.write(&project, "layout", "mine").unwrap();
    put(&project, "layout", CONFLICT);
    assert_eq!(home.write(&project, "layout", "next"), unsigned(&project, "layout"));
    assert_eq!(fs::read(path(&project, "layout")).unwrap(), CONFLICT);
    assert!(home.look(&project).arrived.has("layout"));

    home.check(&project);
    put(&project, "layout", bytes("layout", "theirs"));
    assert!(home.check(&project).arrived.has("layout"));
}

// A deleted file is told once. Bugs: a deletion told at every opening or never; `look` noting it; a deletion told that the app did not
// lose (never there, refused, or the project's folder gone); a known version that came back not noted again.
#[test]
fn a_deleted_file_is_told_once_by_the_opening() {
    let home = Home::new();
    let project = home.opened("project");
    assert!(home.check(&project).gone.is_empty(), "no file ever");
    let gone = |project: &Path| {
        let mut gone = home.check(project).gone;
        gone.sort_unstable();
        gone
    };

    for round in ["first", "back and deleted again"] {
        home.write(&project, "layout", round).unwrap();
        home.write(&project, "tree", round).unwrap();
        delete(&project, "layout");
        delete(&project, "tree");
        let before = (snapshot(home.places.state()), snapshot(&project));
        let look = home.look(&project);
        assert!(quiet(&look), "{look:?}");
        assert_eq!((snapshot(home.places.state()), snapshot(&project)), before, "look writes nothing");
        assert_eq!(gone(&project), ["layout", "tree"], "{round}");
        assert_eq!(gone(&project), [""; 0], "{round}");
    }

    put(&project, "keys", bytes("keys", "theirs"));
    put(&project, "notes", "stray");
    home.answer_all(&project, Answer::Defaults);
    delete(&project, "keys");
    delete(&project, "notes");
    assert_eq!(gone(&project), [""; 0], "what was refused, and what nothing reads");

    home.write(&project, "layout", "mine").unwrap();
    put(&project, "layout", bytes("layout", "theirs"));
    home.answer_all(&project, Answer::Defaults);
    put(&project, "layout", bytes("layout", "mine"));
    home.check(&project);
    delete(&project, "layout");
    assert_eq!(gone(&project), ["layout"], "the version that came back was noted again");

    home.write(&project, "layout", "mine").unwrap();
    let aside = home.scratch.path().join("aside");
    fs::rename(&project, &aside).unwrap();
    let absent = check(&home.places, &project).map(|look| look.gone).unwrap_or_default();
    assert!(absent.is_empty(), "no project folder");
    fs::rename(&aside, &project).unwrap();
    delete(&project, "layout");
    assert_eq!(gone(&project), ["layout"], "nothing was noted while the folder was away");
}

// A write that restores a deleted file says so. Bugs: a deleted file made again without a word, or told at every write, or told when there was none.
#[test]
fn a_write_says_restored_when_it_makes_a_deleted_file_again() {
    let home = Home::new();
    let project = home.opened("project");
    assert!(matches!(home.write(&project, "layout", "a"), Ok(Written::Created(_))), "no line yet");
    for value in ["b", "c"] {
        delete(&project, "layout");
        let written = home.write(&project, "layout", value);
        assert!(matches!(written, Ok(Written::Restored(_))), "{value}: {written:?}");
        assert_eq!(fs::read(path(&project, "layout")).unwrap(), bytes("layout", value));
        assert!(matches!(home.write(&project, "layout", "next"), Ok(Written::Replaced(_))));
        assert!(home.check(&project).gone.is_empty(), "the write already told of it");
    }

    put(&project, "layout", bytes("layout", "theirs"));
    home.answer_all(&project, Answer::Defaults);
    delete(&project, "layout");
    assert!(matches!(home.write(&project, "layout", "d"), Ok(Written::Created(_))), "after a refusal");

    delete(&project, "layout");
    assert_eq!(home.check(&project).gone, ["layout"]);
    assert!(matches!(home.write(&project, "layout", "e"), Ok(Written::Created(_))), "after it was told");
}

// Bug: the signature of a first write that failed makes the next opening tell of a file that never was.
#[cfg(unix)]
#[test]
fn a_first_write_that_fails_is_no_deletion() {
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new();
    let project = home.opened("project");
    let side = project.join(".side");
    fs::create_dir(&side).unwrap();
    fs::set_permissions(&side, fs::Permissions::from_mode(0o500)).unwrap();
    if fs::write(side.join("probe"), "x").is_ok() {
        eprintln!("SKIPPED: permissions do not stop this user (root)");
        return;
    }
    let written = home.write(&project, "layout", "mine");
    fs::set_permissions(&side, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(matches!(written, Err(SideError::Write { .. })), "{written:?}");
    assert_eq!(home.check(&project).gone, [""; 0]);
}

// What an older build left is taken unasked, once. Bugs: a project from before the signatures asked about its own layout; `keys` or a stray file signed with
// it; a project not opened here, or one with a record, signed silently; signed at every opening.
#[test]
fn only_layout_and_tree_of_a_listed_project_without_a_record_are_signed_unasked() {
    let home = Home::new();
    let listed = |name: &str| {
        let project = home.project(name);
        let deadline = Instant::now() + Duration::from_secs(1);
        recent::update(&home.places, Op::Opened(project.clone(), 1), deadline).unwrap();
        project
    };
    let fill = |project: &Path, value: &str| {
        for concern in ALL {
            put(project, concern, bytes(concern, value));
        }
        put(project, "notes", value);
    };

    let old = listed("old");
    fill(&old, "old");
    let look = home.check(&old);
    assert_eq!(names(&look.arrived), ["keys", "hidden", "notes"]);
    assert!(look.refused.is_empty() && look.gone.is_empty(), "{look:?}");
    assert_eq!(value(home.read(&old, "layout")), "old");
    assert_eq!(value(home.read(&old, "tree")), "old");
    assert_eq!(home.read(&old, "keys"), unsigned(&old, "keys"));
    assert_eq!(home.read(&old, "hidden"), unsigned(&old, "hidden"));
    put(&old, "layout", bytes("layout", "pulled"));
    assert!(home.check(&old).arrived.has("layout"), "only once");

    let unlisted = home.project("unlisted");
    fill(&unlisted, "clone");
    let checked_empty = listed("checked-empty");
    home.check(&checked_empty);
    fill(&checked_empty, "later");
    for project in [unlisted, checked_empty] {
        let arrived = home.check(&project).arrived;
        assert!(ALL.iter().all(|concern| arrived.has(concern)), "{project:?}: {arrived:?}");
        assert_eq!(names(&arrived).len(), 5);
    }
}

// Bugs: an opening that dirties `git status`; no record without a file, so that a later clone is signed unasked.
#[test]
fn a_project_without_side_gets_a_record_and_nothing_else() {
    let home = Home::new();
    let project = home.project("project");
    let look = home.check(&project);
    assert!(quiet(&look), "{look:?}");
    assert_eq!(fs::read_dir(&project).unwrap().count(), 0);
    assert_eq!(home.records().len(), 1);
}

// Bugs: a key made behind the question's back, so that nothing asks; a use that goes on without a key; a damaged
// key that stays or is destroyed.
#[test]
fn without_a_key_only_the_opening_makes_one_and_then_all_is_asked_once() {
    for damaged in [None, Some("not a key")] {
        let home = Home::new();
        let project = home.project("project");
        put(&project, "layout", bytes("layout", "mine"));
        home.answer_all(&project, Answer::Accept);
        put(&project, "tree", bytes("tree", "theirs"));
        let shown = home.look(&project).arrived;
        match damaged {
            Some(text) => fs::write(home.key(), text).unwrap(),
            None => fs::remove_file(home.key()).unwrap(),
        }

        let errors = [
            look(&home.places, &project).err(),
            home.read(&project, "layout").err(),
            home.write(&project, "layout", "next").err(),
            answer(&home.places, &project, &shown, Answer::Accept).err(),
        ];
        for (index, error) in errors.into_iter().enumerate() {
            assert_eq!(error.expect("an error").path(), home.key(), "function {index}, {damaged:?}");
        }
        assert_eq!(fs::read_to_string(home.key()).ok().as_deref(), damaged);
        assert_eq!(fs::read(path(&project, "layout")).unwrap(), bytes("layout", "mine"));

        let arrived = home.check(&project).arrived;
        assert!(arrived.has("layout") && arrived.has("tree"), "{damaged:?}: {arrived:?}");
        answer(&home.places, &project, &arrived, Answer::Accept).unwrap();
        assert!(quiet(&home.check(&project)), "{damaged:?}");
        let kept = fs::read_dir(home.places.state())
            .unwrap()
            .filter(|entry| entry.as_ref().unwrap().file_name().to_string_lossy().contains(".unreadable-"))
            .count();
        assert_eq!(kept, usize::from(damaged.is_some()));
    }
}

// Bugs: a lock held by another process waited for without end, or passed by: a key made, a file written that could
// not be signed, an answer lost in silence.
#[test]
fn a_held_lock_stops_what_must_be_noted() {
    if !in_bounds(module_path!(), "a_held_lock_stops_what_must_be_noted") {
        return;
    }
    let home = Home::new();
    let project = home.opened("project");
    home.write(&project, "layout", "mine").unwrap();
    put(&project, "tree", bytes("tree", "theirs"));
    let shown = home.look(&project).arrived;
    let lock = home.places.state().join("signed.lock");
    let other = private_file::lock(&lock, Instant::now() + Duration::from_secs(1)).unwrap().expect("the lock is free");

    assert!(matches!(answer(&home.places, &project, &shown, Answer::Accept), Err(SideError::Locked { .. })));
    assert!(home.write(&project, "layout", "next").is_err());
    assert_eq!(fs::read(path(&project, "layout")).unwrap(), bytes("layout", "mine"));

    fs::remove_file(home.key()).unwrap();
    assert!(matches!(check(&home.places, &project), Err(SideError::Locked { .. })));
    assert_eq!(look(&home.places, &project).expect_err("no key").path(), home.key());
    assert!(!home.key().exists());
    drop(other);
}

/// Control characters, line breaks and the signs that turn the direction of text.
fn is_safe(text: &str) -> bool {
    !text.chars().any(|c| {
        c.is_control()
            || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    })
}

// Bug: a stranger's text rewrites or floods the question; cutting by bytes panics.
#[test]
fn shown_names_have_no_control_or_direction_signs_and_80_characters_at_most() {
    assert_eq!(shown_name("old/my layout.txt"), "old/my layout.txt");
    let hostile = "a\nb\r\tc\u{1b}[2J\u{7f}\u{85}\u{061c}\u{200e}\u{200f}\u{202a}\u{202e}\u{2066}\u{2069}z";
    let shown = shown_name(hostile);
    assert!(is_safe(&shown), "{shown:?}");
    assert!(shown.starts_with('a') && shown.ends_with('z'), "{shown:?}");
    for long in ["x".repeat(300), "\u{e9}".repeat(300), "\u{1f600}".repeat(300)] {
        let shown = shown_name(&long);
        let first = long.chars().next().unwrap();
        assert!(shown.chars().count() <= 80, "{}", shown.chars().count());
        assert!(shown.chars().filter(|&c| c == first).count() >= 40, "{shown}");
    }
}

// Bugs: a path that rewrites the question; the app's own file behind the strays, where "and more" hides it; `and`
// that loses one side.
#[cfg(unix)]
#[test]
fn the_names_of_a_question_are_safe_and_the_apps_own_come_first() {
    let home = Home::new();
    let project = home.project("project");
    put(&project, "tree", bytes("tree", "theirs"));
    let deep = format!("{}/{}", "d".repeat(150), "f".repeat(150));
    for name in [".first", "a\nb", "c\u{202e}d", deep.as_str()] {
        put(&project, name, "x");
    }
    let first = home.check(&project).arrived;
    let shown = names(&first);
    assert_eq!(shown.len(), 5, "{shown:?}");
    assert_eq!(shown[0], "tree");
    assert!(shown.iter().all(|name| is_safe(name) && name.chars().count() <= 80), "{shown:?}");
    assert!(first.has("tree") && !first.has("layout"));

    put(&project, "keys", bytes("keys", "theirs"));
    put(&project, "tree", bytes("tree", "newer"));
    let second = home.look(&project).arrived;
    put(&project, "tree", bytes("tree", "theirs"));
    let both = first.and(second);
    assert!(both.has("tree") && both.has("keys"));
    assert!(names(&both)[..2].contains(&"keys".to_string()), "{:?}", names(&both));
    answer(&home.places, &project, &both, Answer::Accept).unwrap();
    assert!(quiet(&home.check(&project)));
    put(&project, "tree", bytes("tree", "newer"));
    assert!(quiet(&home.check(&project)));
}

// Over a bound only the three files are judged. Bugs: the opening fails or drops the three files when the rest is over a bound; what was not
// looked at is signed by the answer.
#[test]
fn over_a_bound_the_question_is_about_the_three_files_and_the_rest_stays_unknown() {
    let home = Home::new();
    let project = home.project("project");
    put(&project, "layout", bytes("layout", "theirs"));
    for n in 0..201 {
        put(&project, &format!("stray{n}"), "x");
    }
    let look = home.check(&project);
    assert_eq!(names(&look.arrived), ["layout"]);
    assert!(matches!(look.unseen, Some(SideError::TooMuch { .. })), "{:?}", look.unseen);
    answer(&home.places, &project, &look.arrived, Answer::Accept).unwrap();
    assert_eq!(value(home.read(&project, "layout")), "theirs");
    assert!(home.check(&project).arrived.is_empty());

    delete(&project, "stray0");
    assert_eq!(names(&home.check(&project).arrived).len(), 200);
}

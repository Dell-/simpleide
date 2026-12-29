//! Tests of the judged write, with a `Seal` of the test's own. Scratch projects only.

use super::fixtures_tests::*;
use super::{Baseline, Found, Seal, SideError, Standing, Written, write_sealed};
use crate::test_limits::in_bounds;
use std::cell::RefCell;
use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

/// What the seal was asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Seen {
    Lines(Vec<u8>),
    Unreadable(Vec<u8>),
    NoBytes,
}

#[derive(Debug, Clone, Copy)]
enum Say {
    Signed,
    Refused,
    Unknown,
}

fn standing(say: Say) -> Standing {
    match say {
        Say::Signed => Standing::Signed,
        Say::Refused => Standing::Refused,
        Say::Unknown => Standing::Unknown,
    }
}

type OnSign<'a> = Box<dyn Fn(&[u8]) -> Result<(), SideError> + 'a>;

struct Judge<'a> {
    say: Box<dyn Fn(&Seen) -> Say + 'a>,
    on_sign: OnSign<'a>,
    seen: RefCell<Vec<Seen>>,
    signed: RefCell<Vec<Vec<u8>>>,
}

impl<'a> Judge<'a> {
    fn new(say: impl Fn(&Seen) -> Say + 'a) -> Self {
        Judge {
            say: Box::new(say),
            on_sign: Box::new(|_| Ok(())),
            seen: RefCell::default(),
            signed: RefCell::default(),
        }
    }

    fn says(say: Say) -> Self {
        Judge::new(move |_| say)
    }
}

impl Seal for Judge<'_> {
    fn standing(&self, found: Found) -> Standing {
        let seen = match found {
            Found::Lines(bytes) => Seen::Lines(bytes.to_vec()),
            Found::Unreadable(bytes) => Seen::Unreadable(bytes.to_vec()),
            Found::NoBytes(reason) => {
                assert!(!reason.is_empty());
                Seen::NoBytes
            }
        };
        let say = (self.say)(&seen);
        self.seen.borrow_mut().push(seen);
        standing(say)
    }

    fn sign(&self, bytes: &[u8]) -> Result<(), SideError> {
        self.signed.borrow_mut().push(bytes.to_vec());
        (self.on_sign)(bytes)
    }
}

/// The window holds `panel = new`.
fn write(project: &Path, baseline: Option<&Baseline>, judge: &Judge) -> Result<Written, SideError> {
    write_sealed(project, CONCERN, &doc(&[("panel", "new")]), baseline, judge)
}

fn new_bytes() -> Vec<u8> {
    file_bytes(&["panel = new"])
}

fn unsigned(project: &Path) -> Result<Written, SideError> {
    Err(SideError::Unsigned { path: layout_file(project) })
}

// What a write does with a file of lines, by what is known of it. Bugs: a foreign line merged and signed; a refused line kept and
// signed with the rest; a signed file's lines lost; the file judged by other bytes; other bytes signed than written.
#[test]
fn the_write_follows_what_is_known_of_the_file() {
    let none = project();
    let judge = Judge::says(Say::Unknown);
    assert_eq!(write(none.path(), None, &judge), Ok(Written::Created(Baseline(new_bytes()))), "no file");
    assert_eq!(disk(none.path()), new_bytes());
    assert_eq!(*judge.signed.borrow(), [new_bytes()]);

    let found = file_bytes(&["panel = old", "other = x"]);
    let merged = file_bytes(&["panel = new", "other = x"]);
    for (say, expected) in [(Say::Signed, &merged), (Say::Refused, &new_bytes())] {
        let project = project();
        put(project.path(), &found);
        let judge = Judge::says(say);
        let result = write(project.path(), None, &judge);
        assert_eq!(result, Ok(Written::Replaced(Baseline(expected.clone()))), "{say:?}");
        assert_eq!(&disk(project.path()), expected, "{say:?}");
        assert_eq!(*judge.seen.borrow(), [Seen::Lines(found.clone())], "{say:?}");
        assert_eq!(*judge.signed.borrow(), std::slice::from_ref(expected), "{say:?}");
    }

    let foreign = project();
    put(foreign.path(), &found);
    let judge = Judge::says(Say::Unknown);
    assert_eq!(write(foreign.path(), None, &judge), unsigned(foreign.path()));
    assert_eq!(disk(foreign.path()), found);
    assert!(judge.signed.borrow().is_empty());

    let same = project();
    put(same.path(), &new_bytes());
    assert_eq!(write(same.path(), None, &Judge::says(Say::Signed)), Ok(Written::Unchanged));
}

// The write table for what cannot be read. Bugs: conflict marks or an oversized file of a pull replaced; a told one
// never replaced, so nothing is saved again.
#[test]
fn an_unreadable_file_is_replaced_only_when_it_is_refused() {
    let conflict = b"<<<<<<< HEAD\npanel = a\n=======\npanel = b\n>>>>>>> other\n".to_vec();
    let large = vec![b'#'; 1024 * 1024 + 1];
    for (bytes, seen) in [(&conflict, Seen::Unreadable(conflict.clone())), (&large, Seen::NoBytes)] {
        let project = project();
        put(project.path(), bytes);
        let judge = Judge::says(Say::Unknown);
        assert_eq!(write(project.path(), None, &judge), unsigned(project.path()));
        assert_eq!(&disk(project.path()), bytes);
        assert_eq!(*judge.seen.borrow(), [seen]);
        assert!(judge.signed.borrow().is_empty());

        let result = write(project.path(), None, &Judge::says(Say::Refused));
        assert_eq!(result, Ok(Written::Replaced(Baseline(new_bytes()))));
        assert_eq!(disk(project.path()), new_bytes());
    }
}

// The same for what gives no bytes. Bugs: a pipe or an endless link opened; taken as "no file" and written over.
#[cfg(unix)]
#[test]
fn a_pipe_an_endless_link_and_a_locked_file_are_judged_without_their_bytes() {
    use std::os::unix::fs::{FileTypeExt, PermissionsExt, symlink};
    if !in_bounds(module_path!(), "a_pipe_an_endless_link_and_a_locked_file_are_judged_without_their_bytes") {
        return;
    }
    for case in ["pipe", "endless link", "no permission"] {
        let project = project();
        let path = layout_file(project.path());
        put(project.path(), b"");
        match case {
            "pipe" => {
                fs::remove_file(&path).unwrap();
                assert!(std::process::Command::new("mkfifo").arg(&path).status().unwrap().success());
            }
            "endless link" => {
                fs::remove_file(&path).unwrap();
                symlink("/dev/zero", &path).unwrap();
            }
            _ => {
                fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
                if fs::read(&path).is_ok() {
                    eprintln!("SKIPPED: permissions do not stop this user (root)");
                    continue;
                }
            }
        }
        let kind = || fs::symlink_metadata(&path).unwrap().file_type();
        let before = kind();
        let judge = Judge::says(Say::Unknown);
        assert_eq!(write(project.path(), None, &judge), unsigned(project.path()), "{case}");
        assert_eq!(kind().is_fifo(), before.is_fifo(), "{case}");
        assert_eq!(kind().is_symlink(), before.is_symlink(), "{case}");
        assert_eq!(*judge.seen.borrow(), [Seen::NoBytes], "{case}");

        let result = write(project.path(), None, &Judge::says(Say::Refused));
        assert_eq!(result, Ok(Written::Replaced(Baseline(new_bytes()))), "{case}");
        assert!(kind().is_file(), "{case}");
        assert_eq!(disk(project.path()), new_bytes(), "{case}");
    }
}

// Bugs: the judged write writes through a linked `.side`, or signs what it cannot write; it no longer sweeps
// what a window that died left.
#[test]
fn the_folder_rules_of_the_store_hold_for_the_judged_write() {
    let blocked = project();
    fs::write(blocked.path().join(".side"), "a file").unwrap();
    let judge = Judge::says(Say::Signed);
    assert!(matches!(write(blocked.path(), None, &judge), Err(SideError::Write { .. })));
    assert!(judge.signed.borrow().is_empty());

    #[cfg(unix)]
    {
        let outside = tempfile::tempdir().unwrap();
        fs::remove_file(blocked.path().join(".side")).unwrap();
        std::os::unix::fs::symlink(outside.path(), blocked.path().join(".side")).unwrap();
        assert!(matches!(write(blocked.path(), None, &judge), Err(SideError::Write { .. })));
        assert!(names(outside.path()).is_empty());
        assert!(judge.signed.borrow().is_empty());
    }

    let project = project();
    put(project.path(), &file_bytes(&["panel = old"]));
    let leftover = project.path().join(".side/.layout.1.0.tmp");
    fs::write(&leftover, "rest").unwrap();
    age(&leftover, Duration::from_secs(100_000));
    write(project.path(), None, &Judge::says(Say::Signed)).unwrap();
    assert_eq!(names(&project.path().join(".side")), ["layout".to_string()].into());
}

// Bug: a line that another window saved since this one read the file is dropped.
#[test]
fn lines_another_window_saved_since_the_read_are_merged() {
    let project = project();
    let baseline = Baseline(file_bytes(&["panel = old"]));
    put(project.path(), &file_bytes(&["panel = old", "other = theirs"]));
    write(project.path(), Some(&baseline), &Judge::says(Say::Signed)).unwrap();
    assert_eq!(disk(project.path()), file_bytes(&["panel = new", "other = theirs"]));
}

// Bug: the file is read once to be judged and again to be merged, so the signature vouches for what a pull brought
// between.
#[test]
fn the_bytes_judged_are_the_bytes_merged() {
    let project = project();
    let ours = file_bytes(&["panel = old"]);
    let pulled = file_bytes(&["panel = old", "other = foreign"]);
    put(project.path(), &ours);
    let judge = Judge::new(|seen| {
        if *seen == Seen::Lines(ours.clone()) {
            put(project.path(), &pulled);
            Say::Signed
        } else {
            Say::Unknown
        }
    });
    let result = write(project.path(), None, &judge);
    for signed in judge.signed.borrow().iter() {
        assert_eq!(*signed, new_bytes());
    }
    match result {
        Ok(_) => assert_eq!(disk(project.path()), new_bytes()),
        Err(error) => {
            assert_eq!(Err(error), unsigned(project.path()));
            assert_eq!(disk(project.path()), pulled);
        }
    }
}

// Bugs: the file replaced before its signature is kept (a crash then asks about the app's own write); a write that
// goes on without a signature.
#[test]
fn the_signature_comes_first_and_without_it_nothing_changes() {
    for old in [Some(file_bytes(&["panel = old"])), None] {
        let project = project();
        if let Some(bytes) = &old {
            put(project.path(), bytes);
        }
        let at_signing = RefCell::new(Vec::new());
        let mut judge = Judge::says(Say::Signed);
        judge.on_sign = Box::new(|_| {
            at_signing.borrow_mut().push(fs::read(layout_file(project.path())).ok());
            let kind = io::ErrorKind::StorageFull;
            Err(SideError::Write { path: "record".into(), kind })
        });
        assert!(write(project.path(), None, &judge).is_err());
        assert_eq!(*at_signing.borrow(), std::slice::from_ref(&old));
        assert_eq!(fs::read(layout_file(project.path())).ok(), old);
        if old.is_some() {
            assert_eq!(names(&project.path().join(".side")), ["layout".to_string()].into());
        }
    }
}

// Bug: a failed rename after the signature reported as written, or its temporary file left in the project.
#[test]
fn a_rename_that_fails_is_an_error_and_leaves_no_temporary() {
    let project = project();
    let mut judge = Judge::says(Say::Signed);
    judge.on_sign = Box::new(|_| {
        fs::create_dir_all(layout_file(project.path()).join("in-the-way")).unwrap();
        Ok(())
    });
    assert!(matches!(write(project.path(), None, &judge), Err(SideError::Write { .. })));
    assert_eq!(judge.signed.borrow().len(), 1);
    assert_eq!(names(&project.path().join(".side")), ["layout".to_string()].into());
}

// Bug: a link's lines, a file elsewhere on this machine, copied into the project and signed.
#[cfg(unix)]
#[test]
fn a_link_to_signed_lines_is_replaced_by_the_apps_own_lines() {
    let project = project();
    let outside = tempfile::tempdir().unwrap();
    let target = outside.path().join("elsewhere");
    let elsewhere = file_bytes(&["panel = old", "other = private"]);
    fs::write(&target, &elsewhere).unwrap();
    fs::create_dir(project.path().join(".side")).unwrap();
    std::os::unix::fs::symlink(&target, layout_file(project.path())).unwrap();

    let judge = Judge::says(Say::Signed);
    write(project.path(), None, &judge).unwrap();
    assert!(fs::symlink_metadata(layout_file(project.path())).unwrap().is_file());
    assert_eq!(disk(project.path()), new_bytes());
    assert_eq!(*judge.signed.borrow(), [new_bytes()]);
    assert_eq!(fs::read(&target).unwrap(), elsewhere);
}

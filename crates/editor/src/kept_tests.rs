use super::*;

fn keeper(home: &Path) -> Keeper {
    Keeper::new(home.join("unsaved"))
}

fn files(home: &Path) -> usize {
    fs::read_dir(home.join("unsaved")).map_or(0, Iterator::count)
}

fn text_of(found: Found) -> Option<String> {
    match found {
        Found::Edits(edits) => Some(edits.text),
        _ => None,
    }
}

// Breaks: edits lost or mixed up between files, a base that is not the edited version, a live tab's edits taken by a
// second one, texts that others can read.
#[test]
fn edits_come_back_to_their_file_once_the_tab_is_gone() {
    let home = tempfile::tempdir().unwrap();
    let (a, b) = (Path::new("/p/a\nx.txt"), Path::new("/p/b.txt"));
    let mut first = keeper(home.path());
    first.keep(a, 7, ["one\n", "\u{441}\u{442}\u{430}\u{440}\u{435}"].into_iter()).unwrap();
    first.keep(a, 8, ["one\n", "\u{43D}\u{43E}\u{432}\u{435}\n"].into_iter()).unwrap();
    assert!(matches!(keeper(home.path()).find(a), Found::Elsewhere));
    assert!(matches!(keeper(home.path()).find(b), Found::Nothing));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = home.path().join("unsaved");
        assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        for entry in fs::read_dir(dir).unwrap() {
            assert_eq!(entry.unwrap().metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
    }
    drop(first);
    let mut next = keeper(home.path());
    let Found::Edits(edits) = next.find(a) else { panic!("the edits are gone") };
    assert_eq!(edits, Edits { text: "one\n\u{43D}\u{43E}\u{432}\u{435}\n".into(), base: 8 });
    next.forget().unwrap();
    assert_eq!(files(home.path()), 0);
}

// Breaks: a renamed file's edits stay under the old name, or two tabs' edits of one file overwrite each other.
#[test]
fn a_rename_moves_the_edits_and_every_tab_has_its_own() {
    let home = tempfile::tempdir().unwrap();
    let (old, new) = (Path::new("/p/old"), Path::new("/p/new"));
    let mut one = keeper(home.path());
    one.keep(old, 1, ["one"].into_iter()).unwrap();
    one.keep(new, 1, ["one"].into_iter()).unwrap();
    let mut two = keeper(home.path());
    two.keep(new, 1, ["two"].into_iter()).unwrap();
    drop(one);
    assert!(matches!(keeper(home.path()).find(old), Found::Nothing));
    let mut third = keeper(home.path());
    assert_eq!(text_of(third.find(new)).as_deref(), Some("one"), "the other tab still lives");
    two.forget().unwrap();
    assert_eq!(files(home.path()), 2);
}

// Breaks: a damaged or cut text is shown as the user's edits, or deleted.
#[test]
fn a_damaged_text_is_left_alone() {
    let home = tempfile::tempdir().unwrap();
    let file = Path::new("/p/a");
    keeper(home.path()).keep(file, 1, ["text"].into_iter()).unwrap();
    let edits = keeper(home.path()).texts_of(file).remove(0);
    let whole = fs::read(&edits).unwrap();
    for damaged in [&whole[..HEAD.len() + 20], b"simple-ide unsaved edits 2\n", b""] {
        fs::write(&edits, damaged).unwrap();
        assert!(matches!(keeper(home.path()).find(file), Found::Nothing));
        assert_eq!(fs::read(&edits).unwrap(), damaged);
    }
}

// Breaks: a leftover of a crash in the middle of a write stops every later one of that tab.
#[test]
fn a_write_after_a_crash_in_the_middle_of_one_works() {
    let home = tempfile::tempdir().unwrap();
    let file = Path::new("/p/a");
    keeper(home.path()).keep(file, 1, ["old"].into_iter()).unwrap();
    let edits = keeper(home.path()).texts_of(file).remove(0);
    fs::write(edits.with_extension("new"), "half").unwrap();
    let mut next = keeper(home.path());
    assert_eq!(text_of(next.find(file)).as_deref(), Some("old"));
    next.keep(file, 1, ["new"].into_iter()).unwrap();
    drop(next);
    assert_eq!(text_of(keeper(home.path()).find(file)).as_deref(), Some("new"));
}

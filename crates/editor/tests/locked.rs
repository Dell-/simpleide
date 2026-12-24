//! When a file opens locked: who may write it, and what the notice says.

mod common;

use editor::file::{Encoding, Endings, TextFormat};
use editor::text::{self, Locked};

#[cfg(unix)]
mod by_permission {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt, symlink};
    use std::path::Path;

    use editor::disk::writable;

    use super::common::{is_root, skipped, write};

    // Bug caught: a read-only file, or another owner's file that the save's rename would take over, opening editable.
    #[test]
    fn only_a_file_the_user_can_write_and_keeps_is_writable() {
        if is_root() {
            skipped("only_a_file_the_user_can_write_and_keeps_is_writable", "root writes any file and keeps its owner");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let mine = write(dir.path(), "mine.txt", b"a");
        let locked = write(dir.path(), "locked.txt", b"a");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o444)).unwrap();
        let link = dir.path().join("link.txt");
        symlink(&locked, &link).unwrap();
        // `/dev/null` is another owner's file that its mode lets everyone write.
        let cases = [
            (mine.as_path(), true),
            (locked.as_path(), false),
            (link.as_path(), false),
            (Path::new("/dev/null"), false),
            (&dir.path().join("missing.txt"), false),
        ];
        for (path, expected) in cases {
            assert_eq!(writable(path), expected, "{}", path.display());
        }
    }
}

// Bug caught: a UTF-16 file called "not UTF-8", two reasons at once, or words that differ from the expected ones.
#[test]
fn a_locked_file_says_the_one_reason_in_the_expected_words() {
    let format = |encoding, exact| TextFormat { encoding, endings: Endings::Lf, exact };
    let words = |lead: &str, rest: &str, tooltip, no_permission| {
        Some(Locked { lead: lead.into(), rest: rest.into(), tooltip, no_permission })
    };
    let utf16 = words(
        "a.txt is not valid UTF-16:",
        "shown read-only; parts that are not valid UTF-16 show as \u{fffd}. It cannot be saved here.",
        "Read-only: not valid UTF-16",
        false,
    );
    let cases = [
        (Encoding::Utf8, true, true, None),
        (
            Encoding::Utf8,
            true,
            false,
            words("Read-only:", "you have no permission to write a.txt.", "Read-only: no permission to write", true),
        ),
        (
            Encoding::Utf8,
            false,
            false,
            words(
                "a.txt is not UTF-8:",
                "shown read-only; bytes that are not UTF-8 show as \u{fffd}. It cannot be saved here.",
                "Read-only: not UTF-8",
                false,
            ),
        ),
        (
            Encoding::Utf8Bom,
            false,
            true,
            words(
                "a.txt is not valid UTF-8:",
                "shown read-only; bytes that are not valid UTF-8 show as \u{fffd}. It cannot be saved here.",
                "Read-only: not valid UTF-8",
                false,
            ),
        ),
        (Encoding::Utf16Le, false, true, utf16.clone()),
        (Encoding::Utf16Be, false, true, utf16),
    ];
    for (encoding, exact, writable, expected) in cases {
        assert_eq!(text::locked("a.txt", &format(encoding, exact), writable), expected, "{encoding:?} {exact} {writable}");
    }
}

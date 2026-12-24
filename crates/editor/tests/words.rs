//! What the toasts and notice bars of the Editor say.

use std::io::ErrorKind;

use editor::file::{LargeReason, OpenReason};
use editor::save::SaveReason;
use editor::text;

// Bug caught: a second line that does not say what to do for the reason, a folder's mode blamed on the file, or a
// Debug-style reason.
#[test]
fn a_failed_save_says_what_to_do_for_its_reason() {
    let kept = "Your edits are kept in the tab.";
    let cases = [
        (SaveReason::PermissionDenied, false, "permission denied", "Change the file's permissions and save again."),
        (
            SaveReason::PermissionDenied,
            true,
            "no permission to write to its folder",
            "Change the permissions of the folder /p/src and save again.",
        ),
        (SaveReason::DiskFull, false, "the disk is full", "Free some disk space and save again."),
        (SaveReason::FolderGone, false, "its folder is gone", "Create the folder /p/src and save again."),
        (
            SaveReason::SetAside(".a.rs.7.0.save.old".into()),
            false,
            "the replace stopped halfway",
            "The version on disk is now beside it as .a.rs.7.0.save.old. Save again.",
        ),
        (
            SaveReason::Other(ErrorKind::ReadOnlyFilesystem),
            false,
            "read-only filesystem or storage medium",
            "Save again, or copy the text elsewhere.",
        ),
        (
            SaveReason::Other(ErrorKind::IsADirectory),
            false,
            "a folder has its name",
            "Move or rename the folder, then save again.",
        ),
        (SaveReason::Other(ErrorKind::Other), false, "an unexpected error", "Save again, or copy the text elsewhere."),
    ];
    for (reason, folder_closed, said, todo) in cases {
        let toast = text::save_failed("/p/src/a.rs", &reason, "/p/src", folder_closed);
        assert_eq!(toast.title, format!("Cannot save /p/src/a.rs: {said}."));
        assert_eq!(toast.detail, format!("{kept} {todo}"));
        assert_eq!(&toast.title[toast.path.clone()], "/p/src/a.rs");
        let mono = toast.detail_path.clone().map(|range| &toast.detail[range]);
        assert_eq!(mono, todo.contains("/p/src").then_some("/p/src"), "{reason:?}");
    }
}

// Bug caught: a size in the lead of a file that is not large by its size, a reason that reads as another, or a rest
// that differs between the reasons.
#[test]
fn a_large_file_says_why_it_is_read_in_parts() {
    let rest = "read-only, read in parts as you scroll. Line numbers appear once the lines before them are counted.";
    let bytes = 60 * 1024 * 1024;
    for (reason, lead) in [
        (LargeReason::Size, "server.log is large (60 MB):"),
        (LargeReason::Lines, "server.log has more than 2 million lines:"),
        (LargeReason::LongLine, "server.log has a line longer than 16 KB:"),
    ] {
        let words = text::large("server.log", reason, bytes);
        assert_eq!((words.lead.as_str(), words.rest.as_str()), (lead, rest));
        assert_eq!(words.tooltip, "Large file: read-only");
        assert!(!words.no_permission);
    }
}

// Bug caught: a failed read named with the save's words, or with no reason.
#[test]
fn a_failed_read_of_a_large_file_says_why() {
    let toast = text::read_failed("/p/big.log", ErrorKind::PermissionDenied);
    assert_eq!(toast.title, "Cannot read /p/big.log: permission denied.");
    assert_eq!(&toast.title[toast.path.clone()], "/p/big.log");
    assert_eq!(toast.detail, "The rows already shown are kept. Close the tab and open the file again.");
    let shortened = text::read_failed("/p/big.log", ErrorKind::UnexpectedEof);
    assert_eq!(shortened.title, "Cannot read /p/big.log: it became shorter.");
    assert_eq!(shortened.detail, "What was past the new end is no longer in the file. Close the tab and open the file again.");
}

// Bug caught: wrong words in the compare view, a failed Compare worded as a failed open, or no word on what to do.
#[test]
fn the_compare_view_and_its_failures_say_the_expected_words() {
    assert_eq!((text::COMPARE, text::BACK_TO_EDITING, text::YOUR_EDITS), ("Compare", "Back to Editing", "Your edits"));
    let bar = ("Comparing a.rs:".to_string(), "the disk's version (left) with your edits (right).");
    assert_eq!(text::comparing("a.rs"), bar);
    assert_eq!(text::on_disk("Yesterday, 18:02"), "On disk (changed Yesterday, 18:02)");
    assert_eq!(
        text::changed_on_disk("/p/a.rs").detail,
        "Compare your version with the disk's, or overwrite the disk's version."
    );
    let again = text::changed_again("/p/a.rs");
    assert_eq!(again.title, "Cannot save /p/a.rs: it changed on disk again.");
    assert_eq!(again.detail, "Check the newer version on the left, then choose Overwrite again.");
    let under = text::changed_under_compare("/p/a.rs");
    assert_eq!(under.title, "Cannot save /p/a.rs: it changed on disk.");
    assert_eq!(under.detail, "Choose Overwrite or Back to Editing above the two versions.");

    let kept = "Your edits are kept in the tab.";
    let cases = [
        (OpenReason::Unreadable, "permission denied", " Check the file's permissions, then choose Compare again."),
        (OpenReason::Gone, "it no longer exists", " Save writes the file again."),
        (OpenReason::NotText, "not a text file", ""),
    ];
    for (reason, said, todo) in cases {
        let toast = text::cannot_compare("/p/a.rs", reason);
        assert_eq!(toast.title, format!("Cannot compare /p/a.rs: {said}."));
        assert_eq!(&toast.title[toast.path], "/p/a.rs");
        assert_eq!(toast.detail, format!("{kept}{todo}"));
    }
    let toast = text::too_long_a_line_to_compare("/p/a.rs");
    assert_eq!(toast.title, "Cannot compare /p/a.rs: it has a line longer than 64 KB.");
    assert_eq!((&toast.title[toast.path], toast.detail.as_str()), ("/p/a.rs", kept));
    let toast = text::too_large_to_compare("/p/a.rs", LargeReason::Size, 50 << 20);
    assert_eq!((toast.title.as_str(), toast.detail.as_str()), ("Cannot compare /p/a.rs: it is large (50 MB).", kept));
}

// Bug caught: a reason worded otherwise than expected, one general second line for every reason,
// or a file named by its name alone, which two files can share.
#[test]
fn a_file_that_cannot_open_says_its_reason_and_what_to_do() {
    let zero = "It holds a zero byte. Text files and images open here.";
    let utf16 = "It looks like UTF-16 without a byte-order mark, which is not read here.";
    let permission = "Check the file's permissions, then open it again.";
    let gone = "It was deleted or renamed outside simple-ide.";
    let not_regular = "Folders, pipes and devices do not open in the editor.";
    let damaged = "The file is damaged or not in a format simple-ide reads.";
    let room = "Hide or close a panel, then open the file again.";
    let cases = [
        (text::cannot_open("/p/a", OpenReason::NotText), "not a text file", zero),
        (text::cannot_open("/p/a", OpenReason::Utf16NoMark), "not a text file", utf16),
        (text::cannot_open("/p/a", OpenReason::Unreadable), "permission denied", permission),
        (text::cannot_open("/p/a", OpenReason::Gone), "it no longer exists", gone),
        (text::cannot_open("/p/a", OpenReason::NotRegular), "not a regular file", not_regular),
        (text::cannot_open("/p/a", OpenReason::NotImage), "not an image", damaged),
        (text::unreadable_picture("/p/a"), "not a readable image", damaged),
        (text::no_room("/p/a"), "not enough room", room),
    ];
    for (toast, reason, detail) in cases {
        assert_eq!(toast.title, format!("Cannot open /p/a: {reason}."));
        assert_eq!(toast.detail, detail);
        assert_eq!(&toast.title[toast.path.clone()], "/p/a");
    }
}

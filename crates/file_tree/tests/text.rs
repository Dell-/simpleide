//! The tree's words, byte for byte.

use std::io::ErrorKind;

use file_tree::{cannot_read, reading_folder};

// Breaks: the copied one-line `io_reason` drifts from the frame's (not lower case, or the kind's name instead of its
// text). A bug. The second kind catches a copy that only knows the one case.
#[test]
fn the_unreadable_row_gives_the_systems_reason_in_lower_case() {
    assert_eq!(cannot_read(ErrorKind::PermissionDenied), "Cannot read: permission denied");
    assert_eq!(cannot_read(ErrorKind::NotFound), "Cannot read: entity not found");
}

// Breaks: the count is not grouped by thousands, or one entry is "1 entries". A bug.
#[test]
fn the_reading_text_groups_thousands_and_counts_one_entry_in_the_singular() {
    assert_eq!(reading_folder(4210), "Reading folder… 4,210 entries");
    assert_eq!(reading_folder(1_234_567), "Reading folder… 1,234,567 entries");
    assert_eq!(reading_folder(999), "Reading folder… 999 entries");
    assert_eq!(reading_folder(1000), "Reading folder… 1,000 entries");
    assert_eq!(reading_folder(1), "Reading folder… 1 entry");
    assert_eq!(reading_folder(0), "Reading folder… 0 entries");
}

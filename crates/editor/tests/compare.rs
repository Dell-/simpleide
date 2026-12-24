//! The patch of the compare view: the disk's text at the left, the tab's at the right.

use editor::compare::patch;

// Bug caught: the sides swapped, unchanged lines left out, or a missing final newline not said.
#[test]
fn the_patch_holds_both_texts_whole_from_the_disk_to_the_edits() {
    let patch = patch("one\ntwo\nthree\nfour\nfive\nsix\nseven\nold", "one\n2\nthree\nfour\nfive\nsix\nseven\nnew\n", "a.rs");
    assert_eq!(
        patch.text,
        "--- a/a.rs\n+++ b/a.rs\n@@ -1,8 +1,8 @@\n one\n-two\n+2\n three\n four\n five\n six\n seven\n-old\n\\ No newline at end of file\n+new\n"
    );
    assert_eq!((patch.removed, patch.inserted), (vec![2..3, 8..9], vec![2..3, 8..9]));
}

// Bug caught: a hunk of an empty side numbered from 1, or a name that breaks the header.
#[test]
fn an_empty_side_and_an_odd_name_keep_the_header_readable() {
    let patch = patch("", "a\nb\n", "x\ty\n.rs");
    assert_eq!(patch.text, "--- a/x_y_.rs\n+++ b/x_y_.rs\n@@ -0,0 +1,2 @@\n+a\n+b\n");
    assert!(patch.removed.is_empty());
    assert_eq!(patch.inserted, std::iter::once(1..3).collect::<Vec<_>>());
}

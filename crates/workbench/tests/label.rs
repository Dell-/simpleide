//! The one rule for a label that the kept layout and the terminals' hand-over both write.

use workbench::label_of;

#[test]
fn a_label_has_no_control_character_and_at_most_256_characters() {
    assert_eq!(label_of("a\u{1b}[31m b\n\\="), "a[31m b\\=");
    assert_eq!(label_of("a\u{202a}\u{202e}b\u{2066}\u{2069}c"), "abc");
    assert_eq!(label_of(&"\u{457}".repeat(300)), "\u{457}".repeat(256));
}

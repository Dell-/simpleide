//! What a double click takes together, the rule of the kit's text tab.

use editor::large::Reach;

use super::copy::{File, chars};
use super::*;

/// The word the thread finds at character `at` of the one line `line`.
fn word_at(line: &str, at: usize) -> String {
    let (start, end) = File::new(format!("{line}\n"), BLOCK).reach(chars(0, at), Reach::Word);
    let count = line.chars().count();
    let mut found = (0..=count).filter(|&from| chars(0, from) == start);
    let from = found.next_back().expect("a start in the first row");
    let to = (0..=count).find(|&to| chars(0, to) == end).expect("an end in the first row");
    line.chars().skip(from).take(to - from).collect()
}

// Breaks (bug): a word of a script the text tab joins taken letter by letter; a sign that ends a word there joined here.
#[test]
fn a_word_is_what_a_text_tab_takes() {
    let cases = [
        // Latin and Cyrillic.
        ("naïve café", 2, "naïve"),
        ("cafe\u{301} x", 1, "cafe\u{301}"),
        ("1920×1080", 1, "1920"),
        ("6÷3", 0, "6"),
        ("\u{401}\u{43b}\u{43a}\u{430}\u{482}\u{451}\u{436}", 1, "\u{401}\u{43b}\u{43a}\u{430}"),
        // Greek.
        ("\u{1F19}\u{3BB}\u{3BB}\u{3B7}\u{3BD}\u{3B9}\u{3BA}\u{1F74} \u{3B3}\u{3BB}\u{1FF6}\u{3C3}\u{3C3}\u{3B1}", 3, "\u{1F19}\u{3BB}\u{3BB}\u{3B7}\u{3BD}\u{3B9}\u{3BA}\u{1F74}"),
        ("\u{3BA}\u{3AC}\u{3BD}\u{3B5}\u{3B9}\u{3C2}\u{37E} \u{3BD}\u{3B1}\u{3B9}", 2, "\u{3BA}\u{3AC}\u{3BD}\u{3B5}\u{3B9}\u{3C2}"),
        // Devanagari: a virama, a spacing vowel sign, the danda.
        ("\u{928}\u{92E}\u{938}\u{94D}\u{924}\u{947}\u{964} \u{926}\u{941}\u{928}\u{93F}\u{92F}\u{93E}", 2, "\u{928}\u{92E}\u{938}\u{94D}\u{924}\u{947}"),
        ("\u{928}\u{92E}\u{938}\u{94D}\u{924}\u{947}\u{964} \u{926}\u{941}\u{928}\u{93F}\u{92F}\u{93E}", 12, "\u{926}\u{941}\u{928}\u{93F}\u{92F}\u{93E}"),
        // Korean.
        ("\u{C548}\u{B155}\u{D558}\u{C138}\u{C694}, \u{314B}\u{314B}\u{314B}", 2, "\u{C548}\u{B155}\u{D558}\u{C138}\u{C694}"),
        ("\u{C548}\u{B155}\u{D558}\u{C138}\u{C694}, \u{314B}\u{314B}\u{314B}", 8, "\u{314B}\u{314B}\u{314B}"),
        // Hebrew: points, a cantillation mark, the maqaf.
        ("\u{5E9}\u{5B8}\u{5C1}\u{5DC}\u{5D5}\u{5B9}\u{5DD}\u{5BE}x", 0, "\u{5E9}\u{5B8}\u{5C1}\u{5DC}\u{5D5}\u{5B9}\u{5DD}"),
        ("\u{5D0}\u{591}\u{5D1} \u{5D2}", 0, "\u{5D0}\u{591}\u{5D1}"),
        // Arabic: harakat, the comma, the question mark.
        ("\u{645}\u{64F}\u{62D}\u{64E}\u{645}\u{64E}\u{651}\u{62F}\u{64C}\u{60C} \u{643}\u{64A}\u{641}\u{61F}", 2, "\u{645}\u{64F}\u{62D}\u{64E}\u{645}\u{64E}\u{651}\u{62F}\u{64C}"),
        ("\u{645}\u{64F}\u{62D}\u{64E}\u{645}\u{64E}\u{651}\u{62F}\u{64C}\u{60C} \u{643}\u{64A}\u{641}\u{61F}", 11, "\u{643}\u{64A}\u{641}"),
        // No spaces to break on.
        ("\u{4E2D}\u{6587}\u{5B57}", 1, "\u{6587}"),
    ];
    let wrong: Vec<_> = cases
        .iter()
        .map(|&(line, at, word)| (line, word, word_at(line, at)))
        .filter(|(_, word, got)| got != word)
        .collect();
    assert!(wrong.is_empty(), "(line, word, got): {wrong:?}");
}

// Breaks (bug): a word with no bound, or one that stops elsewhere than the text tab's.
#[test]
fn a_word_goes_128_characters_to_either_side() {
    let line = "a".repeat(300);
    let (start, end) = File::new(line, BLOCK).reach(chars(0, 150), Reach::Word);
    assert_eq!((start, end), (chars(0, 22), chars(0, 279)));
}

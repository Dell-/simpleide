pub const LONGEST_LABEL: usize = 256;

/// A tab's title as the kept layout and the terminals' hand-over write it, and as a question may show it.
pub fn label_of(text: &str) -> String {
    // Characters that turn the writing direction would make one name look like another.
    let turns = |c| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    text.chars().filter(|&c| !c.is_control() && !turns(c)).take(LONGEST_LABEL).collect()
}

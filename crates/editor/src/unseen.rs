//! Characters a reader does not see, or that change the order of those he does: in a text he is to approve they are
//! written out, so that it reads as it is.

use std::borrow::Cow;

/// `text` with each such character as its code, `<U+202E>`; tabs and line breaks stay, and so do accents, and the joiners
/// and selectors that shape an emoji or the letters of a script that needs them.
pub fn reveal(text: &str) -> Cow<'_, str> {
    if !text.contains(is_unseen) {
        return Cow::Borrowed(text);
    }
    let mut shown = String::with_capacity(text.len() + 16);
    let mut before = None;
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        if is_unseen(c) && !shapes(before, c, rest.peek().copied()) {
            shown.push_str(&format!("<U+{:04X}>", u32::from(c)));
        } else {
            shown.push(c);
        }
        before = Some(c);
    }
    Cow::Owned(shown)
}

fn is_unseen(c: char) -> bool {
    (c.is_control() && !matches!(c, '\t' | '\n'))
        || matches!(
            c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{70f}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
                | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
                | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}'
        )
}

/// Whether the joiner or selector `c` changes what is drawn between these two characters.
fn shapes(before: Option<char>, c: char, after: Option<char>) -> bool {
    let is = |of: fn(char) -> bool, one: Option<char>| one.is_some_and(of);
    match c {
        '\u{fe0f}' => is(is_emoji, before) || after == Some('\u{20e3}'),
        '\u{200d}' if is(is_emoji, after) => is(is_emoji, before) || before == Some('\u{fe0f}'),
        '\u{200c}' | '\u{200d}' => is(is_joined_letter, before) && is(is_joined_letter, after),
        _ => false,
    }
}

fn is_emoji(c: char) -> bool {
    matches!(
        c,
        '\u{a9}' | '\u{ae}' | '\u{203c}' | '\u{2049}' | '\u{2122}' | '\u{2139}' | '\u{2190}'..='\u{27ff}'
            | '\u{2900}'..='\u{2bff}' | '\u{3030}' | '\u{303d}' | '\u{3297}' | '\u{3299}' | '\u{1f000}'..='\u{1faff}'
    )
}

/// Letters and signs of the Arabic, Indic, Myanmar, Khmer and Mongolian blocks.
fn is_joined_letter(c: char) -> bool {
    matches!(
        c,
        '\u{620}'..='\u{8ff}' | '\u{900}'..='\u{dff}' | '\u{1000}'..='\u{109f}' | '\u{1780}'..='\u{17b3}'
            | '\u{17b6}'..='\u{17ff}' | '\u{1820}'..='\u{18af}' | '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // Breaks (bug): a text approved by its look holds a turned direction, a hidden character or a lone return.
    #[test]
    fn what_is_not_seen_is_written_out_and_the_rest_stays() {
        let hidden = "a\u{202e}b\u{200b}\r\u{feff}\u{e0041}";
        assert_eq!(reveal(hidden), "a<U+202E>b<U+200B><U+000D><U+FEFF><U+E0041>");
        let plain = "\tcafe\u{301} \u{1f468}\u{200d}\u{1f469} \u{5d0}\n";
        assert_eq!(reveal(plain), plain);
    }

    // Breaks (bug): a hidden payload of selectors, or a joiner that makes two names of what looks like one.
    #[test]
    fn a_selector_or_a_joiner_stays_only_where_it_does_its_work() {
        for (text, shown) in [
            ("a\u{fe00}", "a<U+FE00>"),
            ("a\u{fe0f}", "a<U+FE0F>"),
            ("\u{2764}\u{fe0f}\u{fe0f}", "\u{2764}\u{fe0f}<U+FE0F>"),
            ("a\u{e0100}\u{e01ef}", "a<U+E0100><U+E01EF>"),
            ("a\u{34f}\u{180b}\u{180f}", "a<U+034F><U+180B><U+180F>"),
            ("a\u{70f}\u{fff0}\u{1bca0}", "a<U+070F><U+FFF0><U+1BCA0>"),
            ("us\u{200d}er\u{200c}", "us<U+200D>er<U+200C>"),
            ("\u{1f468}\u{200d}x", "\u{1f468}<U+200D>x"),
        ] {
            assert_eq!(reveal(text), shown);
        }
        for plain in [
            "\u{2764}\u{fe0f}\u{200d}\u{1f525}",
            "1\u{fe0f}\u{20e3}",
            "\u{1f469}\u{1f3fd}\u{200d}\u{1f4bb}",
            "\u{645}\u{6cc}\u{200c}\u{62e}",
            "\u{915}\u{94d}\u{200d}\u{937}",
        ] {
            assert_eq!(reveal(plain), plain);
        }
    }
}

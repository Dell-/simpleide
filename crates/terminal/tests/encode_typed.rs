//! `encode_typed`: text from a conversation reaches a shell as the user would type it.

use terminal::encode_typed;

fn typed(text: &str) -> String {
    String::from_utf8(encode_typed(text)).expect("the bytes are text")
}

// Breaks: an escape sequence is typed into the shell (ESC, CSI, NUL, DEL, U+009B or another control character
// passes through, so pasted text can drive the terminal). A bug. Expected: only the character is removed, its
// neighbours stay; each case is hand-written.
#[test]
fn encode_typed_removes_control_characters_and_keeps_the_rest() {
    assert_eq!(typed("a\x1b[2Jb"), "a[2Jb\r", "ESC");
    assert_eq!(typed("a\u{9b}b"), "ab\r", "CSI (U+009B)");
    assert_eq!(typed("a\0b"), "ab\r", "NUL");
    assert_eq!(typed("a\x7fb"), "ab\r", "DEL");
    assert_eq!(typed("a\x07b"), "ab\r", "BEL");
    assert_eq!(typed("h\u{e9}llo"), "h\u{e9}llo\r", "non-ASCII text is kept");
}

// Breaks: a line break stays LF (the shell runs nothing or two lines), CRLF becomes two Enters, a tab is dropped, or the
// end gets no CR / a doubled CR (two Enters). A bug.
#[test]
fn encode_typed_line_breaks_are_one_cr_each_and_one_cr_ends_the_text() {
    assert_eq!(typed("a\nb"), "a\rb\r", "LF");
    assert_eq!(typed("a\r\nb"), "a\rb\r", "CRLF is one break");
    assert_eq!(typed("a\rb"), "a\rb\r", "a lone CR");
    assert_eq!(typed("a\tb"), "a\tb\r", "tabs stay");
    assert_eq!(typed("a"), "a\r", "one CR is added");
    assert_eq!(typed("a\n"), "a\r", "a final LF is the one CR");
    assert_eq!(typed("a\r\n"), "a\r", "a final CRLF is the one CR");
    assert_eq!(typed("a\r"), "a\r", "a final CR is the one CR");
    assert_eq!(typed("a\n\n"), "a\r", "trailing line breaks are trimmed, one CR ends");
    assert_eq!(typed("a\nb"), "a\rb\r", "an inner break stays one CR");
}

// Breaks: nothing left to type still sends an Enter (it gives no bytes). A bug.
#[test]
fn encode_typed_gives_no_bytes_when_nothing_is_left() {
    assert!(encode_typed("").is_empty(), "empty text");
    assert!(encode_typed("\x1b\0\x7f\u{9b}").is_empty(), "control characters only");
    assert!(encode_typed("\n").is_empty(), "a line break only: trimmed, nothing left");
    assert!(encode_typed("\t").is_empty(), "a tab only: trimmed, nothing left");
}

//! Line endings in the text.

mod common;

use common::{text_of, write};
use editor::file::{self, Encoding, Endings, TextFormat};

fn crlf() -> TextFormat {
    TextFormat { encoding: Encoding::Utf8, endings: Endings::Crlf, exact: true }
}

// Bug caught: the kind of endings misread: Lf, Crlf, None per the file; a lone `\r` is no line break.
#[test]
fn the_kind_of_endings_follows_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let rows: [(&[u8], Endings, &str); 7] = [
        (b"a\nb\n", Endings::Lf, "a\nb\n"),
        (b"a\r\nb\r\n", Endings::Crlf, "a\nb\n"),
        (b"abc", Endings::None, "abc"),
        (b"a\rb", Endings::None, "a\rb"),
        (b"a\rb\n", Endings::Lf, "a\rb\n"),
        (b"a\r\nb\nc", Endings::Mixed, "a\r\nb\nc"),
        (b"a\r\r\nb", Endings::Mixed, "a\r\r\nb"),
    ];
    for (bytes, endings, text) in rows {
        let (got, format) = text_of(&write(dir.path(), "f", bytes));
        assert_eq!((got.as_str(), format.endings), (text, endings), "{bytes:?}");
        assert!(format.exact);
    }
}

// Bug caught: a pasted `\r\n` written `\r\r\n`.
#[test]
fn a_pasted_crlf_in_a_crlf_text_is_written_once() {
    assert_eq!(file::encode("a\r\nb", &crlf()), b"a\r\nb");
}

//! The line codec of the project's `key = value` files (format 1). Private to the crate.

/// One line of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Line {
    /// An empty line.
    Blank,
    /// A `#` comment: the whole line, `#` included, without the line break.
    Comment(String),
    /// `key = value`; the value is the unescaped rest of the line after `key = ` (never trimmed), raw bytes.
    Pair { key: String, value: Vec<u8> },
}

/// The file cannot be read as lines; `line` is 1-based.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Unreadable {
    pub line: usize,
}

/// Read a file. A line that is neither blank, a `#` comment nor `key = value` is `Unreadable`; CRLF is read as LF.
pub(crate) fn decode(bytes: &[u8]) -> Result<Vec<Line>, Unreadable> {
    let mut rows: Vec<&[u8]> = bytes.split(|&byte| byte == b'\n').collect();
    if rows.last().is_some_and(|row| row.is_empty()) {
        rows.pop();
    }
    rows.iter()
        .enumerate()
        .map(|(index, row)| decode_line(row).ok_or(Unreadable { line: index + 1 }))
        .collect()
}

fn decode_line(row: &[u8]) -> Option<Line> {
    let row = row.strip_suffix(b"\r").unwrap_or(row);
    if row.is_empty() {
        return Some(Line::Blank);
    }
    if row[0] == b'#' {
        return Some(Line::Comment(String::from_utf8(row.to_vec()).ok()?));
    }
    let equals = row.iter().position(|&byte| byte == b'=')?;
    let key = std::str::from_utf8(&row[..equals]).ok()?.trim_end_matches(' ');
    if key.is_empty() {
        return None;
    }
    let rest = &row[equals + 1..];
    let value = unescape(rest.strip_prefix(b" ").unwrap_or(rest))?;
    Some(Line::Pair { key: key.to_string(), value })
}

fn unescape(raw: &[u8]) -> Option<Vec<u8>> {
    let mut value = Vec::with_capacity(raw.len());
    let mut rest = raw.iter().copied();
    while let Some(byte) = rest.next() {
        if byte != b'\\' {
            value.push(byte);
            continue;
        }
        match rest.next()? {
            b'\\' => value.push(b'\\'),
            b'n' => value.push(b'\n'),
            b'r' => value.push(b'\r'),
            b'x' => value.push(hex_digit(rest.next()?)? << 4 | hex_digit(rest.next()?)?),
            _ => return None,
        }
    }
    Some(value)
}

pub(crate) fn hex_digit(digit: u8) -> Option<u8> {
    char::from(digit).to_digit(16).map(|value| value as u8)
}

/// Write lines as LF-terminated text; values escape `\` `\n` `\r` and non-UTF-8 bytes as `\\ \n \r \xHH`.
pub(crate) fn encode(lines: &[Line]) -> Vec<u8> {
    let mut out = Vec::new();
    for line in lines {
        match line {
            Line::Blank => {}
            Line::Comment(text) => out.extend_from_slice(text.as_bytes()),
            Line::Pair { key, value } => {
                out.extend_from_slice(key.as_bytes());
                out.extend_from_slice(b" = ");
                escape(value, &mut out);
            }
        }
        out.push(b'\n');
    }
    out
}

fn escape(value: &[u8], out: &mut Vec<u8>) {
    for chunk in value.utf8_chunks() {
        for ch in chunk.valid().chars() {
            match ch {
                '\\' => out.extend_from_slice(b"\\\\"),
                '\n' => out.extend_from_slice(b"\\n"),
                '\r' => out.extend_from_slice(b"\\r"),
                _ => out.extend_from_slice(ch.encode_utf8(&mut [0; 4]).as_bytes()),
            }
        }
        for byte in chunk.invalid() {
            out.extend_from_slice(format!("\\x{byte:02x}").as_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn pair(key: &str, value: &[u8]) -> Line {
        Line::Pair { key: key.to_string(), value: value.to_vec() }
    }

    // Break (bug): an odd path corrupts or splits the list (unescaped newline / backslash), or a trim turns
    // the folder "x " into another folder.
    #[test]
    fn odd_values_round_trip() {
        let values: Vec<&[u8]> = vec![
            b"/home/ann/my docs",
            b"a=b=c",
            b"back\\slash",
            b"\\n is not a newline",
            b"line\nbreak",
            b"carriage\rreturn",
            b"\xff\xfe bad utf8 \x80",
            b" lead",
            b"trail ",
            b"x ",
            b"\ttab\t",
            b"",
            b"\\x41 literal",
        ];
        for value in values {
            let lines = vec![pair("project", value)];
            let bytes = encode(&lines);
            assert_eq!(bytes.iter().filter(|b| **b == b'\n').count(), 1, "one physical line for {value:?}");
            assert_eq!(bytes.iter().filter(|b| **b == b'\r').count(), 0, "no raw CR for {value:?}");
            assert_eq!(decode(&bytes), Ok(lines), "{value:?}");
        }
    }

    // The escape table, pinned once: the format is a file format. Break (bug): another escape spelling.
    #[test]
    fn the_escapes_are_spelled_so() {
        let bytes = encode(&[pair("k", b"a\\b\nc\rd\xffe")]);
        assert_eq!(bytes, b"k = a\\\\b\\nc\\rd\\xffe\n");
        assert_eq!(decode(b"k = x\\x41\\x0a\n"), Ok(vec![pair("k", b"xA\n")]));
        assert_eq!(decode(b"k = \\xFF\\xfF\n"), Ok(vec![pair("k", b"\xff\xff")]), "either case");
        // The value is the rest after `key = `: not trimmed.
        assert_eq!(decode(b"k =  two \n"), Ok(vec![pair("k", b" two ")]));
        assert_eq!(decode(b"k = \n"), Ok(vec![pair("k", b"")]));
    }

    // Break (bug): unknown keys / comments / blanks dropped or reordered, so a newer build's file churns.
    #[test]
    fn decode_then_encode_keeps_unknown_keys_comments_and_blanks() {
        let text = b"# simple-ide: state\n\nformat = 1\nfuture_key = whatever\n\n# note\nproject = /a\nopened = 5\n";
        let lines = decode(text).expect("readable");
        assert_eq!(lines.len(), 8);
        assert_eq!(lines[0], Line::Comment("# simple-ide: state".to_string()));
        assert_eq!(lines[1], Line::Blank);
        assert_eq!(lines[3], pair("future_key", b"whatever"));
        assert_eq!(encode(&lines), text);
    }

    // Break (bug): CR left in values, or the last pair lost on CRLF input.
    #[test]
    fn crlf_is_read_and_written_back_as_lf() {
        let lines = decode(b"# c\r\nformat = 1\r\nproject = /a\r\n").expect("readable");
        assert_eq!(lines, vec![Line::Comment("# c".to_string()), pair("format", b"1"), pair("project", b"/a")]);
        assert_eq!(encode(&lines), b"# c\nformat = 1\nproject = /a\n");
    }

    // Break (bug): a missing final line break loses the last line or fails.
    #[test]
    fn last_line_without_a_line_break_is_read() {
        assert_eq!(decode(b"a = 1\nb = 2"), Ok(vec![pair("a", b"1"), pair("b", b"2")]));
        assert_eq!(decode(b""), Ok(vec![]));
    }

    // Break (bug): garbage (conflict marks, binary) read as data, or the line number wrong / 0-based, or a panic.
    #[test]
    fn a_line_that_is_not_blank_comment_or_pair_names_its_line() {
        assert_eq!(decode(b"format = 1\n<<<<<<< HEAD\nproject = /a\n"), Err(Unreadable { line: 2 }));
        assert_eq!(decode(b"a = 1\n\n# c\n\x00\x01\x02 binary\n"), Err(Unreadable { line: 4 }));
        assert_eq!(decode(b"just words"), Err(Unreadable { line: 1 }));
        assert_eq!(decode(b"= no key\n"), Err(Unreadable { line: 1 }));
    }

    // Break (bug): an unknown or truncated escape accepted silently (a path changes meaning).
    #[test]
    fn a_bad_escape_in_a_value_is_unreadable() {
        assert_eq!(decode(b"k = ok\nk = bad \\q\n"), Err(Unreadable { line: 2 }));
        assert_eq!(decode(b"k = cut \\x4\n"), Err(Unreadable { line: 1 }));
        assert_eq!(decode(b"k = end \\\n"), Err(Unreadable { line: 1 }));
    }

    // Break (bug): a hostile file freezes a window (quadratic scan, reading a huge line to the end).
    #[test]
    fn huge_inputs_are_read_in_bounded_time() {
        let limit = Duration::from_secs(5);
        let start = Instant::now();
        let big_line = vec![b'x'; 10 * 1024 * 1024];
        assert_eq!(decode(&big_line), Err(Unreadable { line: 1 }), "a key without `=` is rejected");
        let mut big_pair = b"k = ".to_vec();
        big_pair.extend(std::iter::repeat_n(b'y', 10 * 1024 * 1024));
        assert_eq!(decode(&big_pair).expect("readable").len(), 1);
        let mut many = Vec::new();
        for i in 0..100_000 {
            many.extend_from_slice(format!("k{i} = v\n").as_bytes());
        }
        assert_eq!(decode(&many).expect("readable").len(), 100_000);
        assert!(start.elapsed() < limit, "took {:?}", start.elapsed());
    }
}

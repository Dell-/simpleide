//! The changed span of a reload. Table and generated pairs; a fixed seed.

use editor::reload::{changed_span, moves};

fn check(shown: &str, disk: &str) {
    let Some(span) = changed_span(shown, disk) else {
        assert_eq!(shown, disk, "no step only for equal texts");
        return;
    };
    assert_ne!(shown, disk, "equal texts give no step");
    let mut applied = shown.to_string();
    applied.replace_range(span.range.clone(), &disk[span.text.clone()]);
    assert_eq!(applied, disk, "{shown:?} -> {disk:?}");
    for (text, range) in [(shown, &span.range), (disk, &span.text)] {
        for at in [range.start, range.end] {
            let split_pair = text[..at].ends_with('\r') && text[at..].starts_with('\n');
            assert!(!split_pair, "{shown:?} -> {disk:?} splits a CRLF at {at}");
        }
    }
    // The span is as short as whole characters and pairs allow.
    let (old, new) = (&shown[span.range], &disk[span.text]);
    if let (Some(a), Some(b)) = (old.chars().next(), new.chars().next()) {
        assert!(a != b || a == '\r', "{shown:?} -> {disk:?}: a common start {a:?} is left");
    }
    if let (Some(a), Some(b)) = (old.chars().last(), new.chars().last()) {
        assert!(a != b || a == '\n', "{shown:?} -> {disk:?}: a common end {a:?} is left");
    }
}

#[test]
fn the_changed_span_gives_the_disks_text_and_splits_no_character_or_pair() {
    // é (C3 A9) and è (C3 A8) share a first byte; é and ĩ (C4 A9) share a last one.
    let table = [
        ("", ""),
        ("", "abc"),
        ("abc", ""),
        ("abc", "abc"),
        ("abc", "xabc"),
        ("abc", "abxc"),
        ("abc", "abcx"),
        ("abc", "ac"),
        ("abc", "xyz"),
        ("aa", "aaa"),
        ("aéb", "aèb"),
        ("aéb", "aĩb"),
        ("a\r\nb", "a\rb"),
        ("a\r\nb", "a\nb"),
        ("a\rb", "a\r\nb"),
        ("a\nb", "a\r\nb"),
        ("x🎉y", "x🎊y"),
        ("e\u{301}", "e\u{302}"),
    ];
    for (shown, disk) in table {
        check(shown, disk);
    }
    let pieces = ["a", "b", "\r", "\n", "\r\n", "é", "è", "🎉"];
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = |bound: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % bound as u64) as usize
    };
    let text = |next: &mut dyn FnMut(usize) -> usize| -> String { (0..next(6)).map(|_| pieces[next(8)]).collect() };
    for _ in 0..3000 {
        check(&text(&mut next), &text(&mut next));
    }
}

/// `|` marks one place in the shown text and where it has to be in the disk's text.
fn check_place(bug: &str, shown: &str, disk: &str) {
    let split = |marked: &str| {
        let at = marked.find('|').expect("a mark");
        (marked.replacen('|', "", 1), at)
    };
    let ((shown, at), (disk, expected)) = (split(shown), split(disk));
    let got = moves(&shown, &disk).map_or(at, |moves| moves.follow(at));
    assert_eq!(got, expected, "{bug}: {shown:?} -> {disk:?}");
}

#[test]
fn a_place_stays_on_its_text() {
    let table = [
        ("lines added above are not counted", "one\ntwo\nth|ree\n", "one\nnew\nnew\ntwo\nth|ree\n"),
        ("a line added with a common start takes the place", "line 1\n|line 5\n", "line 1\nline 4\n|line 5\n"),
        ("lines removed above are not counted", "one\ntwo\nth|ree\n", "th|ree\n"),
        ("a change below moves the place", "on|e\ntwo\n", "on|e\n2\nmore\n"),
        ("an edited line loses the column", "a\nhello wo|rld\nz\n", "a\nhELLO wo|RLD\nz\n"),
        ("a column past the new line", "a\nlong li|ne\nz\n", "a\nab|\nz\n"),
        ("a removed line sends the place to the start or the end", "a\nb\nc|c\nd\n", "a\nd|\n"),
        ("the removed last line", "a\nb\nc|c\n", "a\n|"),
        ("everything removed", "ab|c", "|"),
        ("two changes around it count as one", "h\ntop\nm\ncur|sor\nt\n", "NEW\nh\ntop\nm\ncur|sor\nT2\nT3\n"),
        ("two changes around it count as one, above", "h\nto|p\nm\ncursor\nt\n", "NEW\nh\nto|p\nm\ncursor\n"),
        ("a log's end runs away with the appended lines", "a\n|", "a\n|b\n"),
        ("a text appended at the end of the last line", "ab|", "ab|c\nd"),
        ("the end of a last line left when text is added after it too", "a\nlast|", "NEW\na\nlast|\nmore"),
        ("the end of a last line left when it gets its newline", "a\nlast|", "NEW\na\nlast|\n"),
        ("a last line that gets its newline is another line", "a\nlast|", "a\nNEW\nlast|\n"),
        ("a last line that gets its newline is another line, inside it", "a\nla|st", "a\nNEW\nla|st\n"),
        ("a last line that loses its newline is another line", "a\nla|st\n", "a\nNEW\nla|st"),
        ("a last line that gets a CRLF is another line", "a\r\nla|st", "a\r\nNEW\r\nla|st\r\n"),
        ("a last line that loses a CRLF is another line", "a\r\nlast|\r\n", "a\r\nNEW\r\nlast|"),
        ("other line ends make other lines", "a\nbb|b\nc\n", "NEW\r\na\r\nbb|b\r\nc\r\n"),
        ("the end is left behind by lines added above", "a\nb\n|", "new\na\nb\n|"),
        ("a column counted in bytes, the line kept", "é\n\u{436}\u{436}|\u{436} x\n", "🎉🎉\né\n\u{436}\u{436}|\u{436} x\n"),
        ("a column counted in bytes, the line edited", "a\n\u{436}\u{436}|\u{436}\u{436}\n", "a\n\u{44E}\u{44E}|\u{44E}\u{44E}!\n"),
        ("a CRLF kept as text", "a\r\nbb|b\r\n", "new\r\na\r\nbb|b\r\n"),
        ("a place put inside a CRLF", "abc|d\r\nz", "ab|\r\nz"),
    ];
    for (bug, shown, disk) in table {
        check_place(bug, shown, disk);
    }
}

// Breaks (bug): a place past the end or inside a character, which the editor's text cannot take.
#[test]
fn a_place_is_never_past_the_end_or_inside_a_character() {
    let pieces = ["a", "b", "\n", "\r\n", "é", "🎉"];
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = |bound: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % bound as u64) as usize
    };
    for _ in 0..1000 {
        let shown: String = (0..next(12)).map(|_| pieces[next(6)]).collect();
        let disk: String = (0..next(12)).map(|_| pieces[next(6)]).collect();
        let Some(moves) = moves(&shown, &disk) else { continue };
        for at in (0..=shown.len()).filter(|&at| shown.is_char_boundary(at)) {
            let got = moves.follow(at);
            assert!(disk.is_char_boundary(got), "{shown:?} -> {disk:?}: {at} -> {got}");
        }
    }
}

#[test]
fn the_deleted_notice_has_the_expected_words() {
    let (lead, rest) = editor::text::deleted("a.txt");
    assert_eq!(lead, "a.txt was deleted on disk.");
    assert_eq!(rest, "Its text is kept here. Save writes it again; closing the tab asks first.");
}

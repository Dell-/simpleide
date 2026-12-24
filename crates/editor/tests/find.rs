//! What a match is, for the text tab and the large view.
//!
//! A match is written as `(start, end)`, in bytes of the text that was given. Flags of a query: `c` match case, `w`
//! whole word, `x` regular expression.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use editor::find::{self, Matcher, Pieces, Query, QueryError, Start};

type Found = Vec<(usize, usize)>;
type Matches<'a> = &'a [(usize, usize)];
type Rule<'a> = (&'a str, &'a str, &'a str, Matches<'a>);

fn query(text: &str, flags: &str) -> Query {
    Query {
        text: text.into(),
        match_case: flags.contains('c'),
        whole_word: flags.contains('w'),
        expression: flags.contains('x'),
    }
}

fn matcher(text: &str, flags: &str) -> Matcher {
    match Matcher::new(&query(text, flags)) {
        Ok(matcher) => matcher,
        Err(error) => panic!("{text:?} {flags:?}: {error:?}"),
    }
}

/// Feeds the parts and ends the search, which is never stopped: the matches and `cut()`. A search that asks far more
/// often than any text here needs is looping, and fails here.
fn run(matcher: &Matcher, start: Start, pieces: Pieces, parts: &[&str]) -> (Found, bool) {
    let mut search = matcher.search_in_pieces(start, pieces);
    let mut found = Vec::new();
    let mut asked = 0_u32;
    let mut go_on = || {
        asked += 1;
        assert!(asked < 3_000_000, "the search does not end");
        true
    };
    for part in parts {
        assert!(search.feed(part, |m| found.push((m.start, m.end)), &mut go_on));
    }
    assert!(search.end(|m| found.push((m.start, m.end)), &mut go_on));
    (found, search.cut())
}

fn all(text: &str, flags: &str, input: &str) -> Found {
    run(&matcher(text, flags), Start::Line, Pieces::default(), &[input]).0
}

/// `text` in parts of `chars` characters.
fn parts(text: &str, chars: usize) -> Vec<&str> {
    let mut rest = text;
    let mut parts = Vec::new();
    while !rest.is_empty() {
        let at = rest.char_indices().nth(chars).map_or(rest.len(), |(at, _)| at);
        parts.push(&rest[..at]);
        rest = &rest[at..];
    }
    parts
}

/// Fails, instead of hanging, when `test` does not come back.
fn bounded(test: impl FnOnce() + Send + 'static) {
    let (done, wait) = mpsc::channel::<()>();
    let worker = thread::spawn(move || {
        let _done = done;
        test();
    });
    if wait.recv_timeout(Duration::from_secs(120)) == Err(RecvTimeoutError::Timeout) {
        panic!("a search that was told to stop, or must ask, did not come back");
    }
    if let Err(panic) = worker.join() {
        std::panic::resume_unwind(panic);
    }
}

// Bugs caught, by the rows of each group: a literal read as an expression; the ASCII-only case folding of the kit;
// whole word as a filter after the match, or as `\b`; an endless loop or a match of no width; the wrap's closing
// bracket lost in a comment; offsets one off after a CRLF; a match over a line end.
#[test]
fn the_rules_on_short_texts() {
    // Both views hand the one compiled query to the thread that searches.
    fn shared<T: Send + Sync + Clone>() {}
    shared::<Matcher>();

    // "ete" with acute accents, a Cyrillic word for "world" in small letters and with a capital, and for "cat".
    let ete = "\u{e9}t\u{e9}";
    let accented = "\u{c9}t\u{e9} \u{e9}t\u{e9}";
    let world = "\u{43c}\u{438}\u{440}";
    let worlds = "\u{41c}\u{438}\u{440} \u{43c}\u{438}\u{440}";
    let cat_ru = "\u{43a}\u{43e}\u{442}";
    let kitten_then_cat = "\u{43a}\u{43e}\u{442}\u{438}\u{43a} \u{43a}\u{43e}\u{442}";
    let lines = "ab\ncd\r\nef\rgh";
    let rows: &[Rule] = &[
        // A literal.
        ("a.b", "", "axb a.b", &[(4, 7)]),
        ("(x)", "", "x (x)", &[(2, 5)]),
        // Letter case.
        (ete, "", accented, &[(0, 5), (6, 11)]),
        (ete, "c", accented, &[(6, 11)]),
        ("\u{e9}t.", "x", accented, &[(0, 5), (6, 11)]),
        ("\u{e9}t.", "cx", accented, &[(6, 11)]),
        (world, "", worlds, &[(0, 6), (7, 13)]),
        (world, "c", worlds, &[(7, 13)]),
        (world, "x", worlds, &[(0, 6), (7, 13)]),
        ("CAT", "", "cat", &[(0, 3)]),
        ("CAT", "c", "cat", &[]),
        // One letter to one letter: the sharp s finds its capital, not two letters.
        ("\u{df}", "", "SS \u{df} \u{1e9e}", &[(3, 5), (6, 9)]),
        // Whole word.
        ("cat", "w", "concat", &[]),
        ("cat", "w", "a cat.", &[(2, 5)]),
        ("cat", "w", "cat_2 cat2 cat", &[(11, 14)]),
        (cat_ru, "w", kitten_then_cat, &[(11, 17)]),
        ("cat", "w", "cat\u{e9} \u{e9}cat cat \u{732b}cat cat\u{732b} cat", &[(12, 15), (30, 33)]),
        ("\u{732b}", "w", "\u{732b} \u{732b}\u{732b} \u{732b}", &[(0, 3), (11, 14)]),
        ("a-a-", "w", "a-a-a-", &[(2, 6)]),
        ("cat|catalog", "wx", "catalog", &[(0, 7)]),
        ("-x", "w", "a-x -x", &[(4, 6)]),
        ("(?x)foo # note", "wx", "a foo.", &[(2, 5)]),
        ("(?x)foo # note", "wx", "afoo", &[]),
        ("(?x)foo # note", "x", "a foo.", &[(2, 5)]),
        // From the left, the first alternative, no overlap, no empty match.
        ("a|ab", "x", "ab", &[(0, 1)]),
        ("aa", "", "aaaaa", &[(0, 2), (2, 4)]),
        ("a*", "x", "baab", &[(1, 3)]),
        ("^", "x", "abc", &[]),
        ("x*", "x", "abc", &[]),
        ("z*", "x", "\u{e9}\u{732b}z", &[(5, 6)]),
        // Each line on its own.
        (r"^\w+$", "x", lines, &[(0, 2), (3, 5)]),
        ("d$", "x", lines, &[(4, 5)]),
        (r"\Acd\z", "x", lines, &[(3, 5)]),
        ("f.g", "x", lines, &[(8, 11)]),
        (r"b\s+c", "x", lines, &[]),
        ("(?s)b.c", "x", lines, &[]),
        ("[^x]+", "x", lines, &[(0, 2), (3, 5), (7, 12)]),
        // A lone CR is a character, also at the end of the text.
        ("b$", "x", "ab\r", &[]),
        ("\r", "", "x\ry\r", &[(1, 2), (3, 4)]),
    ];
    for &(text, flags, input, expected) in rows {
        assert_eq!(all(text, flags, input), expected, "{text:?} {flags:?} in {input:?}");
        if !input.contains('\n') {
            let mut found = Vec::new();
            assert!(matcher(text, flags).line(input, |m| found.push((m.start, m.end)), || true));
            assert_eq!(found, expected, "line(): {text:?} {flags:?} in {input:?}");
        }
    }
}

// Bug caught: a match lost or told twice at a part's border; a split CRLF read as a lone CR and an empty line.
#[test]
fn a_text_in_parts_gives_the_matches_of_the_whole_text() {
    let split: &[(&str, &[&str], Matches)] = &[
        ("b$", &["ab\r", "\ncd"], &[(1, 2)]),
        ("^cd", &["ab\r", "\ncd"], &[(4, 6)]),
        ("b$", &["ab\r", "cd"], &[]),
        ("b\r", &["ab\r", "", "cd"], &[(1, 3)]),
        ("abcd", &["a", "b", "", "c", "d"], &[(0, 4)]),
    ];
    for &(text, input, expected) in split {
        let found = run(&matcher(text, "x"), Start::Line, Pieces::default(), input).0;
        assert_eq!(found, expected, "{text:?} in {input:?}");
    }

    let words = ["a", "b", "A", "cat", " ", "-", "\n", "\r\n", "\r", "\u{e9}", "\u{732b}"];
    let mut seed = 0x2545_f491_u32;
    let mut text = String::new();
    for _ in 0..600 {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        text.push_str(words[seed as usize % words.len()]);
    }
    assert!(text.contains("\r\n"), "the fixture has no CRLF to cut");

    let queries = [("a", ""), ("a", "c"), ("cat", "w"), (r"\w+", "x"), ("^a|b$", "cx"), (r"[^ ]+\s", "wx")];
    for (query_text, flags) in queries {
        let matcher = matcher(query_text, flags);
        let whole = run(&matcher, Start::Line, Pieces::default(), &[&text]).0;
        assert!(whole.len() > 3, "{query_text:?} {flags:?} finds too little to tell anything: {whole:?}");
        for chars in [1, 2, 3, 7, 64] {
            let found = run(&matcher, Start::Line, Pieces::default(), &parts(&text, chars)).0;
            assert_eq!(found, whole, "{query_text:?} {flags:?} in parts of {chars}");
        }
    }
}

const SMALL: Pieces = Pieces { piece: 64, overlap: 16 };

/// A line of dots with `word` after `before` of them.
fn dotted(before: usize, word: &str, length: usize) -> String {
    format!("{}{word}{}", ".".repeat(before), ".".repeat(length - before))
}

/// The matches in a long line, whole and in parts, which must agree.
fn pieced(matcher: &Matcher, pieces: Pieces, line: &str) -> (Found, bool) {
    let whole = run(matcher, Start::Line, pieces, &[line]);
    assert_eq!(run(matcher, Start::Line, pieces, &parts(line, 11)), whole, "in parts: {line:?}");
    whole
}

// Bug caught: a literal lost at a piece's border or told twice in the overlap; an overlap shorter than the literal's
// longest match; "cut" said of a literal.
#[test]
fn a_literal_is_found_whole_and_once_wherever_it_lies_in_a_long_line() {
    // "k" without match case also finds the Kelvin sign, three bytes long.
    let kelvins = "\u{212a}".repeat(6);
    let rows = [
        ("needle", "needle", SMALL),
        ("abcdefghij", "abcdefghij", Pieces { piece: 128, overlap: 4 }),
        ("kkkkkk", kelvins.as_str(), Pieces { piece: 64, overlap: 4 }),
    ];
    for (text, written, pieces) in rows {
        let matcher = matcher(text, "");
        for before in 0..=300 {
            let line = dotted(before, written, 300);
            let expected = (vec![(before, before + written.len())], false);
            assert_eq!(pieced(&matcher, pieces, &line), expected, "{text:?} at {before}");
        }
    }

    // The next match starts at the end of the one before, over the borders too.
    let every_other: Found = (0..150).map(|i| (2 * i, 2 * i + 2)).collect();
    for pieces in [SMALL, Pieces { piece: 61, overlap: 15 }] {
        let found = pieced(&matcher("aa", ""), pieces, &"a".repeat(300));
        assert_eq!(found, (every_other.clone(), false), "{pieces:?}");
    }
}

// Bug caught: a match of up to the overlap lost or doubled at a border; a longer one clipped without saying so;
// "cut" said of a match that only reaches the end of its line.
#[test]
fn an_expression_in_a_long_line_is_whole_up_to_the_overlap_and_says_when_it_was_cut() {
    let sixteen = matcher("a[0-9]{14}b", "x");
    for before in 0..=200 {
        let line = dotted(before, "a01234567890123b", 200);
        assert_eq!(pieced(&sixteen, SMALL, &line).0, [(before, before + 16)], "at {before}");
    }

    let run_of_z = matcher("z+", "x");
    let mut cut_at_a_border = 0;
    for before in 0..=200 {
        let (found, cut) = pieced(&run_of_z, SMALL, &dotted(before, &"z".repeat(17), 200));
        if cut {
            cut_at_a_border += 1;
            assert_eq!(found.first().map(|m| m.0), Some(before), "at {before}: {found:?}");
        } else {
            assert_eq!(found, [(before, before + 17)], "clipped without saying so, at {before}");
        }
    }
    assert!(cut_at_a_border > 0, "a match past the overlap never reported a cut");

    // Told as far as the piece reaches, and "cut" stays after later lines.
    let long = format!("{}\nabc", dotted(10, &"z".repeat(200), 100));
    let (found, cut) = run(&run_of_z, Start::Line, SMALL, &[&long]);
    assert_eq!(found.first(), Some(&(10, 64)));
    assert!(cut);

    // A line that does not go on cuts nothing: shorter than a piece, exactly a piece, and longer.
    for length in [5, 64, 200] {
        let line = "z".repeat(length.min(5));
        let line = format!("{}{line}", ".".repeat(length - line.len()));
        let expected = (vec![(length - length.min(5), length)], false);
        assert_eq!(run(&run_of_z, Start::Line, SMALL, &[&line]), expected, "{length}");
        assert_eq!(run(&run_of_z, Start::Line, SMALL, &[&line, "\r", "\n"]), expected, "{length}, CRLF");
    }
}

// Bug caught: `^`, `$`, `\A` or `\z` matching at a piece's border: a phantom match every piece.
#[test]
fn the_ends_of_a_long_line_are_its_own_and_not_those_of_its_pieces() {
    let line = "x".repeat(300);
    let two = format!("{line}\n{line}");
    let rows: [(&str, [(usize, usize); 2]); 4] = [
        ("^x", [(0, 1), (301, 302)]),
        (r"\Ax", [(0, 1), (301, 302)]),
        ("x$", [(299, 300), (600, 601)]),
        (r"x\z", [(299, 300), (600, 601)]),
    ];
    for (text, expected) in rows {
        let matcher = matcher(text, "x");
        for pieces in [SMALL, Pieces { piece: 61, overlap: 15 }] {
            assert_eq!(pieced(&matcher, pieces, &two), (expected.to_vec(), false), "{text:?} {pieces:?}");
        }
    }
}

// Bug caught: whole word blind to the neighbour in the next or the previous piece; a panic or a lost match where a
// border would fall inside a character.
#[test]
fn whole_word_and_characters_are_right_at_the_borders_of_the_pieces() {
    for flags in ["w", "wx"] {
        let cat = matcher("cat", flags);
        for before in 0..=200 {
            for inside in ["\u{e9}cat", "cat\u{e9}", "\u{732b}cat", "cat\u{732b}"] {
                let line = dotted(before, inside, 200);
                assert_eq!(pieced(&cat, SMALL, &line), (vec![], false), "{inside:?} at {before}, {flags}");
            }
            let line = dotted(before, "-cat-", 200);
            assert_eq!(pieced(&cat, SMALL, &line).0, [(before + 1, before + 4)], "at {before}, {flags}");
        }
    }

    for (letter, width) in [("\u{e9}", 2), ("\u{732b}", 3)] {
        let matcher = matcher(letter, "");
        for shift in 0..width {
            let line = format!("{}{}", "a".repeat(shift), letter.repeat(100));
            let expected: Found = (0..100).map(|i| (shift + i * width, shift + (i + 1) * width)).collect();
            for pieces in [SMALL, Pieces { piece: 61, overlap: 15 }] {
                assert_eq!(pieced(&matcher, pieces, &line), (expected.clone(), false), "{letter} {shift} {pieces:?}");
            }
        }
    }
}

// Bug caught: real sizes that are not the piece and their overlap.
#[test]
fn a_match_of_64_kib_across_the_first_mib_of_a_line_is_whole() {
    let start = (1 << 20) - 32 * 1024;
    let long = format!("a{}b", "z".repeat(64 * 1024 - 2));
    let line = format!("{}{long}{}", ".".repeat(start), ".".repeat(512 * 1024));
    assert_eq!(all("az+b", "x", &line), [(start, start + 64 * 1024)]);
}

/// Searches `text`, answering no at the question `stop`: the matches, the questions and whether it finished. A question
/// after the no fails at once.
fn stopped_at(matcher: &Matcher, text: &str, stop: usize) -> (Found, usize, bool) {
    let mut search = matcher.search(Start::Line);
    let mut found = Vec::new();
    let mut asked = 0;
    let mut go_on = || {
        asked += 1;
        assert!(asked <= stop, "asked again after the answer no");
        asked < stop
    };
    let finished = search.feed(text, |m| found.push((m.start, m.end)), &mut go_on)
        && search.end(|m| found.push((m.start, m.end)), &mut go_on);
    if !finished {
        assert!(!search.feed(text, |m| found.push((m.start, m.end)), &mut go_on), "fed after the no");
        assert!(!search.end(|m| found.push((m.start, m.end)), &mut go_on), "ended after the no");
    }
    (found, asked, finished)
}

// Bug caught: a search nobody can stop: "go on?" asked only after a told match, so that `(.*foo)?`, an empty match at
// every character, each after a scan to the line's end, never ends.
#[test]
fn go_on_is_asked_after_every_call_of_the_engine_and_a_no_ends_the_search() {
    bounded(|| {
        // First, and short: a search that asks only after a told match fails here and does not reach the long line.
        let empty_matches = matcher("(.*foo)?", "x");
        let (found, asked, finished) = stopped_at(&empty_matches, &"a".repeat(4096), usize::MAX);
        assert_eq!((found, finished), (vec![], true));
        assert!(asked >= 4096, "{asked} questions for an empty match at each of 4096 characters");

        assert_eq!(stopped_at(&empty_matches, &"a".repeat(1 << 20), 3), (vec![], 3, false));

        let quadratic = matcher(".*[^A-Z]|[A-Z]", "cx");
        let three = vec![(0, 1), (1, 2), (2, 3)];
        assert_eq!(stopped_at(&quadratic, &"A".repeat(256 * 1024), 3), (three, 3, false));

        // Lines with nothing in them are asked about too.
        let (found, asked, _) = stopped_at(&matcher("q", ""), &"zzz\n".repeat(100), usize::MAX);
        assert_eq!(found, []);
        assert!(asked >= 100, "{asked} questions for 100 lines");

        let a = matcher("a", "");
        assert_eq!(stopped_at(&a, &"a".repeat(10), 2), (vec![(0, 1), (1, 2)], 2, false));
        let mut told = 0;
        assert!(!a.line("a a a", |_| told += 1, || false), "line() says it finished after a no");
        assert_eq!(told, 1);
    });
}

// Bug caught: the engine's whole multi-line report as the reason; look-around or back references taken; whole word
// wrapping turning a broken expression into another valid one.
#[test]
fn a_query_that_cannot_be_searched_says_why() {
    let reason = |text: &str, flags: &str| match Matcher::new(&query(text, flags)) {
        Err(QueryError::Invalid(reason)) => reason,
        other => panic!("{text:?} {flags:?} is not invalid: {other:?}"),
    };
    assert_eq!(reason("(", "x"), "unclosed group");
    for (text, flags) in [("(?=a)", "x"), (r"(a)\1", "x"), ("a)|(b", "x"), ("a)|(b", "wx")] {
        let reason = reason(text, flags);
        assert!(!reason.is_empty() && !reason.contains('\n') && !reason.starts_with("error:"), "{reason:?}");
    }

    let huge = r"(\w{1,30}\s){1,8}z";
    assert_eq!(Matcher::new(&query(huge, "x")).err(), Some(QueryError::TooLarge));

    // With the toggle off each of them is a literal.
    for text in ["(", "(?=a)", r"(a)\1", "a)|(b", huge] {
        let input = format!("_ {text} _");
        assert_eq!(all(text, "", &input), [(2, 2 + text.len())], "{text:?}");
    }
}

// Bug caught: a bound that counts bytes, not characters; a long literal the engine searches in the literal's length
// times the text's, which on a run of its letter never ends.
#[test]
fn a_literal_has_at_most_4096_characters_and_the_longest_is_searched_in_one_pass() {
    bounded(|| {
        assert_eq!(Matcher::new(&query(&"a".repeat(4097), "c")).err(), Some(QueryError::TooLarge));
        for letter in ["a", "\u{e9}"] {
            let longest = letter.repeat(4096);
            let letters = (1 << 20) / letter.len();
            let solid = letter.repeat(letters);
            // Another letter after every 4,095: no run is long enough.
            let broken: String = (0..letters).map(|i| if i % 4096 == 4095 { "b" } else { letter }).collect();
            let each: Found = (0..letters / 4096).map(|i| (i * longest.len(), (i + 1) * longest.len())).collect();
            for flags in ["", "c"] {
                assert_eq!(all(&longest, flags, &solid), each, "{letter} {flags:?}");
                assert_eq!(all(&longest, flags, &broken), [], "{letter} {flags:?}, broken");
            }
        }
    });
}

// Bug caught: an empty field that matches everywhere or is an error.
#[test]
fn an_empty_query_has_no_match() {
    for flags in ["", "x", "w", "wx"] {
        assert_eq!(all("", flags, "ab cd\n\nef"), [], "{flags:?}");
    }
}

// Bug caught: the note "a match stays within one line" shown for an escaped backslash, or for a literal.
#[test]
fn an_expression_that_names_a_line_end_says_so() {
    let rows = [
        (r"a\nb", "x", true),
        (r"\r$", "x", true),
        (r"a\\\nb", "x", true),
        (r"a\\nb", "x", false),
        (r"\w", "x", false),
        (r"a\nb", "", false),
    ];
    for (text, flags, names) in rows {
        assert_eq!(matcher(text, flags).names_line_end(), names, "{text:?} {flags:?}");
    }
}

// Bug caught: a selection put into the expression field that finds something else, or is an error.
#[test]
fn an_escaped_text_is_an_expression_that_finds_exactly_it() {
    for text in ["a.b*(", r"\.+*?()|[]{}^$#&-~ x", "(?x) a # b"] {
        let input = format!("axb abbb( {text}");
        let found = all(&find::escape(text), "x", &input);
        assert_eq!(found, [(10, 10 + text.len())], "{text:?}");
    }
}

// Bug caught: `^` marked in the middle of a long line in the large view; whole word blind to the character before.
#[test]
fn a_search_that_starts_inside_a_line_looks_at_the_character_before() {
    let rows: &[(&str, &str, Start, &str, Matches)] = &[
        ("^b", "x", Start::Line, "bb", &[(0, 1)]),
        ("^b", "x", Start::After('a'), "bb", &[]),
        (r"\Ab", "x", Start::After('a'), "bb", &[]),
        ("^b", "x", Start::After('a'), "b\nb", &[(2, 3)]),
        ("b", "w", Start::After('a'), "b b", &[(2, 3)]),
        ("b", "w", Start::After('\u{e9}'), "b b", &[(2, 3)]),
        ("b", "w", Start::After('-'), "b b", &[(0, 1), (2, 3)]),
    ];
    for &(text, flags, start, input, expected) in rows {
        let found = run(&matcher(text, flags), start, Pieces::default(), &[input]).0;
        assert_eq!(found, expected, "{text:?} {flags:?} {start:?} in {input:?}");
    }
    assert_eq!(run(&matcher("^b", "x"), Start::After('a'), SMALL, &[&"b".repeat(200)]).0, []);
}

// Bug caught: "cut" said of a whole match of exactly the overlap, because it ends where a piece ends.
#[test]
fn a_match_of_exactly_the_overlap_is_not_cut_wherever_it_ends() {
    let run_of_z = matcher("z+", "x");
    for before in 0..=200 {
        let line = dotted(before, &"z".repeat(16), 200);
        assert_eq!(pieced(&run_of_z, SMALL, &line), (vec![(before, before + 16)], false), "at {before}");
    }
}

/// As [`run`], with "no" at every `every`-th question, after which the search is resumed.
fn run_paused(matcher: &Matcher, start: Start, pieces: Pieces, parts: &[&str], every: u32) -> (Found, bool) {
    let mut search = matcher.search_in_pieces(start, pieces);
    let mut found = Vec::new();
    let mut asked = 0_u32;
    let mut go_on = || {
        asked += 1;
        assert!(asked < 100_000, "the search does not end");
        !asked.is_multiple_of(every)
    };
    // One call a part, then the end; a call that was paused is finished by resuming.
    for part in parts.iter().map(Some).chain([None]) {
        let finished = match part {
            Some(part) => search.feed(part, |m| found.push((m.start, m.end)), &mut go_on),
            None => search.end(|m| found.push((m.start, m.end)), &mut go_on),
        };
        if finished {
            continue;
        }
        assert!(!search.feed("cat z\n", |m| found.push((m.start, m.end)), &mut go_on), "fed while paused");
        assert!(!search.end(|m| found.push((m.start, m.end)), &mut go_on), "ended while paused");
        while !search.resume(|m| found.push((m.start, m.end)), &mut go_on) {}
    }
    (found, search.cut())
}

// Bug caught: a pause that drops the rest of a part, of a piece or of a line, or searches it twice: a match lost or told
// twice by a view that answers rows in between.
#[test]
fn a_paused_search_goes_on_where_it_stopped() {
    let long = format!("{}cat{}\r\nb cat", ".".repeat(70), "z".repeat(100));
    let many = "cat cat\r\ncat\n\ncat cat cat\rcat".to_owned();
    let empty = format!("axxa\nxx\n\n{}x\r", "\u{e9}".repeat(50));
    let rows = [
        ("z+", "x", Start::Line, &long),
        ("cat", "w", Start::Line, &long),
        ("cat$|^b", "x", Start::Line, &long),
        ("cat", "", Start::Line, &many),
        ("x*", "x", Start::Line, &empty),
        ("(.*foo)?", "x", Start::Line, &many),
        (r"\bcat", "x", Start::After('a'), &many),
        ("q", "", Start::Line, &long),
    ];
    for (text, flags, start, input) in rows {
        let matcher = matcher(text, flags);
        for chars in [1, 7, 1000] {
            let parts = parts(input, chars);
            let whole = run(&matcher, start, SMALL, &parts);
            for every in [1, 2, 3, 5, 17] {
                let paused = run_paused(&matcher, start, SMALL, &parts, every);
                assert_eq!(paused, whole, "{text:?} {flags:?} in parts of {chars}, no at every {every}");
            }
        }
    }
}

// Bug caught: the escaped selection that Ctrl+F puts into the field of an expression getting the engine's small cache,
// and searched in its length times the text's.
#[test]
fn the_longest_selection_escaped_as_an_expression_is_searched_in_one_pass() {
    bounded(|| {
        for letter in ["a", "\u{e9}"] {
            let longest = letter.repeat(4096);
            let letters = (1 << 20) / letter.len();
            let solid = letter.repeat(letters);
            let each: Found = (0..letters / 4096).map(|i| (i * longest.len(), (i + 1) * longest.len())).collect();
            for flags in ["x", "cx"] {
                assert_eq!(all(&find::escape(&longest), flags, &solid), each, "{letter} {flags:?}");
            }
        }
    });
}

fn put_in(expression: &str, flags: &str, line: &str, replacement: &str) -> String {
    let found = all(expression, flags, line)[0];
    matcher(expression, flags).replacement(line, found.0..found.1, replacement).into_owned()
}

// Breaks (bug), by row: `regex`'s own reading of `$1a`; a missing group put in as nothing; `$10` read one way only; the
// whole word's wrap counted as a group; the line's end taken for the line's; a literal query's `$1` taken for a group.
#[test]
fn a_replacement_puts_in_the_found_groups() {
    let ten = "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)";
    for (expression, flags, line, replacement, result) in [
        (r"(\w+)=(\w+)", "x", "key=value", "$2=$1", "value=key"),
        (r"(\w+)", "x", "ab", "$1a", "aba"),
        (r"(\w+)", "x", "ab", "$$1", "$1"),
        ("(a)(b)", "x", "ab", "$3 $30", "$3 $30"),
        ("(a)|(b)", "x", "b", "[$1|$2]", "[|b]"),
        ("a(b)", "x", "ab", "$0 $&", "ab ab"),
        (ten, "x", "abcdefghij", "$10", "j"),
        ("(a)", "x", "a", "$10 $01", "a0 a1"),
        ("a", "x", "a", r"$x ${1} \n $", r"$x ${1} \n $"),
        ("(cat)", "xw", "a cat.\r\n", "$1s", "cats"),
        ("(a)$", "x", "ba\r\n", "<$1>", "<a>"),
        (r"\B(b)", "x", "éb", "<$1>", "<b>"),
        ("a(b)", "", "a(b)", "$1", "$1"),
    ] {
        assert_eq!(put_in(expression, flags, line, replacement), result, "{expression:?} {replacement:?}");
    }
}

// Breaks (bug): in a line searched in pieces, the groups of another match than the one found: cut at a piece's end, or
// far from the line's start.
#[test]
fn in_a_long_line_the_groups_are_those_of_the_match_as_found() {
    let far = format!("{}key=value;", "-".repeat(find::PIECE));
    assert_eq!(put_in(r"(\w+)=(\w+)", "x", &far, "$2=$1"), "value=key");
    let long = "a".repeat(find::PIECE + find::OVERLAP);
    let found = all("(a+)", "x", &long)[0];
    assert!(found.1 < long.len(), "precondition: cut");
    assert_eq!(put_in("(a+)", "x", &long, "$1").len(), found.1 - found.0);
}

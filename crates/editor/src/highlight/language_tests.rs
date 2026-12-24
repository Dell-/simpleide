//! Unit tests of the engine on small languages written here, the order of rules included: they hold no built-in data.
//! Registered in `language.rs`. In these languages state 0 is the code and state 1 a block comment.

use super::*;
use crate::highlight::{LONG_LINE, class};

const CODE: LineState = LineState(0);
const COMMENT: LineState = LineState(1);

const FILES: FileTypes = FileTypes { names: &[], extensions: &["x"] };

const fn rule(pattern: &'static str, class: Option<&'static str>, next: Option<usize>) -> Rule {
    Rule { pattern, class, next }
}

static LIMITS: Language = Language::new(
    "limits",
    FILES,
    &[
        State {
            name: "code",
            rules: &[
                rule(r#""[^"]*""#, Some(class::STRING), None),
                rule("€+", Some(class::CONSTANT), None),
                rule(r"/\*", Some(class::COMMENT), Some(1)),
            ],
        },
        State {
            name: "comment",
            rules: &[rule(r"\*/", Some(class::COMMENT), Some(0)), rule(r"[^*]+|\*", Some(class::COMMENT), None)],
        },
    ],
);

fn line(language: &Language, text: &str, state: LineState) -> (Vec<Span>, LineState) {
    let mut spans = Vec::new();
    let next = language.line(text, state, &mut spans);
    (spans, next)
}

/// Break: a line of exactly `LONG_LINE` bytes is not coloured (limit off by one: `>=`), or one byte more is coloured.
/// A bug: the limit is the kit's.
#[test]
fn a_line_of_exactly_the_limit_is_coloured() {
    let at = format!("\"{}\"", "a".repeat(LONG_LINE - 2));
    assert_eq!(at.len(), 10_000);
    let (spans, state) = line(&LIMITS, &at, CODE);
    assert_eq!(spans, vec![Span { range: 0..10_000, class: class::STRING }]);
    assert_eq!(state, CODE);

    let (spans, state) = line(&LIMITS, &"€".repeat(3333), CODE); // 9,999 bytes, 3,333 characters
    assert_eq!(spans, vec![Span { range: 0..9_999, class: class::CONSTANT }]);
    assert_eq!(state, CODE);
}

/// Break: the limit counted in characters instead of bytes; a long line resetting the state to the initial one (the
/// comment closes silently); a long line coloured. A bug.
#[test]
fn a_line_over_the_limit_is_plain_and_keeps_the_state() {
    let over = format!("\"{}\"", "a".repeat(LONG_LINE - 1));
    assert_eq!(over.len(), 10_001);
    assert_eq!(line(&LIMITS, &over, CODE), (vec![], CODE));
    // An open block comment stays open through a long line.
    assert_eq!(line(&LIMITS, &over, COMMENT), (vec![], COMMENT));
    // 3,334 characters of 3 bytes: over the limit in bytes only.
    assert_eq!(line(&LIMITS, &"€".repeat(3334), CODE), (vec![], CODE));
    // The line after it still sees the open comment.
    let (spans, state) = line(&LIMITS, "x */", COMMENT);
    assert_eq!(spans.iter().map(|s| s.range.end).max(), Some(4));
    assert_eq!(state, CODE);
}

static ORDER_AB: Language = Language::new(
    "order-ab",
    FILES,
    &[State {
        name: "code",
        rules: &[rule("ab", Some(class::TYPE), None), rule(r"a\w*", Some(class::FUNCTION), None)],
    }],
);
static ORDER_BA: Language = Language::new(
    "order-ba",
    FILES,
    &[State {
        name: "code",
        rules: &[rule(r"a\w*", Some(class::FUNCTION), None), rule("ab", Some(class::TYPE), None)],
    }],
);

/// Break: the rules of a state tried by longest match or last first; at one position the earlier rule must win.
/// The same text under two rule orders gives two answers. A bug (rules are read in order).
#[test]
fn an_earlier_rule_beats_a_later_one_at_the_same_position() {
    let (spans, _) = line(&ORDER_AB, "abc", CODE);
    assert_eq!(spans, vec![Span { range: 0..2, class: class::TYPE }]);
    let (spans, _) = line(&ORDER_BA, "abc", CODE);
    assert_eq!(spans, vec![Span { range: 0..3, class: class::FUNCTION }]);
}

static COUNTED: Language = Language::new(
    "counted",
    FILES,
    &[State { name: "code", rules: &[rule(r"\d+", Some(class::NUMBER), None)] }],
);

/// Break: compiling on every call (a counter above 1), compiling at construction (a counter above 0 before use),
/// the compile skipped (no span). A bug (compiled once at first use).
#[test]
fn a_language_compiles_at_its_first_use_and_once() {
    assert_eq!(COUNTED.compilations(), 0);
    let (spans, _) = line(&COUNTED, "a 12", CODE);
    assert_eq!(spans, vec![Span { range: 2..4, class: class::NUMBER }]);
    assert_eq!(COUNTED.compilations(), 1);
    line(&COUNTED, "7", CODE);
    line(&COUNTED, "8", CODE);
    assert_eq!(COUNTED.prepare(), Ok(()));
    assert_eq!(COUNTED.compilations(), 1);
}

static BROKEN: Language = Language::new(
    "Broken",
    FILES,
    &[
        State { name: "code", rules: &[rule(r"\d+", Some(class::NUMBER), Some(1))] },
        State {
            name: "other",
            rules: &[rule("ok", None, None), rule("fine", None, None), rule("(unclosed", Some(class::STRING), None)],
        },
    ],
);

/// Break: a panic (`unwrap`) on a bad expression; an error that does not say which language, state and rule; a
/// language that half works. A bug (a view must not panic on a bad language).
#[test]
fn a_bad_expression_is_an_error_naming_the_rule_and_never_a_panic() {
    let err = BROKEN.prepare().unwrap_err();
    assert_eq!(err.language, "Broken");
    assert_eq!((err.state, err.rule), (1, 2));
    assert_eq!(err.pattern, "(unclosed");
    assert!(err.to_string().contains("Broken"), "{err}");
    assert!(err.to_string().contains("(unclosed"), "{err}");
    // The same error again, with no second compile; a line is then plain and keeps its state.
    assert_eq!(BROKEN.prepare().unwrap_err(), err);
    assert_eq!(BROKEN.compilations(), 1);
    assert_eq!(line(&BROKEN, "12 ok", COMMENT), (vec![], COMMENT));
    assert_eq!(line(&BROKEN, "12", CODE), (vec![], CODE));
}

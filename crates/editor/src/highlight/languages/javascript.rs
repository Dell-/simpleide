//! JavaScript. States: 0 code, 1 block comment, 2 double-quoted string, 3 single-quoted string, 4 template
//! string, 5 after `return`. A quoted string ends at the end of its line; a template string may run over lines.
//! TypeScript shares the states and the patterns below.

use super::{BLOCK_COMMENT, enter, leave, rule};
use crate::highlight::{FileTypes, Language, Rule, State, class};

pub(super) const NUMBER: &str =
    r"\b(?:0[xX][0-9a-fA-F_]+|0[bB][01_]+|0[oO][0-7_]+|\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?n?)\b";
pub(super) const CONSTANT: &str = r"\b(?:true|false|null|undefined|NaN|Infinity)\b";
pub(super) const CONTROL: &str =
    r"\b(?:if|else|for|while|do|switch|case|default|break|continue|try|catch|finally|throw)\b";
pub(super) const CALL: &str = r"\b([A-Za-z_$][\w$]*)\s*\(";
macro_rules! regexp_literal {
    () => {
        r"/(?:[^*/\\\[\n]|\\.|\[(?:[^\]\\]|\\.)*\])(?:[^/\\\[\n]|\\.|\[(?:[^\]\\]|\\.)*\])*/[dgimsuvy]*"
    };
}
/// A regexp literal: only after a bracket, an operator or `return`, so that a division stays plain; its body never starts
/// with `*` (that is a comment). The prefix is consumed plain, the group colours the literal.
pub(super) const REGEXP: &str = concat!(r"(?:^|[(,=:\[!&|?{};])\s*(", regexp_literal!(), ")");
/// `return` has its own state, so that it keeps its colour before a literal.
pub(super) const RETURN: &str = r"\breturn\b";
pub(super) static AFTER_RETURN_RULES: [Rule; 2] =
    [enter(concat!(r"\s*(", regexp_literal!(), ")"), class::REGEXP, 0), leave("", 0)];

const BLOCK: usize = 1;
const DOUBLE: usize = 2;
const SINGLE: usize = 3;
const TEMPLATE: usize = 4;
const AFTER_RETURN: usize = 5;

static CODE: [Rule; 12] = [
    rule(r"//.*", class::COMMENT),
    enter(r"/\*", class::COMMENT, BLOCK),
    enter(r#"""#, class::STRING, DOUBLE),
    enter(r"'", class::STRING, SINGLE),
    enter(r"`", class::STRING, TEMPLATE),
    rule(REGEXP, class::REGEXP),
    rule(NUMBER, class::NUMBER),
    rule(CONSTANT, class::CONSTANT),
    enter(RETURN, class::KEYWORD_CONTROL, AFTER_RETURN),
    rule(CONTROL, class::KEYWORD_CONTROL),
    rule(
        r"\b(?:async|await|class|const|delete|export|extends|from|function|import|in|instanceof|let|new|of|static|super|this|typeof|var|void|yield)\b",
        class::KEYWORD,
    ),
    // After the keywords, so `if (` stays a keyword; the group colours the name, not its bracket.
    rule(CALL, class::FUNCTION),
];

pub(super) static DOUBLE_RULES: [Rule; 4] = quoted(r#"""#, r#"[^"\\]+"#);
pub(super) static SINGLE_RULES: [Rule; 4] = quoted("'", r"[^'\\]+");

const fn quoted(close: &'static str, body: &'static str) -> [Rule; 4] {
    [
        enter(close, class::STRING, 0),
        rule(r"\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F]+\}|u[0-9a-fA-F]{4}|.)?", class::STRING_ESCAPE),
        rule(body, class::STRING),
        leave(r"\z", 0),
    ]
}

pub(super) static TEMPLATE_RULES: [Rule; 3] = [
    enter(r"`", class::STRING, 0),
    rule(r"\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F]+\}|u[0-9a-fA-F]{4}|.)?", class::STRING_ESCAPE),
    rule(r"[^`\\]+", class::STRING),
];

static STATES: [State; 6] = [
    State { name: "code", rules: &CODE },
    State { name: "block comment", rules: &BLOCK_COMMENT },
    State { name: "double-quoted string", rules: &DOUBLE_RULES },
    State { name: "single-quoted string", rules: &SINGLE_RULES },
    State { name: "template string", rules: &TEMPLATE_RULES },
    State { name: "after return", rules: &AFTER_RETURN_RULES },
];

pub fn javascript() -> Language {
    Language::new("JavaScript", FileTypes { names: &[], extensions: &["js", "mjs", "cjs", "jsx"] }, &STATES)
}

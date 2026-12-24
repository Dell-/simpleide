//! Go. States: 0 code, 1 block comment.

use super::{BLOCK_COMMENT, enter, rule};
use crate::highlight::{FileTypes, Language, Rule, State, class};

static CODE: [Rule; 12] = [
    rule(r"//.*", class::COMMENT),
    enter(r"/\*", class::COMMENT, 1),
    rule(r#""(?:[^"\\]|\\.)*"?"#, class::STRING),
    rule(r"`[^`]*`?", class::STRING),
    rule(r"'(?:\\.[^']*|[^\\'])'", class::STRING),
    rule(r"\b(?:0[xX][0-9a-fA-F_]+|0[bB][01_]+|\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?)\b", class::NUMBER),
    rule(r"\b(?:true|false|nil|iota)\b", class::CONSTANT),
    rule(r"\b(?:break|case|continue|default|else|fallthrough|for|goto|if|range|return|select|switch)\b", class::KEYWORD_CONTROL),
    rule(r"\b(?:chan|const|defer|func|go|import|interface|map|package|struct|type|var)\b", class::KEYWORD),
    rule(
        r"\b(?:any|bool|byte|complex64|complex128|error|float32|float64|int|int8|int16|int32|int64|rune|string|uint|uint8|uint16|uint32|uint64|uintptr)\b",
        class::TYPE,
    ),
    // After the keywords, so `if (` stays a keyword; the group colours the name, not its bracket.
    rule(r"\b([A-Za-z_]\w*)\s*\(", class::FUNCTION),
    rule(r"\b[A-Z]\w*\b", class::TYPE),
];

static STATES: [State; 2] = [State { name: "code", rules: &CODE }, State { name: "block comment", rules: &BLOCK_COMMENT }];

pub fn go() -> Language {
    Language::new("Go", FileTypes { names: &[], extensions: &["go"] }, &STATES)
}

//! Java. States: 0 code, 1 block comment.

use super::{BLOCK_COMMENT, enter, rule};
use crate::highlight::{FileTypes, Language, Rule, State, class};

static CODE: [Rule; 10] = [
    rule(r"//.*", class::COMMENT),
    enter(r"/\*", class::COMMENT, 1),
    rule(r#""(?:[^"\\]|\\.)*"?"#, class::STRING),
    rule(r"'(?:\\.[^']*|[^\\'])'", class::STRING),
    rule(r"\b(?:0[xX][0-9a-fA-F_]+|\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?)[lLfFdD]?\b", class::NUMBER),
    rule(r"\b(?:true|false|null)\b|\b[A-Z][A-Z0-9_]+\b", class::CONSTANT),
    rule(r"\b(?:if|else|for|while|do|switch|case|default|break|continue|return|try|catch|finally|throw)\b", class::KEYWORD_CONTROL),
    rule(
        r"\b(?:abstract|assert|class|enum|extends|final|implements|import|instanceof|interface|native|new|package|private|protected|public|static|super|synchronized|this|throws|transient|volatile|var)\b",
        class::KEYWORD,
    ),
    rule(r"\b(?:void|boolean|byte|char|short|int|long|float|double)\b|\b[A-Z]\w*\b", class::TYPE),
    // After the keywords, so `if (` stays a keyword; the group colours the name, not its bracket.
    rule(r"\b([a-z_]\w*)\s*\(", class::FUNCTION),
];

static STATES: [State; 2] = [State { name: "code", rules: &CODE }, State { name: "block comment", rules: &BLOCK_COMMENT }];

pub fn java() -> Language {
    Language::new("Java", FileTypes { names: &[], extensions: &["java"] }, &STATES)
}

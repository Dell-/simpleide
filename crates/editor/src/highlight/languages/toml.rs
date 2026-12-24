//! TOML. One state; multi-line strings are not followed.

use super::rule;
use crate::highlight::{FileTypes, Language, Rule, State, class};

macro_rules! key {
    () => {
        r#"(?:[A-Za-z0-9_-]+|"[^"]*"|'[^']*')"#
    };
}

static CODE: [Rule; 8] = [
    rule(r"#.*", class::COMMENT),
    // Only keys between the brackets: a line of a nested array is no header.
    rule(concat!(r"^\s*\[\[?\s*", key!(), r"(?:\s*\.\s*", key!(), r")*\s*\]\]?"), class::TAG),
    // A key: the group colours the name, the `=` is consumed plain. Also the keys of an inline table.
    rule(r#"(?:^\s*|[{,]\s*)([A-Za-z0-9_.-]+|"[^"]*"|'[^']*')\s*="#, class::PROPERTY),
    rule(r#""(?:[^"\\]|\\.)*"?"#, class::STRING),
    rule(r"'[^']*'?", class::STRING),
    rule(r"\b(?:true|false|inf|nan)\b", class::CONSTANT),
    rule(r"[+-]?\b\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?\b", class::NUMBER),
    rule(r"[+-]?\b0[xob][0-9a-fA-F_]+\b", class::NUMBER),
];

static STATES: [State; 1] = [State { name: "code", rules: &CODE }];

pub fn toml() -> Language {
    Language::new("TOML", FileTypes { names: &[], extensions: &["toml"] }, &STATES)
}

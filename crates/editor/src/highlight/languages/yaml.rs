//! YAML. One state; block scalars and multi-line strings are not followed.

use super::{leave, rule};
use crate::highlight::{FileTypes, Language, Rule, State, class};

static CODE: [Rule; 9] = [
    // A comment starts a word; the group is the comment, the space before it is plain.
    rule(r"(?:^|\s)(#.*)", class::COMMENT),
    // A key: the group colours the name, the colon is consumed plain. A list dash may come first.
    rule(r#"^\s*(?:-\s+)*([^\s#:'"\[\]{},][^#:]*?|"[^"]*"|'[^']*')\s*:(?:\s|$)"#, class::PROPERTY),
    rule(r#""(?:[^"\\]|\\.)*"?"#, class::STRING),
    rule(r"'[^']*'?", class::STRING),
    rule(r"\b(?:true|false|null)\b", class::CONSTANT),
    // `~` is null only alone, not at the head of a path or the end of a word.
    leave(r"~[^\s,\]}]+", 0),
    rule(r"\B~", class::CONSTANT),
    rule(r"-?\b\d[\d_]*(?:\.\d+)?(?:[eE][+-]?\d+)?\b", class::NUMBER),
    rule(r"-?\b0x[0-9a-fA-F]+\b", class::NUMBER),
];

static STATES: [State; 1] = [State { name: "value", rules: &CODE }];

pub fn yaml() -> Language {
    Language::new("YAML", FileTypes { names: &[], extensions: &["yml", "yaml"] }, &STATES)
}

//! Markdown. One state; fenced code and embedded languages are not followed (a hard case, accepted).

use super::rule;
use crate::highlight::{FileTypes, Language, Rule, State, class};

static CODE: [Rule; 3] = [
    rule(r"^ {0,3}#{1,6}(?:\s.*)?$", class::HEADING),
    // The marker only, not the item's text.
    rule(r"^\s*([-*+]|\d+[.)])\s", class::LIST),
    rule(r"`[^`]+`", class::STRING),
];

static STATES: [State; 1] = [State { name: "text", rules: &CODE }];

pub fn markdown() -> Language {
    Language::new("Markdown", FileTypes { names: &[], extensions: &["md"] }, &STATES)
}

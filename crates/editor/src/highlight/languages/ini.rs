//! INI. One state.

use super::rule;
use crate::highlight::{FileTypes, Language, Rule, State, class};

static CODE: [Rule; 4] = [
    rule(r"^\s*[;#].*", class::COMMENT),
    rule(r"^\s*\[[^\]]*\]", class::TAG),
    // A key: the group colours the name, the separator is consumed plain.
    rule(r"^\s*([^\s=:\[;#][^=:]*?)\s*[=:]", class::PROPERTY),
    rule(r#""[^"]*"?|'[^']*'?"#, class::STRING),
];

static STATES: [State; 1] = [State { name: "line", rules: &CODE }];

pub fn ini() -> Language {
    Language::new("INI", FileTypes { names: &[], extensions: &["ini", "cfg"] }, &STATES)
}

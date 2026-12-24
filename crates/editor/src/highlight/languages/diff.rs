//! Diff. One state; a line is judged by its first characters.

use super::rule;
use crate::highlight::{FileTypes, Language, Rule, State, class};

static LINE: [Rule; 4] = [
    // File headers and hunk headers, before the `+` / `-` lines they look like.
    rule(r"^(?:diff |\+\+\+ |--- |@@).*", class::HEADING),
    rule(r"^(?:index |new file|deleted file|old mode|new mode|similarity |rename |\\).*", class::COMMENT),
    rule(r"^\+.*", class::INSERTED),
    rule(r"^-.*", class::DELETED),
];

static STATES: [State; 1] = [State { name: "line", rules: &LINE }];

pub fn diff() -> Language {
    Language::new("Diff", FileTypes { names: &[], extensions: &["diff", "patch"] }, &STATES)
}

//! Makefile. One state; a recipe is not read as shell (a hard case, accepted).

use super::rule;
use crate::highlight::{FileTypes, Language, Rule, State, class};

static CODE: [Rule; 4] = [
    // A comment starts a word; the group is the comment, the space before it is plain.
    rule(r"(?:^|\s)(#.*)", class::COMMENT),
    rule(
        r"^\s*(-?include|sinclude|ifeq|ifneq|ifdef|ifndef|else|endif|define|endef|export|unexport|override|vpath)\b",
        class::KEYWORD,
    ),
    // A variable on the left of an assignment: the group is the name, the operator is consumed plain.
    rule(r"^\s*([A-Za-z_][A-Za-z0-9_.]*)\s*(?:::=|[:+?!]?=)", class::PROPERTY),
    rule(r#""(?:[^"\\]|\\.)*"?|'[^']*'?"#, class::STRING),
];

static STATES: [State; 1] = [State { name: "line", rules: &CODE }];

pub fn makefile() -> Language {
    Language::new("Makefile", FileTypes { names: &["Makefile"], extensions: &["mk"] }, &STATES)
}

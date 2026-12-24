//! Dockerfile. One state; a line continued with a backslash is read line by line.

use super::rule;
use crate::highlight::{FileTypes, Language, Rule, State, class};

static CODE: [Rule; 4] = [
    rule(r"^\s*#.*", class::COMMENT),
    // The instruction at the start of a line, in either case; the group is the word.
    rule(
        r"^\s*((?i:from|run|cmd|label|maintainer|expose|env|add|copy|entrypoint|volume|user|workdir|arg|onbuild|stopsignal|healthcheck|shell))\b",
        class::KEYWORD,
    ),
    // `NAME=value` of ENV, ARG, LABEL and a flag such as `--from=`: the group is the name.
    rule(r"\b([A-Za-z_][A-Za-z0-9_.-]*)=", class::PROPERTY),
    rule(r#""(?:[^"\\]|\\.)*"?|'[^']*'?"#, class::STRING),
];

static STATES: [State; 1] = [State { name: "line", rules: &CODE }];

pub fn dockerfile() -> Language {
    Language::new("Dockerfile", FileTypes { names: &["Dockerfile"], extensions: &[] }, &STATES)
}

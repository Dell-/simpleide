//! XML. States: 0 text, 1 inside a tag, 2 comment. Also for `svg`.

use super::{enter, rule};
use crate::highlight::{FileTypes, Language, Rule, State, class};

static TEXT: [Rule; 2] = [
    enter(r"<!--", class::COMMENT, 2),
    // The group colours the name only; `<`, `/` and `?` stay plain.
    enter(r"<[/?]?([A-Za-z_][A-Za-z0-9_:.-]*)", class::TAG, 1),
];

static TAG: [Rule; 4] = [
    Rule { pattern: r"[/?]?>", class: None, next: Some(0) },
    rule(r#""[^"]*"?|'[^']*'?"#, class::STRING),
    rule(r"[A-Za-z_:][A-Za-z0-9_:.-]*", class::PROPERTY),
    Rule { pattern: r"[^\s>]", class: None, next: None },
];

static COMMENT: [Rule; 2] = [enter(r"-->", class::COMMENT, 0), rule(r"[^-]+|-", class::COMMENT)];

static STATES: [State; 3] = [
    State { name: "text", rules: &TEXT },
    State { name: "tag", rules: &TAG },
    State { name: "comment", rules: &COMMENT },
];

pub fn xml() -> Language {
    Language::new("XML", FileTypes { names: &[], extensions: &["xml", "svg"] }, &STATES)
}

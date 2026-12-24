//! CSS. States: 0 outside a rule (selectors and at-rules stay plain), 1 inside `{ }`, 2 comment outside,
//! 3 comment inside.

use super::{enter, rule};
use crate::highlight::{FileTypes, Language, Rule, State, class};

static OUTSIDE: [Rule; 4] = [
    enter(r"/\*", class::COMMENT, 2),
    rule(r#""[^"]*"?|'[^']*'?"#, class::STRING),
    // A declaration outside a block (a fragment) still has its property; `a:hover` has no space after the colon.
    rule(r"^\s*(-{0,2}[A-Za-z][A-Za-z0-9-]*)\s*:\s", class::PROPERTY),
    Rule { pattern: r"\{", class: None, next: Some(1) },
];

static INSIDE: [Rule; 6] = [
    enter(r"/\*", class::COMMENT, 3),
    Rule { pattern: r"\}", class: None, next: Some(0) },
    rule(r#""[^"]*"?|'[^']*'?"#, class::STRING),
    // A property, at the start of a declaration: the group colours the name, the colon is consumed plain.
    rule(r"(?:^|[{;\s])\s*(-{0,2}[A-Za-z][A-Za-z0-9-]*)\s*:", class::PROPERTY),
    rule(r"#[0-9a-fA-F]{3,8}\b", class::NUMBER),
    rule(r"(?:^|[^\w-])(-?(?:\d+\.?\d*|\.\d+)(?:[a-zA-Z]+|%)?)", class::NUMBER),
];

static COMMENT_OUTSIDE: [Rule; 2] = [enter(r"\*/", class::COMMENT, 0), rule(r"[^*]+|\*", class::COMMENT)];
static COMMENT_INSIDE: [Rule; 2] = [enter(r"\*/", class::COMMENT, 1), rule(r"[^*]+|\*", class::COMMENT)];

static STATES: [State; 4] = [
    State { name: "outside", rules: &OUTSIDE },
    State { name: "inside", rules: &INSIDE },
    State { name: "comment outside", rules: &COMMENT_OUTSIDE },
    State { name: "comment inside", rules: &COMMENT_INSIDE },
];

pub fn css() -> Language {
    Language::new("CSS", FileTypes { names: &[], extensions: &["css"] }, &STATES)
}

//! HTML. States: 0 text, 1 inside a tag, 2 comment. `<script>` and `<style>` bodies are read as text (an
//! embedded language, accepted).

use super::{enter, rule};
use crate::highlight::{FileTypes, Language, Rule, State, class};

static TEXT: [Rule; 2] = [
    enter(r"<!--", class::COMMENT, 2),
    // The group colours the name only; `<` and `/` stay plain.
    enter(r"</?([A-Za-z][A-Za-z0-9:.-]*)", class::TAG, 1),
];

static TAG: [Rule; 5] = [
    Rule { pattern: r"/?>", class: None, next: Some(0) },
    rule(r#""[^"]*"?|'[^']*'?"#, class::STRING),
    // An unquoted value is plain, so it is not read as an attribute name.
    Rule { pattern: r#"=\s*[^\s"'=<>`]+"#, class: None, next: None },
    rule(r"[A-Za-z_:@][A-Za-z0-9_:.@-]*", class::PROPERTY),
    // `=` stays plain.
    Rule { pattern: r"[^\s>]", class: None, next: None },
];

static COMMENT: [Rule; 2] = [enter(r"-->", class::COMMENT, 0), rule(r"[^-]+|-", class::COMMENT)];

static STATES: [State; 3] = [
    State { name: "text", rules: &TEXT },
    State { name: "tag", rules: &TAG },
    State { name: "comment", rules: &COMMENT },
];

pub fn html() -> Language {
    Language::new("HTML", FileTypes { names: &[], extensions: &["html", "htm"] }, &STATES)
}

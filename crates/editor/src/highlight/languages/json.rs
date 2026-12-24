//! JSON: one state; a string followed by a colon is a key.

use crate::highlight::{FileTypes, Language, Rule, State, class};

static VALUE: [Rule; 4] = [
    // The colon is looked ahead through the group: only the key is coloured.
    Rule { pattern: r#"("(?:[^"\\]|\\.)*")\s*:"#, class: Some(class::PROPERTY), next: None },
    Rule { pattern: r#""(?:[^"\\]|\\.)*""#, class: Some(class::STRING), next: None },
    Rule { pattern: r"-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?", class: Some(class::NUMBER), next: None },
    Rule { pattern: r"\b(?:true|false|null)\b", class: Some(class::CONSTANT), next: None },
];

static STATES: [State; 1] = [State { name: "value", rules: &VALUE }];

pub fn json() -> Language {
    Language::new("JSON", FileTypes { names: &[], extensions: &["json"] }, &STATES)
}

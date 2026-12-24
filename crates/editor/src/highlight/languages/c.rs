//! C. States: 0 code, 1 block comment.

use super::{BLOCK_COMMENT, enter, rule};
use crate::highlight::{FileTypes, Language, Rule, State, class};

static CODE: [Rule; 10] = [
    rule(r"//.*", class::COMMENT),
    enter(r"/\*", class::COMMENT, 1),
    rule(r#""(?:[^"\\]|\\.)*"?"#, class::STRING),
    rule(r"'(?:\\.[^']*|[^\\'])'", class::STRING),
    // A preprocessor directive is a keyword; its argument stays plain.
    rule(r"^\s*(#\s*[a-z]+)", class::KEYWORD),
    rule(r"\b(?:0[xX][0-9a-fA-F]+|\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)[uUlLfF]*\b", class::NUMBER),
    rule(r"\b(?:if|else|for|while|do|switch|case|default|break|continue|return|goto)\b", class::KEYWORD_CONTROL),
    rule(r"\b(?:const|enum|extern|inline|register|sizeof|static|struct|typedef|union|volatile)\b", class::KEYWORD),
    rule(r"\b(?:void|char|short|int|long|float|double|signed|unsigned|bool|[a-z][a-z0-9_]*_t)\b", class::TYPE),
    // After the keywords, so `if (` stays a keyword; the group colours the name, not its bracket.
    rule(r"\b([A-Za-z_]\w*)\s*\(", class::FUNCTION),
];

static STATES: [State; 2] = [State { name: "code", rules: &CODE }, State { name: "block comment", rules: &BLOCK_COMMENT }];

pub fn c() -> Language {
    Language::new("C", FileTypes { names: &[], extensions: &["c", "h"] }, &STATES)
}

//! SQL. States: 0 code, 1 block comment. Keywords match in either case; dialects are not told apart.

use super::{BLOCK_COMMENT, enter, rule};
use crate::highlight::{FileTypes, Language, Rule, State, class};

static CODE: [Rule; 6] = [
    rule(r"--.*", class::COMMENT),
    enter(r"/\*", class::COMMENT, 1),
    rule(r"'(?:[^']|'')*'?", class::STRING),
    rule(r"\b\d+(?:\.\d+)?\b", class::NUMBER),
    // A known function before its bracket: the group colours the name only.
    rule(
        r"(?i)\b(count|sum|avg|min|max|abs|round|coalesce|nullif|length|lower|upper|substr|substring|trim|concat|now|cast|extract|replace|ifnull)\s*\(",
        class::FUNCTION,
    ),
    rule(
        r"(?i)\b(?:select|from|where|and|or|not|in|is|null|as|join|inner|left|right|full|outer|cross|on|group|by|order|having|limit|offset|union|all|distinct|insert|into|values|update|set|delete|create|alter|drop|table|index|view|primary|key|foreign|references|default|unique|constraint|case|when|then|else|end|like|between|exists|asc|desc|true|false|with|begin|commit|rollback)\b",
        class::KEYWORD,
    ),
];

static STATES: [State; 2] = [State { name: "code", rules: &CODE }, State { name: "block comment", rules: &BLOCK_COMMENT }];

pub fn sql() -> Language {
    Language::new("SQL", FileTypes { names: &[], extensions: &["sql"] }, &STATES)
}

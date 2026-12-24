//! Python. States: 0 code, 1 triple-double-quoted string, 2 triple-single-quoted string, 3 after
//! `class`.

use super::{enter, leave, rule};
use crate::highlight::{FileTypes, Language, Rule, State, class};

static CODE: [Rule; 11] = [
    rule(r"#.*", class::COMMENT),
    enter(r#"[rRbBfFuU]{0,2}""""#, class::STRING, 1),
    enter(r"[rRbBfFuU]{0,2}'''", class::STRING, 2),
    rule(r#"[rRbBfFuU]{0,2}"(?:[^"\\]|\\.)*"?"#, class::STRING),
    rule(r"[rRbBfFuU]{0,2}'(?:[^'\\]|\\.)*'?", class::STRING),
    rule(
        r"\b(?:0[xX][0-9a-fA-F_]+|0[bB][01_]+|0[oO][0-7_]+|\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?j?)\b",
        class::NUMBER,
    ),
    rule(r"\b(?:True|False|None)\b", class::CONSTANT),
    rule(r"\b(?:if|elif|else|for|while|break|continue|return|try|except|finally|raise)\b", class::KEYWORD_CONTROL),
    enter(r"\bclass\b", class::KEYWORD, 3),
    rule(
        r"\b(?:and|as|assert|async|await|def|del|from|global|import|in|is|lambda|nonlocal|not|or|pass|with|yield)\b",
        class::KEYWORD,
    ),
    // After the keywords, so `if (` stays a keyword; the group colours the name, not its bracket.
    rule(r"\b([A-Za-z_]\w*)\s*\(", class::FUNCTION),
];

static DOUBLE: [Rule; 2] = [enter(r#"""""#, class::STRING, 0), rule(r#"[^"]+|""#, class::STRING)];
static SINGLE: [Rule; 2] = [enter(r"'''", class::STRING, 0), rule(r"[^']+|'", class::STRING)];

// A capitalised name is a type, as in the other languages; the call rule would take it for a function.
static CLASS_NAME: [Rule; 2] = [enter(r"\s*([A-Z]\w*)", class::TYPE, 0), leave(r"\s*\w*", 0)];

static STATES: [State; 4] = [
    State { name: "code", rules: &CODE },
    State { name: "triple-double-quoted string", rules: &DOUBLE },
    State { name: "triple-single-quoted string", rules: &SINGLE },
    State { name: "class name", rules: &CLASS_NAME },
];

pub fn python() -> Language {
    Language::new("Python", FileTypes { names: &[], extensions: &["py"] }, &STATES)
}

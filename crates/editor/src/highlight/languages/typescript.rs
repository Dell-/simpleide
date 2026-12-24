//! TypeScript: JavaScript's states and patterns, with the type keywords and the type names added. States: 0
//! code, 1 block comment, 2 double-quoted string, 3 single-quoted string, 4 template string, 5 after `return`.

use super::javascript::{
    AFTER_RETURN_RULES, CALL, CONSTANT, CONTROL, DOUBLE_RULES, NUMBER, REGEXP, RETURN, SINGLE_RULES, TEMPLATE_RULES,
};
use super::{BLOCK_COMMENT, enter, rule};
use crate::highlight::{FileTypes, Language, Rule, State, class};

static CODE: [Rule; 13] = [
    rule(r"//.*", class::COMMENT),
    enter(r"/\*", class::COMMENT, 1),
    enter(r#"""#, class::STRING, 2),
    enter(r"'", class::STRING, 3),
    enter(r"`", class::STRING, 4),
    rule(REGEXP, class::REGEXP),
    rule(NUMBER, class::NUMBER),
    rule(CONSTANT, class::CONSTANT),
    enter(RETURN, class::KEYWORD_CONTROL, 5),
    rule(CONTROL, class::KEYWORD_CONTROL),
    rule(
        r"\b(?:abstract|as|async|await|class|const|declare|delete|enum|export|extends|from|function|implements|import|in|instanceof|interface|keyof|is|let|namespace|new|of|private|protected|public|readonly|static|super|this|type|typeof|var|void|yield)\b",
        class::KEYWORD,
    ),
    rule(r"\b(?:any|bigint|boolean|never|number|object|string|symbol|unknown)\b|\b[A-Z]\w*\b", class::TYPE),
    // After the keywords, so `if (` stays a keyword; the group colours the name, not its bracket.
    rule(CALL, class::FUNCTION),
];

static STATES: [State; 6] = [
    State { name: "code", rules: &CODE },
    State { name: "block comment", rules: &BLOCK_COMMENT },
    State { name: "double-quoted string", rules: &DOUBLE_RULES },
    State { name: "single-quoted string", rules: &SINGLE_RULES },
    State { name: "template string", rules: &TEMPLATE_RULES },
    State { name: "after return", rules: &AFTER_RETURN_RULES },
];

pub fn typescript() -> Language {
    Language::new("TypeScript", FileTypes { names: &[], extensions: &["ts", "tsx"] }, &STATES)
}

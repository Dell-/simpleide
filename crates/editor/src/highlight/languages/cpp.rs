//! C++. States: 0 code, 1 block comment.

use super::{BLOCK_COMMENT, enter, rule};
use crate::highlight::{FileTypes, Language, Rule, State, class};

static CODE: [Rule; 11] = [
    rule(r"//.*", class::COMMENT),
    enter(r"/\*", class::COMMENT, 1),
    rule(r#"R?"(?:[^"\\]|\\.)*"?"#, class::STRING),
    rule(r"'(?:\\.[^']*|[^\\'])'", class::STRING),
    rule(r"^\s*(#\s*[a-z]+)", class::KEYWORD),
    rule(r"\b(?:0[xX][0-9a-fA-F']+|\d[\d']*(?:\.\d+)?(?:[eE][+-]?\d+)?)[uUlLfF]*\b", class::NUMBER),
    rule(r"\b(?:if|else|for|while|do|switch|case|default|break|continue|return|goto|try|catch|throw)\b", class::KEYWORD_CONTROL),
    rule(
        r"\b(?:alignas|auto|class|concept|const|constexpr|consteval|delete|enum|explicit|extern|final|friend|inline|mutable|namespace|new|noexcept|nullptr|operator|override|private|protected|public|requires|sizeof|static|struct|template|this|true|false|typedef|typename|union|using|virtual|volatile)\b",
        class::KEYWORD,
    ),
    rule(r"\b(?:void|char|short|int|long|float|double|signed|unsigned|bool|wchar_t|[a-z][a-z0-9_]*_t)\b", class::TYPE),
    rule(r"\b[A-Z][a-z]\w*\b", class::TYPE),
    // After the keywords, so `if (` stays a keyword; the group colours the name, not its bracket.
    rule(r"\b([A-Za-z_]\w*)\s*\(", class::FUNCTION),
];

static STATES: [State; 2] = [State { name: "code", rules: &CODE }, State { name: "block comment", rules: &BLOCK_COMMENT }];

pub fn cpp() -> Language {
    Language::new("C++", FileTypes { names: &[], extensions: &["cpp", "cc", "cxx", "hpp", "hh"] }, &STATES)
}

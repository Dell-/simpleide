//! Rust. States: 0 code, 1 block comment, 2 string, 3-6 raw string closed by `"` and 0-3 `#`.

use crate::highlight::{FileTypes, Language, Rule, State, class};

const CODE: usize = 0;
const BLOCK_COMMENT: usize = 1;
const STRING: usize = 2;

const fn rule(pattern: &'static str, class: &'static str) -> Rule {
    Rule { pattern, class: Some(class), next: None }
}

const fn enter(pattern: &'static str, class: &'static str, next: usize) -> Rule {
    Rule { pattern, class: Some(class), next: Some(next) }
}

static CODE_RULES: [Rule; 16] = [
    rule(r"//.*", class::COMMENT),
    enter(r"/\*", class::COMMENT, BLOCK_COMMENT),
    enter(r#"b?r""#, class::STRING, 3),
    enter(r##"b?r#""##, class::STRING, 4),
    enter(r###"b?r##""###, class::STRING, 5),
    enter(r####"b?r###""####, class::STRING, 6),
    // A raw identifier is plain, whatever it spells.
    Rule { pattern: r"\br#[A-Za-z_]\w*", class: None, next: None },
    enter(r#"b?""#, class::STRING, STRING),
    rule(r"b?'(?:\\.[^']*|[^\\'])'", class::STRING),
    Rule { pattern: r"'[A-Za-z_]\w*", class: None, next: None },
    rule(
        r"\b(?:0x[0-9a-fA-F_]+|0b[01_]+|0o[0-7_]+|\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?)(?:[iu](?:8|16|32|64|128|size)|f32|f64)?\b",
        class::NUMBER,
    ),
    rule(r"\b(?:true|false)\b", class::CONSTANT),
    rule(r"\b(?:if|else|match|for|while|loop|break|continue|return|in|await)\b", class::KEYWORD_CONTROL),
    rule(
        r"\b(?:as|async|const|crate|dyn|enum|extern|fn|impl|let|mod|move|mut|pub|ref|self|static|struct|super|trait|type|unsafe|use|where)\b",
        class::KEYWORD,
    ),
    // After the keywords, so `if (` stays a keyword; the group colours the name of a call or a definition, not its
    // bracket.
    rule(r"\b([a-z_][A-Za-z0-9_]*)!?\s*\(", class::FUNCTION),
    rule(r"\b[A-Z][A-Za-z0-9_]*\b", class::TYPE),
];

static BLOCK_COMMENT_RULES: [Rule; 2] = [
    Rule { pattern: r"\*/", class: Some(class::COMMENT), next: Some(CODE) },
    rule(r"[^*]+|\*", class::COMMENT),
];

static STRING_RULES: [Rule; 3] = [
    Rule { pattern: r#"""#, class: Some(class::STRING), next: Some(CODE) },
    rule(r"\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}|.)?", class::STRING_ESCAPE),
    rule(r#"[^"\\]+"#, class::STRING),
];

static RAW0: [Rule; 2] = [
    Rule { pattern: r#"""#, class: Some(class::STRING), next: Some(CODE) },
    rule(r#"[^"]+"#, class::STRING),
];
static RAW1: [Rule; 2] = [
    Rule { pattern: r##""#"##, class: Some(class::STRING), next: Some(CODE) },
    rule(r#"[^"]+|""#, class::STRING),
];
static RAW2: [Rule; 2] = [
    Rule { pattern: r###""##"###, class: Some(class::STRING), next: Some(CODE) },
    rule(r#"[^"]+|""#, class::STRING),
];
static RAW3: [Rule; 2] = [
    Rule { pattern: r####""###"####, class: Some(class::STRING), next: Some(CODE) },
    rule(r#"[^"]+|""#, class::STRING),
];

pub fn rust() -> Language {
    Language::new("Rust", FileTypes { names: &[], extensions: &["rs"] }, &STATES)
}

static STATES: [State; 7] = [
    State { name: "code", rules: &CODE_RULES },
    State { name: "block comment", rules: &BLOCK_COMMENT_RULES },
    State { name: "string", rules: &STRING_RULES },
    State { name: "raw string", rules: &RAW0 },
    State { name: "raw string #", rules: &RAW1 },
    State { name: "raw string ##", rules: &RAW2 },
    State { name: "raw string ###", rules: &RAW3 },
];

//! Shell. One state; heredocs are not followed (a hard case, accepted).

use super::rule;
use crate::highlight::{FileTypes, Language, Rule, State, class};

static CODE: [Rule; 7] = [
    // A comment starts a word: `$#` and `a#b` are not comments. The group is the comment, the space before it is plain.
    rule(r"(?:^|\s)(#.*)", class::COMMENT),
    rule(r#""(?:[^"\\]|\\.)*"?"#, class::STRING),
    rule(r"'[^']*'?", class::STRING),
    rule(r"(?:^|[\s=\[])(\d+)\b", class::NUMBER),
    rule(r"\b(?:if|then|else|elif|fi|for|while|until|do|done|case|esac|in|select|break|continue|return)\b", class::KEYWORD_CONTROL),
    rule(
        r"\b(?:function|local|export|readonly|declare|typeset|unset|source|shift|trap|eval|exec|exit|set)\b",
        class::KEYWORD,
    ),
    // The `[[` / `]]` of a test.
    rule(r"\[\[|\]\]", class::KEYWORD),
];

static STATES: [State; 1] = [State { name: "code", rules: &CODE }];

pub fn shell() -> Language {
    Language::new("Shell", FileTypes { names: &[], extensions: &["sh", "bash", "zsh"] }, &STATES)
}

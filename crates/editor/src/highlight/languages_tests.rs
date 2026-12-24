//! Unit tests of the Rust and JSON data through the engine. Registered in `languages.rs`.

use crate::highlight::class;
use crate::highlight::test_support::{all_class, builtin, class_at, pieces, run};

/// Break: a multi-line construct coloured per line (a block comment or raw string closing at each line end, or
/// never closing). A bug.
#[test]
fn rust_carries_a_block_comment_over_lines() {
    let rust = builtin("Rust");
    let lines = ["/* a", "", "b", "c */ fn x()", "let y = 1;"];
    let out = run(&rust, &lines);
    let initial = rust.initial();
    assert_ne!(out[0].1, initial);
    assert_eq!(out[1].1, out[0].1, "a blank line keeps the open comment");
    assert_eq!(out[2].1, out[0].1);
    assert_eq!(out[3].1, initial);
    assert!(all_class(&out[0].0, 0..4, class::COMMENT));
    assert!(all_class(&out[2].0, 0..1, class::COMMENT));
    assert!(all_class(&out[3].0, 0..4, class::COMMENT), "`c */` is comment");
    assert_eq!(class_at(&out[3].0, 5), Some(class::KEYWORD), "`fn` after the comment");
    assert_eq!(class_at(&out[3].0, 6), Some(class::KEYWORD));
    assert_eq!(class_at(&out[4].0, 0), Some(class::KEYWORD), "back to code after the comment");
}

/// Break: a raw string coloured per line; the string never closing; its end not found. A bug.
#[test]
fn rust_carries_a_raw_string_over_two_lines() {
    let rust = builtin("Rust");
    let lines = ["let s = r#\"a", "b", "c\"#;", "let t = 1;"];
    let out = run(&rust, &lines);
    let initial = rust.initial();
    assert_ne!(out[0].1, initial);
    assert_eq!(out[1].1, out[0].1);
    assert_eq!(out[2].1, initial);
    assert!(all_class(&out[0].0, 8..12, class::STRING));
    assert!(all_class(&out[1].0, 0..1, class::STRING));
    assert!(all_class(&out[2].0, 0..3, class::STRING), "`c\"#` closes the string");
    assert_eq!(class_at(&out[2].0, 3), None, "`;` is not part of it");
    assert!(pieces("let t = 1;", &out[3].0).contains(&("1", class::NUMBER)));
}

/// Break: a keyword found inside a word, a raw identifier or a string (the keyword rule without word edges or tried
/// before the string rule). A bug.
#[test]
fn a_keyword_is_not_found_inside_a_word_or_a_string() {
    let rust = builtin("Rust");
    let lines = ["fnord", "r#fn", "\"fn\"", "x = \"a fn b\";"];
    let out = run(&rust, &lines);
    for (i, text) in lines.iter().enumerate() {
        let keywords: Vec<_> = pieces(text, &out[i].0).into_iter().filter(|(_, c)| c.starts_with("keyword")).collect();
        assert!(keywords.is_empty(), "{text}: {keywords:?}");
    }
    assert!(all_class(&out[2].0, 0..4, class::STRING));
    assert!(all_class(&out[3].0, 4..12, class::STRING));
}

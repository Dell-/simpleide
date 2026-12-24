//! Tests over the 21 samples and the file types. The expectation rows are in
//! `samples_table.rs`. Registered in `languages.rs`.

use std::sync::mpsc;
use std::time::Duration;

use super::samples_table::TABLE;
use crate::highlight::test_support::{Rng, builtin, pieces, run};
use crate::highlight::{Candidate, Span, languages, pick};

const SIXTEEN: [&str; 16] = [
    "keyword", "keyword.control", "type", "function", "string", "string.escape", "number", "constant", "comment",
    "property", "tag", "heading", "list", "inserted", "deleted", "regexp",
];

/// The spans of every line of `lines`, the states carried.
fn highlighted(name: &str, lines: &[&str]) -> Vec<Vec<Span>> {
    run(&builtin(name), lines).into_iter().map(|(spans, _)| spans).collect()
}

fn check_spans(label: &str, text: &str, spans: &[Span]) {
    let mut end = 0;
    for s in spans {
        assert!(s.range.start >= end, "{label}: overlap or disorder in {text:?}: {spans:?}");
        assert!(s.range.start < s.range.end, "{label}: empty span in {text:?}");
        assert!(s.range.end <= text.len(), "{label}: span past {text:?}");
        assert!(text.is_char_boundary(s.range.start) && text.is_char_boundary(s.range.end), "{label}: {text:?} {s:?}");
        assert!(SIXTEEN.contains(&s.class), "{label}: class {}", s.class);
        end = s.range.end;
    }
}

/// Runs `work` on a thread; a hang (an unbounded loop) is a failure after 60 s instead of a stuck run.
fn within_a_minute(work: impl FnOnce() + Send + 'static) {
    let (done, wait) = mpsc::channel();
    let handle = std::thread::spawn(move || {
        work();
        let _ = done.send(());
    });
    match wait.recv_timeout(Duration::from_secs(60)) {
        Ok(()) => handle.join().unwrap(),
        Err(mpsc::RecvTimeoutError::Disconnected) => handle.join().unwrap(), // a panic: show it
        Err(mpsc::RecvTimeoutError::Timeout) => panic!("no end after 60 s: an unbounded loop"),
    }
}

/// Break: a rule that colours the wrong word, the wrong class, a word it must leave plain, or a language
/// whose table colours nothing (the empty table). A bug. Every language is judged; the failure lists the
/// first rows that differ, language by language.
#[test]
fn every_sample_line_gets_exactly_its_spans() {
    let all = languages();
    let mut report = String::new();
    for sample in TABLE {
        let Some(language) = all.iter().find(|l| l.name == sample.name) else {
            report += &format!("{}: not in languages()\n", sample.name);
            continue;
        };
        let lines: Vec<_> = sample.rows.iter().map(|r| r.0).collect();
        let mut wrong = 0;
        for (i, ((spans, _), row)) in run(language, &lines).iter().zip(sample.rows).enumerate() {
            let got = pieces(row.0, spans);
            if got != row.1 {
                wrong += 1;
                if wrong <= 3 {
                    report += &format!("{} line {}: {:?}\n  want {:?}\n  got  {:?}\n", sample.name, i + 1, row.0, row.1, got);
                }
            }
        }
        if wrong > 3 {
            report += &format!("{}: {} lines differ in all\n", sample.name, wrong);
        }
    }
    assert!(report.is_empty(), "\n{report}");
}

/// Break: an extension given to the wrong language (the C and C++ headers swapped, `svg` not XML, `tsx` in
/// JavaScript), a name matched without case, an extension matched with case, a name taken for an extension
/// (`Makefile.am`), a guessed extension left claimed. A bug.
#[test]
fn pick_chooses_the_language_of_a_file_name() {
    let all = languages();
    let candidates: Vec<_> = all.iter().map(|l| Candidate { files: l.files, contributed: false }).collect();
    let cases: &[(&str, Option<&str>)] = &[
        ("main.rs", Some("Rust")), ("A.RS", Some("Rust")), ("Cargo.toml", Some("TOML")), ("a.json", Some("JSON")),
        ("README.md", Some("Markdown")), ("a.yml", Some("YAML")), ("a.yaml", Some("YAML")), ("a.sh", Some("Shell")),
        ("a.bash", Some("Shell")), ("a.zsh", Some("Shell")), ("a.py", Some("Python")), ("a.js", Some("JavaScript")),
        ("a.mjs", Some("JavaScript")), ("a.cjs", Some("JavaScript")), ("a.jsx", Some("JavaScript")),
        ("a.ts", Some("TypeScript")), ("x.tsx", Some("TypeScript")), ("a.html", Some("HTML")), ("a.htm", Some("HTML")),
        ("a.css", Some("CSS")), ("a.c", Some("C")), ("a.h", Some("C")), ("a.cpp", Some("C++")), ("a.cc", Some("C++")),
        ("a.cxx", Some("C++")), ("a.hpp", Some("C++")), ("a.hh", Some("C++")), ("a.xml", Some("XML")),
        ("a.svg", Some("XML")), ("A.SVG", Some("XML")), ("a.sql", Some("SQL")), ("a.ini", Some("INI")),
        ("a.cfg", Some("INI")), ("Dockerfile", Some("Dockerfile")), ("Makefile", Some("Makefile")),
        ("x.mk", Some("Makefile")), ("a.diff", Some("Diff")), ("a.patch", Some("Diff")), ("a.go", Some("Go")),
        ("a.java", Some("Java")), ("a.d.ts", Some("TypeScript")),
        ("notes.xyz", None), ("notes.txt", None), ("a.conf", None), ("Cargo.lock", None), ("a.json5", None),
        ("a.jsonc", None), ("a.mdx", None), ("a.vue", None), ("dockerfile", None), ("makefile", None),
        ("Makefile.am", None), ("Dockerfile.dev", None), ("noextension", None), ("rs", None), (".rs", None),
        ("a.rs.txt", None), ("a.cs", None), ("a.rb", None), ("a.php", None), ("a.lua", None), ("a.kt", None),
        ("a.swift", None), ("a.pl", None), ("a.r", None), ("a.scss", None), ("a.less", None), ("a.toml.bak", None),
        ("a.markdown", None), ("a.htmlx", None), ("a.sqlite", None), ("a.shx", None), ("a.zsh2", None), ("a.gox", None),
        ("a.cppm", None),
    ];
    for &(file, want) in cases {
        let got = pick(file, &candidates).map(|i| all[i].name);
        assert_eq!(got, want, "{file}");
    }
}

/// Break: a span cut inside a character (the samples and the pieces below hold é € 😀), spans overlapping or
/// descending, an empty span, a class outside the 16, in any of the 21 languages, over the sample rows with
/// the states carried and over seeded random lines of tokens of every language; and a language that colours nothing.
/// A bug.
#[test]
fn spans_of_every_language_are_valid_on_the_samples_and_on_random_lines() {
    within_a_minute(|| {
        let all = languages();
        assert_eq!(all.len(), 21, "the list is not complete: the rest is not tried");
        for sample in TABLE {
            let Some(language) = all.iter().find(|l| l.name == sample.name) else { continue };
            let lines: Vec<_> = sample.rows.iter().map(|r| r.0).collect();
            for (text, (spans, _)) in lines.iter().zip(run(language, &lines)) {
                check_spans(sample.name, text, &spans);
            }
        }
        let tokens = [
            "fn ", "let ", "def ", "if ", "return ", "SELECT ", "FROM ", "class ", "<", ">", "</", "/>", "<!--", "-->", "=", "[", "]",
            "{", "}", "(", ")", "\"", "'", "`", "\\", "\\n", "/*", "*/", "//", "#", "##", "---", "+++", "@@", "+", "-", "$", "${",
            "<<EOF", "```", "0x1f", "1.5e3", "true", "None", "null", "é", "€", "😀", "\"é€😀\"", "// é😀", " ", "\t", ":", ";", "%",
            "x", "Foo", "name", "\"\"\"", "r#\"", "[sec]", "key: ", "- ", "* ", "1. ", ".PHONY", "$(CC)", "FROM ", "RUN ",
        ];
        let mut rng = Rng(0x2545_f491_4f6c_dd1d);
        for language in &all {
            let mut state = language.initial();
            let mut coloured = 0;
            for _ in 0..300 {
                let mut text = String::new();
                for _ in 0..rng.below(14) {
                    text.push_str(tokens[rng.below(tokens.len())]);
                }
                let mut spans = Vec::new();
                state = language.line(&text, state, &mut spans);
                check_spans(language.name, &text, &spans);
                coloured += spans.len();
            }
            assert!(coloured > 20, "{}: only {coloured} spans over 300 lines: the rules colour nothing", language.name);
        }
    });
}

/// The hard cases (accepted: they may colour wrongly): the test names no colour, only
/// that nothing panics, nothing loops and the spans stay valid, line by line with the states carried. Break: a
/// panic or an unbounded loop on nested, unclosed or very long input (a state cycle without text, a catastrophic
/// expression). A bug.
#[test]
fn hard_cases_never_panic_or_loop_and_the_spans_stay_valid() {
    let cases: Vec<(&str, Vec<String>)> = vec![
        ("Rust", vec!["/* /* */ */ let x = 1;".into(), "/* open".into(), "let s = \"never closed".into(), "r##\"raw \"# still".into()]),
        ("Shell", vec!["cat <<EOF".into(), "echo \"$x\" 'a".into(), "EOF".into(), "echo $(( 1 + 2 )) `date`".into()]),
        ("Markdown", vec!["```rust".into(), "fn x() { // not markdown".into(), "```".into(), "`open code".into()]),
        ("HTML", vec!["<script>".into(), "let a = \"<\"; // </".into(), "</script>".into(), "<style>a { b: c }</style>".into(), "<a href=\"x".into()]),
        ("JavaScript", vec!["`a ${b + `c`} d`".into(), "x = a / b / c; y = /re/g / 2".into(), "'open".into(), "/* open".into()]),
        ("TypeScript", vec!["type A<T> = T extends `a${infer B}` ? B : never;".into(), "x = a / b / c".into()]),
        ("Python", vec!["f\"{a[\"b\"]} {c!r:>{w}}\"".into(), "x = \"\"\"open".into(), "still inside".into(), "\"\"\" + 1".into()]),
        ("Makefile", vec!["all: main".into(), "\t@echo $(CC) && \\".into(), "\tls; for i in 1 2; do echo $$i; done".into()]),
        ("SQL", vec!["SELECT $$ x $$; SELECT [a] FROM \"b\" /* open".into(), "still comment */ SELECT `c`".into()]),
        ("YAML", vec!["key: |".into(), "  text # not a comment".into(), "other: >-".into(), "  more".into(), "- {a: [1, 2], b: \"c".into()]),
        ("TOML", vec!["a = \"\"\"".into(), "text".into(), "\"\"\"".into(), "b = '''open".into()]),
        ("Go", vec!["x := `raw".into(), "string` + \"a\"".into()]),
        ("Java", vec!["String t = \"\"\"".into(), "  text block".into(), "  \"\"\";".into()]),
        ("XML", vec!["<![CDATA[ <a> ]]>".into(), "<?xml version=\"1.0\"?><!-- open".into(), "--> <a b=\"c".into()]),
        ("CSS", vec!["a { b: c; /* open".into(), "*/ d: \"e".into()]),
        ("C", vec!["#define X(a) a /* open".into(), "*/ int y = X(\"b\\".into(), "\");".into()]),
        ("C++", vec!["template <typename T> auto f() -> T { return R\"(raw".into(), ")\"; }".into()]),
        ("Dockerfile", vec!["RUN <<EOF".into(), "echo hi".into(), "EOF".into(), "ENV a=\"open".into()]),
        ("Diff", vec!["--- ".into(), "+++ ".into(), "@@".into(), "-".into(), "+".into()]),
        ("INI", vec!["[open".into(), "key = \"open".into(), "= value".into()]),
        ("JSON", vec!["{\"open".into(), "[1, 2".into(), "\"\\".into()]),
    ];
    within_a_minute(move || {
        for (name, lines) in &cases {
            let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
            for (text, spans) in lines.iter().zip(highlighted(name, &lines)) {
                check_spans(name, text, &spans);
            }
        }
        // Deep nesting and long runs of one token, just under the long-line limit, in every language.
        for language in languages() {
            for unit in ["/*", "(", "\"", "'", "<", "[", "`", "{", "\\", "é", "<!--", "#", "\"\"\""] {
                let text = unit.repeat(9_000 / unit.len());
                let mut spans: Vec<Span> = Vec::new();
                let mut state = language.initial();
                for _ in 0..2 {
                    spans.clear();
                    state = language.line(&text, state, &mut spans);
                    check_spans(language.name, &text, &spans);
                }
            }
        }
    });
}

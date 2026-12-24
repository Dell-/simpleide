//! Helpers of the highlight tests only (no production code uses them).

use super::{Language, LineState, Span, languages};

/// The built-in language called `name`.
pub fn builtin(name: &str) -> Language {
    languages().into_iter().find(|l| l.name == name).unwrap_or_else(|| panic!("no built-in language {name}"))
}

/// Highlights `lines` in order from the initial state; the spans of each line and the state it ends in.
pub fn run(language: &Language, lines: &[&str]) -> Vec<(Vec<Span>, LineState)> {
    let mut state = language.initial();
    let mut out = Vec::new();
    for text in lines {
        let mut spans = Vec::new();
        state = language.line(text, state, &mut spans);
        out.push((spans, state));
    }
    out
}

/// The class of byte `at` of a line, if a span covers it.
pub fn class_at(spans: &[Span], at: usize) -> Option<&'static str> {
    spans.iter().find(|s| s.range.contains(&at)).map(|s| s.class)
}

/// Every span as (its text, its class).
pub fn pieces<'a>(text: &'a str, spans: &[Span]) -> Vec<(&'a str, &'static str)> {
    spans.iter().map(|s| (&text[s.range.clone()], s.class)).collect()
}

/// True when every byte of `text[range]` has class `class`.
pub fn all_class(spans: &[Span], range: std::ops::Range<usize>, class: &str) -> bool {
    !range.is_empty() && range.into_iter().all(|b| class_at(spans, b) == Some(class))
}

/// A seeded xorshift generator: the tests are deterministic.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

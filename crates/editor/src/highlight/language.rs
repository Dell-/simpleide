//! A language as data: a name, its file types and states, each an ordered list of rules.
//! The rules of a state are compiled into one alternation at the first use of the language and kept by it (AR-7: no
//! global cache; the caller owns the `Language`).

use std::fmt;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use regex::{CaptureLocations, Regex};

use super::{LONG_LINE, LineHighlight, LineState, Span};

/// The file names and extensions a language is for. A name matches the whole file name exactly (`Makefile`); an
/// extension (without the dot, may hold dots: `d.ts`) matches the end of the file name after a dot, ignoring case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileTypes {
    pub names: &'static [&'static str],
    pub extensions: &'static [&'static str],
}

/// One rule of a state: a regular expression (the `regex` syntax) tried at the current position; at equal position
/// an earlier rule of the state beats a later one. A match is coloured with `class` (`None`: consumed, not coloured)
/// and moves the line to state number `next` (an index into the language's states) when it is `Some`. When the
/// expression has a capturing group, only its first group is coloured and the rest of the match is consumed plain
/// (the way to look ahead: `([a-z_]+)\s*\(` colours the name of a call, not the bracket). An empty match colours
/// nothing and consumes no text.
#[derive(Clone, Copy, Debug)]
pub struct Rule {
    pub pattern: &'static str,
    pub class: Option<&'static str>,
    pub next: Option<usize>,
}

/// A state of a language: `LineState(n)` is state number `n`; the state at index 0 is the initial one.
#[derive(Clone, Copy, Debug)]
pub struct State {
    pub name: &'static str,
    pub rules: &'static [Rule],
}

/// A rule whose expression does not compile: the construction error of a language (never a panic).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageError {
    /// The language's name.
    pub language: String,
    /// The index of the state in the language's states.
    pub state: usize,
    /// The index of the rule in the state's rules.
    pub rule: usize,
    pub pattern: String,
    pub message: String,
}

impl fmt::Display for LanguageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "language {}: state {} rule {} ({}): {}", self.language, self.state, self.rule, self.pattern, self.message)
    }
}

impl std::error::Error for LanguageError {}

/// The rules of one state, compiled into one alternation.
struct Compiled {
    alternation: Regex,
    /// Per rule: the group of its wrapper in `alternation`, and whether the rule has a group of its own (the next one).
    rules: Vec<(usize, bool)>,
}

/// A language. Built cheaply by `new`; compiled at the first `prepare` or `line`.
pub struct Language {
    pub name: &'static str,
    pub files: FileTypes,
    states: &'static [State],
    compiled: OnceLock<Result<Vec<Compiled>, LanguageError>>,
    compilations: AtomicUsize,
}

impl Language {
    pub const fn new(name: &'static str, files: FileTypes, states: &'static [State]) -> Language {
        Language { name, files, states, compiled: OnceLock::new(), compilations: AtomicUsize::new(0) }
    }

    /// Compiles the language if it is not compiled yet; a later call returns the first result without compiling
    /// again. A bad expression is an `Err` naming the language, the state and the rule.
    pub fn prepare(&self) -> Result<(), LanguageError> {
        self.compiled().as_ref().map(|_| ()).map_err(Clone::clone)
    }

    /// How many times this language was compiled: 0 before its first use, then 1 for good (also when the compile
    /// failed).
    pub fn compilations(&self) -> usize {
        self.compilations.load(Ordering::Relaxed)
    }

    /// The state of the first line.
    pub fn initial(&self) -> LineState {
        LineState(0)
    }

    /// Colours one line (no line break in `text`) that starts in `state`: appends its spans to `spans` (ascending,
    /// not overlapping, on character boundaries; touching spans of one class are joined) and returns the state the
    /// next line starts in. A line over `LONG_LINE` bytes gets no span and returns `state`. A language that does not
    /// compile colours nothing and returns `state`.
    pub fn line(&self, text: &str, state: LineState, spans: &mut Vec<Span>) -> LineState {
        let Ok(states) = self.compiled() else { return state };
        if text.len() > LONG_LINE {
            return state;
        }
        let mut current = usize::from(state.0);
        let mut position = 0;
        // An empty match that changes no state consumes a character; a cycle of state changes without text is cut
        // after as many steps as there are states.
        let mut stalls = 0;
        let mut locations: Option<(usize, CaptureLocations)> = None;
        while position <= text.len() {
            let Some(compiled) = states.get(current) else { break };
            let locations = match &mut locations {
                Some((of, l)) if *of == current => l,
                slot => &mut slot.insert((current, compiled.alternation.capture_locations())).1,
            };
            let Some(found) = compiled.alternation.captures_read_at(locations, text, position) else { break };
            let Some(index) = compiled.rules.iter().position(|&(group, _)| locations.get(group).is_some()) else { break };
            let (group, has_own) = compiled.rules[index];
            let rule = &self.states[current].rules[index];
            let coloured = if has_own { locations.get(group + 1) } else { Some((found.start(), found.end())) };
            if let (Some(class), Some((start, end))) = (rule.class, coloured) {
                push(spans, start, end, class);
            }
            let moved = rule.next.is_some_and(|next| next != current);
            if let Some(next) = rule.next {
                current = next;
            }
            if found.end() > position {
                position = found.end();
                stalls = 0;
                continue;
            }
            if moved && stalls < self.states.len() {
                stalls += 1;
                continue;
            }
            let Some(skipped) = text[position..].chars().next() else { break };
            position += skipped.len_utf8();
            stalls = 0;
        }
        LineState(current as u16)
    }

    fn compiled(&self) -> &Result<Vec<Compiled>, LanguageError> {
        self.compiled.get_or_init(|| {
            self.compilations.fetch_add(1, Ordering::Relaxed);
            self.states.iter().enumerate().map(|(state, s)| self.compile_state(state, s)).collect()
        })
    }

    fn compile_state(&self, state: usize, definition: &State) -> Result<Compiled, LanguageError> {
        let fail = |rule: usize, e: regex::Error| LanguageError {
            language: self.name.to_string(),
            state,
            rule,
            pattern: definition.rules[rule].pattern.to_string(),
            message: e.to_string(),
        };
        let mut rules = Vec::with_capacity(definition.rules.len());
        let mut source = String::new();
        let mut group = 1;
        for (index, rule) in definition.rules.iter().enumerate() {
            let own = Regex::new(rule.pattern).map_err(|e| fail(index, e))?.captures_len() - 1;
            if index > 0 {
                source.push('|');
            }
            source.push_str(&format!("({})", rule.pattern));
            rules.push((group, own > 0));
            group += 1 + own;
        }
        // An empty state (no rules) compiles to an expression that never matches.
        if rules.is_empty() {
            source.push_str("[^\\s\\S]");
        }
        let alternation = Regex::new(&source).map_err(|e| fail(0, e))?;
        Ok(Compiled { alternation, rules })
    }
}

impl LineHighlight for &Language {
    fn initial(&self) -> LineState {
        Language::initial(self)
    }

    fn line(&self, text: &str, state: LineState, spans: &mut Vec<Span>) -> LineState {
        Language::line(self, text, state, spans)
    }
}

impl LineHighlight for Language {
    fn initial(&self) -> LineState {
        Language::initial(self)
    }

    fn line(&self, text: &str, state: LineState, spans: &mut Vec<Span>) -> LineState {
        Language::line(self, text, state, spans)
    }
}

/// Appends a span, joining it to the previous one when they touch and share a class.
fn push(spans: &mut Vec<Span>, start: usize, end: usize, class: &'static str) {
    if start == end {
        return;
    }
    match spans.last_mut() {
        Some(last) if last.range.end == start && last.class == class => last.range.end = end,
        _ => spans.push(Span { range: start..end, class }),
    }
}

#[cfg(test)]
#[path = "language_tests.rs"]
mod language_tests;

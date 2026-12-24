//! The rule highlighter's engine: languages as data (`Language`), the line contract (`initial`, `line`),
//! the state checkpoints that bound the work to what is painted (`Checkpoints`) and the choice of a language for a
//! file (`pick`). Std and `regex` only: no GPUI, no grammar (AR-3, AR-23).

use std::ops::Range;

pub mod checkpoints;
pub mod language;
pub mod languages;
pub mod pick;

pub use checkpoints::{Checkpoints, Start};
pub use language::{FileTypes, Language, LanguageError, Rule, State};
pub use languages::languages;
pub use pick::{Candidate, of_fence, pick};

/// A checkpoint is kept for the start of every 64th line (line 0, 64, 128, ...).
pub const CHECKPOINT_STEP: usize = 64;
/// A painted line is scanned from a checkpoint at most this many lines above it.
pub const SCAN_BOUND: usize = 2_000;
/// Farther than `SCAN_BOUND` from the exact chain, the scan starts this many lines above the painted line, in the
/// language's initial state.
pub const FAR_START: usize = 200;
/// A line longer than this many bytes stays plain and passes its state on (the kit's limit, `element.rs:119`).
pub const LONG_LINE: usize = 10_000;

/// What a language remembers between lines (in a block comment, in a multi-line string): a small number the language
/// gives meaning to. `LineState(0)` is the initial state of every language.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LineState(pub u16);

/// A coloured part of a line. `range` is in bytes of the line, on character boundaries; `class` is one of `class::*`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub class: &'static str,
}

/// Colours a text one line at a time: what `Checkpoints` and the large view's painter need of a highlighter. `Language`
/// is one; the Editor component puts a contributed one behind it.
pub trait LineHighlight {
    /// The state of the first line.
    fn initial(&self) -> LineState;

    /// Appends the spans of one line (no line break in `text`) that starts in `state`, ascending, not overlapping and on
    /// character boundaries, and returns the state the next line starts in.
    fn line(&self, text: &str, state: LineState, spans: &mut Vec<Span>) -> LineState;
}

/// The 16 class names. A language may use no other class name.
pub mod class {
    pub const KEYWORD: &str = "keyword";
    pub const KEYWORD_CONTROL: &str = "keyword.control";
    pub const TYPE: &str = "type";
    pub const FUNCTION: &str = "function";
    pub const STRING: &str = "string";
    pub const STRING_ESCAPE: &str = "string.escape";
    pub const NUMBER: &str = "number";
    pub const CONSTANT: &str = "constant";
    pub const COMMENT: &str = "comment";
    pub const PROPERTY: &str = "property";
    pub const TAG: &str = "tag";
    pub const HEADING: &str = "heading";
    pub const LIST: &str = "list";
    pub const INSERTED: &str = "inserted";
    pub const DELETED: &str = "deleted";
    pub const REGEXP: &str = "regexp";
}

#[cfg(test)]
mod test_support;

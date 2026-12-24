//! The point of the highlighting of a file type: one line at a time, plain Rust.

use std::ops::Range;

use contract::{Point, PointId};

/// The file names and extensions a highlighter is for. A name matches the whole file name exactly (`Makefile`); an
/// extension (without the dot, may hold dots: `d.ts`) matches the end of the file name after a dot, ignoring case.
#[derive(Clone, Copy, Debug)]
pub struct FileTypes {
    pub names: &'static [&'static str],
    pub extensions: &'static [&'static str],
}

/// A contribution to the point, and the point itself. For a file both match, it replaces the Editor's built-in
/// language; among contributions the more specific file type wins, then the lower component id.
#[derive(Clone, Copy)]
pub struct Highlighter {
    pub name: &'static str,
    pub files: FileTypes,
    /// Makes one highlighter for one text; it is called on the UI thread, on a large file's thread and, for Compare, on
    /// a background thread.
    pub make: fn() -> Box<dyn LineHighlight>,
}

impl Point for Highlighter {
    const ID: PointId = PointId { host: "editor", name: "highlighter" };
    type Contribution = Highlighter;
}

/// What a highlighter remembers between lines (in a block comment, in a multi-line string): a small number it gives
/// meaning to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineState(pub u16);

/// A coloured part of a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    /// In bytes of the line, on character boundaries.
    pub range: Range<usize>,
    /// One of `class::*`; an unknown class is plain.
    pub class: &'static str,
}

/// Colours a text one line at a time. A tab asks only for the lines on screen, started a bounded number of lines above
/// them, so the same line may be asked for again. Compare asks for all lines of each changed block, each side by itself
/// and from `initial`.
pub trait LineHighlight {
    /// The state of the first line.
    fn initial(&self) -> LineState;

    /// Appends the spans of one line (no line break in `text`) that starts in `state`, ascending and not overlapping,
    /// and returns the state the next line starts in. A span that breaks this is left out. A line over 10,000 bytes is
    /// not asked for.
    fn line(&self, text: &str, state: LineState, spans: &mut Vec<Span>) -> LineState;
}

/// The 16 classes the Editor has a colour for.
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

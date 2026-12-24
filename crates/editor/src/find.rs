//! What a match is, for both text views: the one definition, without GPUI and without a type of the engine
//! in its interface. Every offset is a byte of the text that was given. The calls block; the caller runs them off the
//! UI thread.

use std::mem;
use std::ops::Range;
use std::sync::Arc;

use regex::{Regex, RegexBuilder};

mod replacement;

/// A line up to this many bytes is searched whole; a longer one in pieces of it.
pub const PIECE: usize = 1 << 20;
/// The bytes that two pieces of a long line share.
pub const OVERLAP: usize = 64 * 1024;
/// The size limit of a compiled query.
const COMPILED_LIMIT: usize = 10 << 20;
/// The characters of a literal at most; every selection that is put into the find field has no more.
const LITERAL_CHARS: usize = 4096;
/// The cache of the engine's lazy DFA, a ceiling and not an allocation. With the engine's own 2 MB a long literal,
/// escaped into an expression too, gets no DFA, and the search of a run of one letter takes its length times the text's.
const DFA_LIMIT: usize = 32 << 20;

/// What the find bar asks for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    pub text: String,
    pub match_case: bool,
    pub whole_word: bool,
    /// The text is a regular expression, not a literal.
    pub expression: bool,
}

/// Why a query cannot be searched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryError {
    /// The expression does not compile; the reason is one line.
    Invalid(String),
    TooLarge,
}

/// Where the text of a search starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    /// At a line's start.
    Line,
    /// Inside a line, after this character.
    After(char),
}

/// The sizes of the pieces of a long line; the default is [`PIECE`] and [`OVERLAP`], tests set smaller ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pieces {
    pub piece: usize,
    pub overlap: usize,
}

impl Default for Pieces {
    fn default() -> Pieces {
        Pieces { piece: PIECE, overlap: OVERLAP }
    }
}

/// A compiled query: compiled once, shared by cloning. Its searches share the engine and its caches.
#[derive(Debug, Clone)]
pub struct Matcher {
    /// None: the query is empty and matches nothing.
    regex: Option<Arc<Regex>>,
    expression: bool,
    names_line_end: bool,
    /// The bytes a literal's match can have at most; pieces overlap by at least that, so none is cut.
    longest_literal: usize,
}

impl Matcher {
    /// Compiles the query; up to some tens of milliseconds.
    pub fn new(query: &Query) -> Result<Matcher, QueryError> {
        let chars = if query.expression { 0 } else { query.text.chars().count() };
        if chars > LITERAL_CHARS {
            return Err(QueryError::TooLarge);
        }
        let regex = if query.text.is_empty() { None } else { Some(Arc::new(compile(query)?)) };
        Ok(Matcher {
            regex,
            expression: query.expression,
            names_line_end: query.expression && holds_line_end_escape(&query.text),
            longest_literal: 4 * chars,
        })
    }

    /// The expression toggle is on and the text holds the escape of a line end.
    pub fn names_line_end(&self) -> bool {
        self.names_line_end
    }

    /// A search of a text given in parts.
    pub fn search(&self, start: Start) -> Search {
        self.search_in_pieces(start, Pieces::default())
    }

    /// [`Matcher::search`] with other sizes of the pieces. `overlap`, which a literal widens to four bytes for each of
    /// its characters, must be at least 8 bytes less than `piece`, or the search of a long line does not move on.
    pub fn search_in_pieces(&self, start: Start, pieces: Pieces) -> Search {
        let line = match start {
            Start::Line => String::new(),
            Start::After(before) => before.to_string(),
        };
        Search {
            regex: self.regex.clone(),
            piece: pieces.piece,
            overlap: pieces.overlap.max(self.longest_literal),
            from: line.len(),
            line,
            at: 0,
            skip: 0,
            tail: None,
            rest: String::new(),
            cut: false,
            paused: false,
        }
    }

    /// The matches of a line already at hand, as [`Matcher::search`] from a line's start finds them. False: "go on?"
    /// was answered with no.
    pub fn line(&self, line: &str, mut found: impl FnMut(Range<usize>), mut go_on: impl FnMut() -> bool) -> bool {
        let mut search = self.search(Start::Line);
        search.feed(line, &mut found, &mut go_on) && search.end(found, go_on)
    }
}

fn compile(query: &Query) -> Result<Regex, QueryError> {
    let build = |pattern: &str| {
        RegexBuilder::new(pattern)
            .case_insensitive(!query.match_case)
            .size_limit(COMPILED_LIMIT)
            .dfa_size_limit(DFA_LIMIT)
            .build()
            .map_err(query_error)
    };
    let body = if query.expression { query.text.clone() } else { regex::escape(&query.text) };
    if !query.whole_word {
        return build(&body);
    }
    // Alone first: the wrap must not turn a broken expression, as `a)|(b`, into a valid one.
    build(&body)?;
    let whole_word = |body: &str| build(&format!(r"\b{{start-half}}(?:{body})\b{{end-half}}"));
    // A comment of the `(?x)` mode takes the closing bracket with it; a line break ends the comment.
    whole_word(&body).or_else(|_| whole_word(&format!("{body}\n")))
}

fn query_error(error: regex::Error) -> QueryError {
    if let regex::Error::CompiledTooBig(_) = error {
        return QueryError::TooLarge;
    }
    let report = error.to_string();
    let reason = report.lines().last().unwrap_or_default();
    QueryError::Invalid(reason.strip_prefix("error: ").unwrap_or(reason).to_owned())
}

fn holds_line_end_escape(expression: &str) -> bool {
    let mut chars = expression.chars();
    while let Some(c) = chars.next() {
        if c == '\\' && matches!(chars.next(), Some('n' | 'r')) {
            return true;
        }
    }
    false
}

/// A search of a text that is fed in order, in parts cut anywhere between two characters, and then ended. A text has
/// one end: nothing is fed after it.
///
/// `found` gets each match as a byte range counted from the first part, in order. `go_on` is asked after every call of
/// the engine, whatever it gave. After it answers no the search is paused: the call gives false, and so do `feed` and
/// `end`, which take and tell nothing, until [`Search::resume`]. To stop a search is to drop it.
#[derive(Debug)]
pub struct Search {
    regex: Option<Arc<Regex>>,
    piece: usize,
    overlap: usize,
    /// What is kept of the current line: from `from` on still to search, before it the character that `^` and whole
    /// word look back at.
    line: String,
    from: usize,
    /// Where the next call of the engine looks, counted from `from`.
    skip: usize,
    /// Some: the line is complete, and the text's next one starts this many bytes after it.
    tail: Option<usize>,
    /// What a pause left of the fed part after the current line.
    rest: String,
    /// The offset of `line[from]` in the whole text.
    at: usize,
    cut: bool,
    paused: bool,
}

/// How far a segment of a part takes the current line.
#[derive(Clone, Copy)]
enum Till {
    MoreMayCome,
    LineEnd,
    TextEnd,
}

impl Search {
    /// Searches the next part. False: paused, now or before; a part given while paused is not taken.
    pub fn feed(&mut self, part: &str, mut found: impl FnMut(Range<usize>), mut go_on: impl FnMut() -> bool) -> bool {
        if self.paused {
            return false;
        }
        let mut taken = 0;
        for segment in part.split_inclusive('\n') {
            if self.paused {
                break;
            }
            taken += segment.len();
            match segment.strip_suffix('\n') {
                Some(rest) => self.take(rest, Till::LineEnd, &mut found, &mut go_on),
                None => self.take(segment, Till::MoreMayCome, &mut found, &mut go_on),
            }
        }
        if self.paused {
            self.rest.push_str(&part[taken..]);
        }
        !self.paused
    }

    /// The text has no more parts.
    pub fn end(&mut self, mut found: impl FnMut(Range<usize>), mut go_on: impl FnMut() -> bool) -> bool {
        if !self.paused {
            self.take("", Till::TextEnd, &mut found, &mut go_on);
        }
        !self.paused
    }

    /// Goes on where a pause left off, with what was fed or ended and not yet searched. False: paused again.
    pub fn resume(&mut self, mut found: impl FnMut(Range<usize>), mut go_on: impl FnMut() -> bool) -> bool {
        self.paused = false;
        let line = mem::take(&mut self.line);
        let length = line.len();
        self.search_line(line, "", length, &mut found, &mut go_on);
        if self.paused {
            return false;
        }
        let rest = mem::take(&mut self.rest);
        self.feed(&rest, found, go_on)
    }

    /// A match found in a piece of a long line has reached that piece's end while the line went on.
    pub fn cut(&self) -> bool {
        self.cut
    }

    /// Takes the next bytes of the current line and searches what can be searched.
    fn take(
        &mut self,
        segment: &str,
        till: Till,
        found: &mut impl FnMut(Range<usize>),
        go_on: &mut impl FnMut() -> bool,
    ) {
        if self.regex.is_none() {
            self.at += segment.len() + usize::from(matches!(till, Till::LineEnd));
            return;
        }
        let mut kept = mem::take(&mut self.line);
        if !kept.is_empty() {
            kept.push_str(segment);
        }
        let text = if kept.is_empty() { segment } else { &kept };
        let mut length = text.len();
        self.tail = match till {
            Till::MoreMayCome => None,
            // A `\r` at the very end of the text is a character of the last line, not half of a line end.
            Till::TextEnd => Some(0),
            Till::LineEnd => {
                length -= usize::from(text[self.from..].ends_with('\r'));
                Some(text.len() - length + 1)
            }
        };
        self.search_line(kept, segment, length, found, go_on);
    }

    /// Searches the first `length` bytes of the current line, which lies in `kept` or, while nothing is kept, where it
    /// arrived, in `segment`; then keeps what is left of it.
    fn search_line(
        &mut self,
        mut kept: String,
        segment: &str,
        length: usize,
        found: &mut impl FnMut(Range<usize>),
        go_on: &mut impl FnMut() -> bool,
    ) {
        let text = if kept.is_empty() { segment } else { &kept };
        if self.scan(&text[..length], found, go_on) {
            kept.clear();
        } else {
            let head = char_before(&text[..length], self.from);
            if kept.is_empty() {
                kept.push_str(&segment[head..length]);
            } else {
                kept.truncate(length);
                kept.drain(..head);
            }
            self.from -= head;
        }
        self.line = kept;
    }

    /// Searches `text` from `from`: to its end when the line is complete, else piece by piece while more than a piece is
    /// left. True: the line is done with.
    fn scan(&mut self, text: &str, found: &mut impl FnMut(Range<usize>), go_on: &mut impl FnMut() -> bool) -> bool {
        let Some(regex) = &self.regex else { return false };
        // A `\r` at the end of an unfinished line may be half of its line end, not yet a part of it.
        let length = match self.tail {
            Some(_) => text.len(),
            None => text.strip_suffix('\r').unwrap_or(text).len(),
        };
        loop {
            let from = self.from;
            let last = length.saturating_sub(from) <= self.piece;
            if last && self.tail.is_none() {
                return false;
            }
            // Of a piece the line goes on after, the engine sees one character more, so that `$` and whole word do
            // not take the piece's end for the line's; a match that starts in the overlap is the next piece's.
            let (end, seen, next) = if last {
                (text.len(), text.len(), text.len())
            } else {
                let end = text.floor_char_boundary(from + self.piece);
                let seen = end + text[end..].chars().next().map_or(0, char::len_utf8);
                (end, seen, text.floor_char_boundary(end - self.overlap))
            };
            let head = char_before(text, from);
            let haystack = &text[head..seen];
            loop {
                let mut position = from + self.skip - head;
                let hit = regex.find_at(haystack, position).filter(|hit| last || hit.start() < next - head);
                if let Some(hit) = &hit {
                    if hit.is_empty() {
                        position = hit.start() + haystack[hit.start()..].chars().next().map_or(1, char::len_utf8);
                    } else {
                        self.cut |= !last && hit.end() >= end - head;
                        position = hit.end().min(end - head);
                        let offset = |index: usize| self.at + head + index - from;
                        found(offset(hit.start())..offset(position));
                    }
                }
                // The search moves on before "go on?" is asked, so that a resumed one repeats no call.
                let window_done = hit.is_none() || position > haystack.len();
                if !window_done {
                    self.skip = head + position - from;
                } else if last {
                    self.at += text.len() - from + self.tail.take().unwrap_or(0);
                    self.from = 0;
                    self.skip = 0;
                } else {
                    let reached = next.max(head + position);
                    self.at += reached - from;
                    self.from = reached;
                    self.skip = 0;
                }
                self.paused = !go_on();
                if window_done && last {
                    return true;
                }
                if self.paused {
                    return false;
                }
                if window_done {
                    break;
                }
            }
        }
    }
}

/// Where the character that ends at `index` starts; 0 at the text's start.
fn char_before(text: &str, index: usize) -> usize {
    text[..index].char_indices().next_back().map_or(0, |(start, _)| start)
}

/// `text` as an expression that finds exactly it.
pub fn escape(text: &str) -> String {
    regex::escape(text)
}

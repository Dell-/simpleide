//! The waiting slot for the ends a selection reaches to: of a word, of a line, or some rows away.

use std::io;
use std::sync::LazyLock;

use regex::Regex;

use super::{TextEnd, Worker, kind_of, start_of};
use crate::large::{Place, ROW_CHARS, Row};

/// What the ends are asked of, around a given end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// The word, run of spaces or single other character there: its start and end.
    Word,
    /// The line: its start and the end of its text.
    Line,
    /// The start of the line, twice.
    LineStart,
    /// The end of the line's text, twice.
    LineEnd,
    /// The place as far into the row so many rows on (negative: back), twice; the start or end of the file when there
    /// is no such row.
    Rows(i64),
}

/// Takes the two ends asked for, on the thread.
pub type Answer = Box<dyn FnOnce(TextEnd, TextEnd) + Send>;

/// The most characters a word goes to either side, as in a text tab.
const WORD_SIDE: usize = 128;

pub(super) struct Reaching {
    from: TextEnd,
    what: Reach,
    answer: Answer,
    walk: Walk,
}

impl Reaching {
    pub(super) fn new(from: TextEnd, what: Reach, answer: Answer) -> Reaching {
        Reaching { from, what, answer, walk: Walk::Asked }
    }
}

/// A line's ends may lie many blocks away and are walked to in turns of about one.
#[derive(Clone, Copy)]
enum Walk {
    Asked,
    /// Looking for the line's start before byte `before`; `row` is where the end will be looked for from.
    Back { row: Place, before: u64 },
    /// Going on to the line's last row; `start` is the line's start when it is asked for too.
    On { row: Place, start: Option<TextEnd> },
}

enum Step {
    Walking(Walk),
    Found(TextEnd, TextEnd),
}

impl Worker {
    /// Takes the waiting `Reach` a step further. True when it did something.
    pub(super) fn answer_reach(&mut self) -> bool {
        let Some(mut reaching) = self.reach.take() else { return false };
        match self.reach_step(&reaching) {
            Ok(Step::Walking(walk)) => {
                reaching.walk = walk;
                self.reach = Some(reaching);
            }
            Ok(Step::Found(start, end)) => (reaching.answer)(start, end),
            // Rows that cannot be read say so themselves.
            Err(_) => {}
        }
        true
    }

    fn reach_step(&mut self, reaching: &Reaching) -> io::Result<Step> {
        match reaching.walk {
            Walk::Asked => self.reach_from(reaching.from, reaching.what),
            Walk::Back { row, before } => match self.reader.line_start_step(before)? {
                (start, true) => Ok(line_started(reaching.what, start, row)),
                (before, false) => Ok(Step::Walking(Walk::Back { row, before })),
            },
            Walk::On { row, start } => {
                let (row, left) = self.reader.walk_line(row, u64::MAX, self.setup.block as u64)?;
                if left > 0 {
                    return Ok(Step::Walking(Walk::On { row, start }));
                }
                let end = end_of(row, self.row_at(row)?.text.chars().count());
                Ok(Step::Found(start.unwrap_or(end), end))
            }
        }
    }

    fn reach_from(&mut self, from: TextEnd, what: Reach) -> io::Result<Step> {
        let (row, chars) = self.row_and_chars(from)?;
        Ok(match what {
            Reach::Word => {
                let (start, end) = self.word(row, chars)?;
                Step::Found(start, end)
            }
            Reach::Line | Reach::LineStart if row.continuation => Step::Walking(Walk::Back { row, before: row.byte }),
            Reach::Line | Reach::LineStart => line_started(what, row.byte, row),
            Reach::LineEnd => Step::Walking(Walk::On { row, start: None }),
            Reach::Rows(rows) => {
                let end = self.rows_away(row, chars, rows)?;
                Step::Found(end, end)
            }
        })
    }

    /// The row and the characters into it of an end. A byte end is the start of the file or its end.
    fn row_and_chars(&mut self, end: TextEnd) -> io::Result<(Place, usize)> {
        match end {
            TextEnd::Chars { row, chars } => Ok((row, chars)),
            TextEnd::Byte(_) => {
                let byte = self.byte_of(end)?;
                let rows = self.reader.rows_from_byte(&self.index, byte, 1).map_err(kind_of)?;
                let row = start_of(rows.first(), byte);
                Ok((row, self.text_before(row, byte)?.len()))
            }
        }
    }

    fn row_at(&mut self, at: Place) -> io::Result<Row> {
        Ok(self.reader.read_row_to(at, ROW_CHARS)?.0)
    }

    /// The characters of the row at `at` that lie before byte `byte`: a row found going back can go on over the start of
    /// the one it was counted from.
    fn text_before(&mut self, at: Place, byte: u64) -> io::Result<Vec<char>> {
        let (mut pos, mut count) = (at.byte, 0);
        while count < ROW_CHARS
            && pos < byte
            && let Some((_, size)) = self.reader.char_at(pos, byte)?
        {
            (pos, count) = (pos + size as u64, count + 1);
        }
        Ok(self.row_at(at)?.text.chars().take(count).collect())
    }

    fn rows_away(&mut self, row: Place, chars: usize, rows: i64) -> io::Result<TextEnd> {
        let to = if rows < 0 {
            self.reader.row_back(row, rows.unsigned_abs())?
        } else {
            self.reader.row_forward(row, rows.unsigned_abs())?
        };
        let count = if rows < 0 {
            self.text_before(to, row.byte)?.len()
        } else {
            self.row_at(to)?.text.chars().count()
        };
        let chars = if to != row {
            chars.min(count)
        } else if rows < 0 {
            0
        } else {
            count
        };
        Ok(end_of(to, chars))
    }

    /// The word around `chars` of the row, which may go on into the rows a long line is cut into beside it.
    fn word(&mut self, row: Place, chars: usize) -> io::Result<(TextEnd, TextEnd)> {
        let (here, next) = self.reader.read_row_to(row, ROW_CHARS)?;
        let text: Vec<char> = here.text.chars().collect();
        // Past the last character the word that ends there is meant.
        let at = chars.min(text.len().saturating_sub(1));
        let Some(&under) = text.get(at) else { return Ok((end_of(row, 0), end_of(row, 0))) };
        let kind = Kind::of(under);
        let joins = |other: &char| kind != Kind::Other && Kind::of(*other) == kind;

        let before = text[..at].iter().rev().take(WORD_SIDE).take_while(|c| joins(c)).count();
        let mut start = end_of(row, at - before);
        if before == at && row.continuation && before < WORD_SIDE {
            let previous = self.reader.row_back(row, 1)?;
            let above = self.text_before(previous, row.byte)?;
            let more = above.iter().rev().take(WORD_SIDE - before).take_while(|c| joins(c)).count();
            if more > 0 {
                start = end_of(previous, above.len() - more);
            }
        }

        let after = text[at + 1..].iter().take(WORD_SIDE).take_while(|c| joins(c)).count();
        let mut end = end_of(row, at + 1 + after);
        if at + 1 + after == text.len()
            && after < WORD_SIDE
            && let Some(cut) = next.filter(|next| next.continuation)
        {
            let below = self.row_at(cut)?.text;
            let more = below.chars().take(WORD_SIDE - after).take_while(|c| joins(c)).count();
            if more > 0 {
                end = end_of(cut, more);
            }
        }
        Ok((start, end))
    }
}

fn end_of(row: Place, chars: usize) -> TextEnd {
    TextEnd::Chars { row, chars }
}

/// The line starts at byte `start`: the answer, or the walk to its end from `row`.
fn line_started(what: Reach, start: u64, row: Place) -> Step {
    let start = end_of(Place { byte: start, continuation: false }, 0);
    match what {
        Reach::LineStart => Step::Found(start, start),
        _ => Step::Walking(Walk::On { row, start: Some(start) }),
    }
}

/// What a double click takes together, by the rule of the kit's text tab, which it does not expose: gpui-kit 9cadd88,
/// `crates/base/src/text_boundary.rs`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word,
    Space,
    Other,
}

impl Kind {
    fn of(c: char) -> Kind {
        match c {
            c if joins_words(c) => Kind::Word,
            '\r' | '\n' => Kind::Other,
            c if c.is_whitespace() => Kind::Space,
            _ => Kind::Other,
        }
    }
}

/// The non-spacing and enclosing marks, which the kit finds by their bidirectional class.
static MARKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{Mn}\p{Me}]").expect("a valid pattern"));

/// Scripts are listed one by one, so that runs of ideographs, with no spaces to break on, are not joined.
fn joins_words(c: char) -> bool {
    match c {
        '_' => true,
        c if c.is_ascii() => c.is_ascii_alphanumeric(),
        // Hangul jamo, compatibility jamo and syllables.
        '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}' | '\u{AC00}'..='\u{D7A3}' => true,
        // Devanagari's spacing vowel signs.
        '\u{0903}' | '\u{093B}' | '\u{093E}'..='\u{0940}' | '\u{0949}'..='\u{094C}' | '\u{094E}'..='\u{094F}' => true,
        // The letters and marks of these blocks; their signs break words.
        '\u{00C0}'..='\u{024F}' | '\u{0300}'..='\u{036F}' // Latin, combining marks
        | '\u{0370}'..='\u{03FF}' | '\u{1F00}'..='\u{1FFF}' // Greek
        | '\u{0400}'..='\u{04FF}' | '\u{1E00}'..='\u{1EFF}' // Cyrillic, Latin additional
        | '\u{0590}'..='\u{06FF}' | '\u{0750}'..='\u{077F}' | '\u{0870}'..='\u{08FF}' // Hebrew, Arabic
        | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}' | '\u{10EC0}'..='\u{10EFF}' // their presentation forms
        | '\u{0900}'..='\u{097F}' // Devanagari
            => c.is_alphanumeric() || MARKS.is_match(c.encode_utf8(&mut [0; 4])),
        _ => false,
    }
}

//! The kept output of a session, shown by a new window before its loop runs.

use std::io::{self, Read};
use std::time::{Duration, Instant};

use alacritty_terminal::vte::ansi::{Processor, Timeout};

use crate::deadline::Until;
use crate::escape::Scanner;
use crate::os::Stream;
use crate::protocol::Part;
use crate::screen::Screen;
use crate::values::Size;

const PIECE: usize = 64 * 1024;

/// The most bytes handled between two looks at the deadline: nine bytes can ask for 65 535 characters.
const SLICE: usize = 256;

/// The most bytes held back for the loop: a longer unfinished sequence is no real program's.
const HELD_LIMIT: usize = 1024 * 1024;

/// Never lets the parser wait for the end of a synchronized update: nothing is painted during a replay, and what it
/// collects it handles in one call, past any deadline and at a later part's size.
#[derive(Default)]
struct Unsynchronized;

impl Timeout for Unsynchronized {
    fn set_timeout(&mut self, _: Duration) {}

    fn clear_timeout(&mut self) {}

    fn pending_timeout(&self) -> bool {
        false
    }
}

/// Follows where the output is between two sequences and between two characters.
#[derive(Default)]
struct Boundary {
    scanner: Scanner,
    /// The bytes a character of several bytes still lacks.
    lacking: u8,
}

impl Boundary {
    /// `true` when nothing is unfinished after `byte`.
    fn step(&mut self, byte: u8) -> bool {
        let outside = self.scanner.is_ground();
        self.scanner.step(byte);
        self.lacking = match byte {
            0xc0..=0xdf if outside => 1,
            0xe0..=0xef if outside => 2,
            0xf0..=0xf7 if outside => 3,
            0x80..=0xbf => self.lacking.saturating_sub(1),
            _ => 0,
        };
        self.scanner.is_ground() && self.lacking == 0
    }

    /// The length of `bytes` up to the last one after which nothing is unfinished, 0 without one.
    fn follow(&mut self, bytes: &[u8]) -> usize {
        let (mut next, mut whole) = (0, 0);
        while next < bytes.len() {
            // Of a text between sequences only its last character can be unfinished.
            next += self.scanner.plain(&bytes[next..]).saturating_sub(4);
            if self.step(bytes[next]) {
                whole = next + 1;
            }
            next += 1;
        }
        whole
    }
}

/// The muted parser over the screen, until the deadline.
struct Muted<'a> {
    screen: &'a Screen,
    parser: Processor<Unsynchronized>,
    deadline: Instant,
}

impl Muted<'_> {
    fn show(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut term = self.screen.term.lock();
        for slice in bytes.chunks(SLICE) {
            self.parser.advance(&mut *term, slice);
            if Instant::now() >= self.deadline {
                return Err(io::ErrorKind::TimedOut.into());
            }
        }
        Ok(())
    }
}

/// Reads the `parts` from `data` by `deadline`, shows each at its size and leaves the screen at `size`. What is
/// unfinished at their end is returned, not shown: the parser of the live output must see it whole.
pub(crate) fn show(
    screen: &Screen,
    data: &Stream,
    parts: &[Part],
    size: Size,
    deadline: Instant,
) -> io::Result<Vec<u8>> {
    let mut source = Until { stream: data, deadline };
    let mut muted = Muted { screen, parser: Processor::new(), deadline };
    let mut boundary = Boundary::default();
    let mut held = Vec::new();
    let mut piece = vec![0; PIECE];
    for part in parts {
        screen.resize(usize::from(part.cols), usize::from(part.rows));
        let mut left = part.length as usize;
        while left > 0 {
            let count = match source.read(&mut piece[..left.min(PIECE)]) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(count) => count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            left -= count;
            let piece = &piece[..count];
            let whole = boundary.follow(piece);
            if whole > 0 {
                muted.show(&held)?;
                muted.show(&piece[..whole])?;
                held.clear();
            }
            held.extend_from_slice(&piece[whole..]);
            if held.len() > HELD_LIMIT {
                muted.show(&held)?;
                held.clear();
            }
        }
    }
    // The parser answers a string at the `ESC` of its end, so a former window has answered it: only the `ESC` is left
    // for the loop.
    if boundary.scanner.in_string_end() && held.ends_with(b"\x1b") {
        muted.show(&held[..held.len() - 1])?;
        held.drain(..held.len() - 1);
    }
    screen.resize(usize::from(size.cols), usize::from(size.lines));
    Ok(held)
}

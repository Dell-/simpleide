//! What the host keeps of a terminal for the next window: the output of the main screen
//! and, while mode 1049 is on, of the alternate one, each with the sizes it was written at.

use std::collections::VecDeque;

use crate::log::{LOG_CAP, OutputLog};
use crate::modes::ModeTracker;
use crate::protocol::{MAX_PARTS, Part};

const MAIN_CAP: usize = LOG_CAP;
const ALTERNATE_CAP: usize = LOG_CAP;

/// The most parts of one screen: each change of columns reflows the client's history.
const PARTS_PER_SCREEN: usize = 32;
// The parts of both screens go into one `Attached`.
const _: () = assert!(2 * PARTS_PER_SCREEN <= MAX_PARTS);

/// A run of kept bytes written at one size.
#[derive(Clone, Copy)]
struct Mark {
    size: (u16, u16),
    length: usize,
}

struct Ring {
    log: OutputLog,
    marks: VecDeque<Mark>,
    /// The modes and the scroll region at the first kept byte, and the size the bytes before it ended at.
    start: ModeTracker,
    start_size: (u16, u16),
}

impl Ring {
    fn new(cap: usize, start: ModeTracker, size: (u16, u16)) -> Ring {
        Ring { log: OutputLog::with_cap(cap), marks: VecDeque::new(), start, start_size: size }
    }

    fn push(&mut self, bytes: &[u8], size: (u16, u16)) {
        if bytes.is_empty() {
            return;
        }
        match self.marks.back_mut() {
            Some(last) if last.size == size => last.length += bytes.len(),
            _ => self.mark(Mark { size, length: bytes.len() }),
        }
        let Ring { log, marks, start, start_size } = self;
        log.push_evicting(bytes, |mut evicted| {
            while let Some(first) = marks.front_mut().filter(|_| !evicted.is_empty()) {
                if first.size != *start_size {
                    start.clear_region();
                    *start_size = first.size;
                }
                let count = first.length.min(evicted.len());
                start.feed(&evicted[..count]);
                evicted = &evicted[count..];
                first.length -= count;
                if first.length == 0 {
                    marks.pop_front();
                }
            }
        });
    }

    /// Over the bound the shortest run but the newest joins the next one, so long runs keep their size.
    fn mark(&mut self, mark: Mark) {
        self.marks.push_back(mark);
        if self.marks.len() <= PARTS_PER_SCREEN {
            return;
        }
        let older = self.marks.iter().take(PARTS_PER_SCREEN).enumerate();
        if let Some((shortest, _)) = older.min_by_key(|(_, mark)| mark.length)
            && let Some(joined) = self.marks.remove(shortest)
        {
            self.marks[shortest].length += joined.length;
        }
    }

    /// Appends this screen's parts; a cut ring is preceded by the state its first byte was written in.
    fn replay(&self, parts: &mut Vec<Part>, bytes: &mut Vec<u8>) {
        let first_size = self.marks.front().map_or(self.start_size, |mark| mark.size);
        let mut prefix = Vec::new();
        if self.log.log_cut() {
            let mut start = self.start.clone();
            if first_size != self.start_size {
                start.clear_region();
            }
            prefix = start.absolute();
            prefix.extend_from_slice(&start.region_sequence());
        }
        let mut marks = self.marks.clone();
        match marks.front_mut() {
            Some(first) => first.length += prefix.len(),
            None if !prefix.is_empty() => marks.push_back(Mark { size: first_size, length: prefix.len() }),
            None => return,
        }
        parts.extend(marks.iter().map(|mark| {
            let (cols, rows) = mark.size;
            Part { cols, rows, length: mark.length as u32 }
        }));
        bytes.extend_from_slice(&prefix);
        bytes.extend_from_slice(&self.log.snapshot());
    }
}

pub(crate) struct Kept {
    size: (u16, u16),
    /// The modes and the scroll region after everything pushed.
    now: ModeTracker,
    main: Ring,
    /// `Some` exactly while the alternate screen is in use: what a program showed there is not kept after it left.
    alternate: Option<Ring>,
    alternate_cap: usize,
}

impl Kept {
    /// A terminal of `cols` x `rows` that has written nothing.
    pub(crate) fn new(cols: u16, rows: u16) -> Kept {
        Kept::with_caps(cols, rows, MAIN_CAP, ALTERNATE_CAP)
    }

    fn with_caps(cols: u16, rows: u16, main_cap: usize, alternate_cap: usize) -> Kept {
        let size = (cols, rows);
        let main = Ring::new(main_cap, ModeTracker::new(), size);
        Kept { size, now: ModeTracker::new(), main, alternate: None, alternate_cap }
    }

    /// Output of the terminal, in the order it was written.
    pub(crate) fn push(&mut self, bytes: &[u8]) {
        let (mut from, mut next) = (0, 0);
        loop {
            let index = next + self.now.plain(&bytes[next..]);
            let Some(&byte) = bytes.get(index) else {
                break;
            };
            next = index + 1;
            let was_alternate = self.now.alt_screen();
            let reset = self.now.step(byte);
            if self.now.alt_screen() == was_alternate {
                continue;
            }
            // Here a sequence has just ended: the one that changed the screen.
            if was_alternate {
                self.alternate = None;
                if reset {
                    self.main.push(b"\x1bc", self.size);
                } else {
                    // The region moves the cursor home, so it goes before the exit that brings the cursor back.
                    let mut exit = self.now.region_sequence();
                    exit.extend_from_slice(b"\x1b[?1049l");
                    exit.extend_from_slice(&self.now.absolute());
                    self.main.push(&exit, self.size);
                }
            } else {
                self.main.push(&bytes[from..=index], self.size);
                self.alternate = Some(Ring::new(self.alternate_cap, self.now.clone(), self.size));
            }
            from = index + 1;
        }
        let ring = self.alternate.as_mut().unwrap_or(&mut self.main);
        ring.push(&bytes[from..], self.size);
    }

    /// The terminal has this size from the next byte on.
    pub(crate) fn resized(&mut self, cols: u16, rows: u16) {
        if self.size != (cols, rows) {
            self.size = (cols, rows);
            self.now.clear_region();
        }
    }

    /// The replay: each part's size and length, and the bytes of all parts in order.
    pub(crate) fn parts(&self) -> (Vec<Part>, Vec<u8>) {
        let (mut parts, mut bytes) = (Vec::new(), Vec::new());
        self.main.replay(&mut parts, &mut bytes);
        if let Some(alternate) = &self.alternate {
            alternate.replay(&mut parts, &mut bytes);
        }
        (parts, bytes)
    }

    /// The main screen's output lost something.
    pub(crate) fn log_cut(&self) -> bool {
        self.main.log.log_cut()
    }

    /// On the alternate screen, and part of what was written there since its entry is gone.
    pub(crate) fn needs_repaint(&self) -> bool {
        self.alternate.as_ref().is_some_and(|alternate| alternate.log.log_cut())
    }
}

#[cfg(test)]
#[path = "kept_tests.rs"]
mod tests;

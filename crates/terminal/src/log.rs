//! The bounded output log of one session: the newest bytes up to a cap, cut at a safe point.

use std::collections::VecDeque;

use crate::escape::Scanner;

/// 4 MB of output per screen of a session.
pub const LOG_CAP: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct OutputLog {
    cap: usize,
    /// Always begins between escape sequences.
    bytes: VecDeque<u8>,
    cut: bool,
    /// Set when a cut ate everything inside an unfinished sequence: the next bytes are dropped up to its end.
    skipping: Option<Scanner>,
}

/// The smallest `p >= from` such that `scanner` is between sequences after the first `p` bytes; `None` if the
/// bytes end first (`scanner` then holds the state at their end).
fn safe_point<'a>(scanner: &mut Scanner, bytes: impl Iterator<Item = &'a u8>, from: usize) -> Option<usize> {
    if from == 0 && scanner.is_ground() {
        return Some(0);
    }
    for (index, &byte) in bytes.enumerate() {
        scanner.step(byte);
        if index + 1 >= from && scanner.is_ground() {
            return Some(index + 1);
        }
    }
    None
}

impl OutputLog {
    /// A log of `LOG_CAP` bytes.
    pub fn new() -> OutputLog {
        OutputLog::with_cap(LOG_CAP)
    }

    /// A log of `cap` bytes (tests use small caps).
    pub fn with_cap(cap: usize) -> OutputLog {
        OutputLog { cap, bytes: VecDeque::new(), cut: false, skipping: None }
    }

    /// Appends output; over the cap the oldest bytes go, and the kept log begins at a safe point (not inside an
    /// escape sequence). Never blocks, never grows past the cap.
    pub fn push(&mut self, chunk: &[u8]) {
        self.push_evicting(chunk, |_| {});
    }

    /// `push` that hands `evicted` every byte that will not be kept, old or new, in the order it was written.
    pub(crate) fn push_evicting(&mut self, chunk: &[u8], mut evicted: impl FnMut(&[u8])) {
        let mut chunk = chunk;
        if let Some(scanner) = &mut self.skipping {
            let Some(end) = safe_point(scanner, chunk.iter(), 0) else {
                evicted(chunk);
                return;
            };
            evicted(&chunk[..end]);
            chunk = &chunk[end..];
            self.skipping = None;
        }
        let total = self.bytes.len() + chunk.len();
        if total <= self.cap {
            self.append(chunk);
            return;
        }
        self.cut = true;
        // The kept bytes begin at a safe point, so a scan from their start knows the state at every later byte.
        let mut scanner = Scanner::default();
        let Some(start) = safe_point(&mut scanner, self.bytes.iter().chain(chunk), total - self.cap) else {
            let (front, back) = self.bytes.as_slices();
            [front, back, chunk].into_iter().for_each(evicted);
            self.bytes.clear();
            self.skipping = Some(scanner);
            return;
        };
        let (front, back) = self.bytes.as_slices();
        let in_front = start.min(front.len());
        let in_back = (start - in_front).min(back.len());
        evicted(&front[..in_front]);
        evicted(&back[..in_back]);
        if start >= self.bytes.len() {
            let from = start - self.bytes.len();
            evicted(&chunk[..from]);
            self.bytes.clear();
            self.append(&chunk[from..]);
        } else {
            self.bytes.drain(..start);
            self.append(chunk);
        }
    }

    /// Grows the buffer by doubling, as it would by itself, but never past the cap; `chunk` must fit under it.
    fn append(&mut self, chunk: &[u8]) {
        let needed = self.bytes.len() + chunk.len();
        if needed > self.bytes.capacity() {
            let room = needed.max(self.bytes.capacity() * 2).min(self.cap);
            self.bytes.reserve_exact(room - self.bytes.len());
        }
        self.bytes.extend(chunk);
    }

    /// The kept bytes, oldest first.
    pub fn snapshot(&self) -> Vec<u8> {
        self.bytes.iter().copied().collect()
    }

    /// The number of kept bytes (at most the cap).
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// True once anything was cut (the attach reply's `log_cut`).
    pub fn log_cut(&self) -> bool {
        self.cut
    }
}

impl Default for OutputLog {
    fn default() -> Self {
        OutputLog::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Bug: the buffer grows by doubling, so a ring of 4 MB holds almost 8.
    #[test]
    fn a_log_holds_no_more_memory_than_its_cap() {
        let mut log = OutputLog::with_cap(100_000);
        for _ in 0..40 {
            log.push(&[b'x'; 7000]);
        }
        assert_eq!(log.len(), 100_000);
        assert!(log.bytes.capacity() <= 100_000, "{} bytes held", log.bytes.capacity());
    }
}

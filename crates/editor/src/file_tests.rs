//! Unit tests of `classify`: the size limit is decided from the stamp, with no read (AR-24).
//! Registered in `file.rs` by `#[cfg(test)] #[path = "file_tests.rs"] mod file_tests;`.

use std::cell::Cell;
use std::io::{self, Read};
use std::path::Path;
use std::rc::Rc;
use std::time::SystemTime;

use super::*;

/// An endless reader of `fill` bytes that counts what was read.
struct Counting(Rc<Cell<usize>>, u8);

impl Read for Counting {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        buf.fill(self.1);
        self.0.set(self.0.get() + buf.len());
        Ok(buf.len())
    }
}

fn stamp(len: u64) -> Stamp {
    Stamp { len, modified: SystemTime::UNIX_EPOCH, id: None }
}

fn classify_counting(name: &str, len: u64, fill: u8) -> (Result<Opened, OpenReason>, usize) {
    let count = Rc::new(Cell::new(0));
    let got = classify(Path::new(name), stamp(len), Counting(count.clone(), fill), &Limits::PRODUCT);
    (got, count.get())
}

// Bug caught: the size limit decided after the read (AR-24): 50 MiB read into memory before the class is known.
// Breaks it: moving the `stamp.len >= LARGE_SIZE` check after the read (a bug). The reader is endless zeros, so a
// read would also turn the class into NotText.
#[test]
fn a_file_of_the_large_size_is_classed_without_a_read() {
    let (got, read) = classify_counting("big.txt", LARGE_SIZE, 0);
    assert_eq!(got, Ok(Opened::Large(LargeReason::Size)));
    assert_eq!(read, 0);
}

// Bug caught: an image of 50 MiB or more read whole to find its magic bytes (only the head is needed).
#[test]
fn a_large_image_reads_at_most_the_head() {
    let (_, read) = classify_counting("big.png", LARGE_SIZE + 1, 0);
    assert!(read <= HEAD, "read {read} bytes");
}

//! The seekable bytes a large file is read from.

use std::fs::File;
use std::io;

use crate::os;

/// A seekable reader: its length and a positioned read (no thread, blocking).
// `len` can fail and is read on its own; an `is_empty` would only be a second way to ask the same.
#[allow(clippy::len_without_is_empty)]
pub trait Source {
    /// The length in bytes now.
    fn len(&self) -> io::Result<u64>;
    /// Reads up to `buf.len()` bytes at `offset`; returns how many were read, 0 at or past the end.
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize>;
}

impl Source for File {
    fn len(&self) -> io::Result<u64> {
        Ok(self.metadata()?.len())
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        os::read_at(self, offset, buf)
    }
}

impl<S: Source + ?Sized> Source for Box<S> {
    fn len(&self) -> io::Result<u64> {
        (**self).len()
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        (**self).read_at(offset, buf)
    }
}

/// Fills `buf` from `offset`, asking again after a short read; stops early only at the end of the source.
pub(super) fn read_full<S: Source>(source: &mut S, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        let read = source.read_at(offset + filled as u64, &mut buf[filled..])?;
        if read == 0 {
            break;
        }
        filled += read;
    }
    Ok(filled)
}

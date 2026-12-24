//! Reading from a socket up to one instant, however many reads it takes.

use std::io::{self, Read};
use std::time::Instant;

use crate::os::Stream;

/// A read timeout alone bounds each read, so a peer that sends a byte at a time would be read for ever.
pub(crate) struct Until<'a> {
    pub stream: &'a Stream,
    pub deadline: Instant,
}

impl Read for Until<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(left))?;
        let mut stream = self.stream;
        stream.read(buffer)
    }
}

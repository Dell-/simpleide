//! Reading from a socket up to one instant, or for as long as a caller wants, however many reads it takes.

use std::io::{self, Read};
use std::time::{Duration, Instant};

use crate::os::Stream;

/// How long a wait with no deadline may go on before it asks its caller again.
pub(crate) const ASK_EVERY: Duration = Duration::from_millis(50);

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

pub(crate) struct While<'a> {
    pub stream: &'a Stream,
    pub goes_on: &'a dyn Fn() -> bool,
}

impl Read for While<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.stream.set_read_timeout(Some(ASK_EVERY))?;
        let mut stream = self.stream;
        // Asked before each read: a peer that sends a byte at a time would be read for ever.
        while (self.goes_on)() {
            match stream.read(buffer) {
                Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
                read => return read,
            }
        }
        Err(io::ErrorKind::TimedOut.into())
    }
}

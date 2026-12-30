//! Reading from a socket up to one instant, or for as long as a caller wants, however many reads it takes.

use std::io::{self, Read};
use std::time::{Duration, Instant};

use crate::os::{Stream, set_read_limit};

/// How long a wait with no deadline may go on before it asks its caller again.
pub(crate) const ASK_EVERY: Duration = Duration::from_millis(50);

/// The shortest wait there is: a timeout of zero is none.
const LATE_LOOK: Duration = Duration::from_millis(1);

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
        set_read_limit(self.stream, Some(left))?;
        let mut stream = self.stream;
        stream.read(buffer)
    }
}

/// As `Until`, and what the peer had sent by the deadline is still read: this process may have stood still past it with
/// the bytes waiting. Only for a message of a small bounded size, as each read past the deadline may wait `LATE_LOOK`.
pub(crate) struct SentUntil<'a>(pub Until<'a>);

impl Read for SentUntil<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self.0.read(buffer) {
            Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
            read => return read,
        }
        set_read_limit(self.0.stream, Some(LATE_LOOK))?;
        let mut stream = self.0.stream;
        stream.read(buffer).map_err(|_| io::ErrorKind::TimedOut.into())
    }
}

pub(crate) struct While<'a> {
    pub stream: &'a Stream,
    pub goes_on: &'a dyn Fn() -> bool,
}

impl Read for While<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        set_read_limit(self.stream, Some(ASK_EVERY))?;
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

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use std::io::Write;

    use super::*;

    // Bug: the last bytes of a peer that answered and went are lost to a read limit the system refuses (macOS).
    #[test]
    fn the_whole_answer_of_a_closed_peer_is_read_and_then_the_end() {
        let answered = || {
            let (ours, mut theirs) = Stream::pair().unwrap();
            theirs.write_all(b"answer").unwrap();
            ours
        };
        let read = |source: &mut dyn Read| {
            let mut got = Vec::new();
            source.read_to_end(&mut got).unwrap();
            got
        };
        let stream = answered();
        let deadline = Instant::now() + Duration::from_secs(10);
        assert_eq!(read(&mut Until { stream: &stream, deadline }), b"answer");
        let stream = answered();
        assert_eq!(read(&mut While { stream: &stream, goes_on: &|| true }), b"answer");
    }

    // Bug: a host that stood still for longer than the limit closes the connection of a window whose greeting has long
    // been there, and the window's shells are not taken; or a silent peer is waited for past the deadline.
    #[test]
    fn what_was_sent_by_the_deadline_is_read_after_it_and_nothing_else_is_waited_for() {
        let (stream, mut peer) = Stream::pair().unwrap();
        peer.write_all(b"hello").unwrap();
        let mut late = SentUntil(Until { stream: &stream, deadline: Instant::now() });
        let mut read = [0; 5];
        late.read_exact(&mut read).unwrap();
        assert_eq!(&read, b"hello");
        let asked = Instant::now();
        assert_eq!(late.read_exact(&mut read).unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert!(asked.elapsed() < Duration::from_secs(1), "{:?}", asked.elapsed());
    }
}

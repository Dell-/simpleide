//! What differs between the systems (AR-5): how a link's port goes to the program a restart starts.

pub use system::{Held, Input};
pub(crate) use system::{Stream, hand, receive};

#[cfg(unix)]
mod system {
    use std::io;
    use std::net::{Shutdown, TcpListener};
    use std::os::fd::{AsFd as _, OwnedFd};
    use std::os::unix::net::UnixStream;

    /// What a new program gets as its standard input.
    pub type Input = OwnedFd;

    /// What of a handed port stays with the window: while it lives, no other program gets the port.
    pub struct Held {
        /// What came, and last the stream it came on.
        descriptors: Vec<OwnedFd>,
        /// What the stream said, once it was read.
        message: Option<Vec<u8>>,
        /// The ends that stay of the streams given on: each closes with the window.
        given: Vec<UnixStream>,
    }

    impl Held {
        /// What a new program gets so that the port stays taken, when no link of this window serves it.
        pub fn hand(&mut self) -> io::Result<Option<Input>> {
            let (Some(message), Some(listener)) = (&self.message, self.descriptors.first()) else {
                // Unread, the message is still in the stream.
                return self.descriptors.last().map(OwnedFd::try_clone).transpose();
            };
            let (stays, input) = local_link::os::pair_with(message, listener.as_fd())?;
            self.given.push(stays);
            Ok(Some(input))
        }
    }

    /// One end of the stream between an old link and a new one. After the first message nothing is sent: the new link
    /// reads the end of the stream when the old one has closed its end.
    pub(crate) struct Stream(UnixStream);

    impl Stream {
        /// Returns when the other end is closed, or after `stop_waiting`.
        pub(crate) fn wait_for_end(&self) {
            if let Err(error) = io::copy(&mut &self.0, &mut io::sink()) {
                log::warn!("the end of the link before could not be waited for: {error}");
            }
        }

        pub(crate) fn stop_waiting(&self) {
            let _ = self.0.shutdown(Shutdown::Read);
        }

        pub(crate) fn try_clone(&self) -> io::Result<Self> {
            self.0.try_clone().map(Self)
        }
    }

    /// The end that stays here, and the new program's standard input, which holds `message` and the listener.
    pub(crate) fn hand(listener: &TcpListener, message: &[u8]) -> io::Result<Option<(Stream, Input)>> {
        let (stays, input) = local_link::os::pair_with(message, listener.as_fd())?;
        Ok(Some((Stream(stays), input)))
    }

    /// The listener, the message and the stream that came as `input`.
    pub(crate) fn receive(input: Input) -> (Held, io::Result<(TcpListener, Vec<u8>, Stream)>) {
        let stream = UnixStream::from(input);
        // Room for the longest path.
        let mut message = [0; 4200];
        let (came, mut held) = match local_link::os::receive(&stream, &mut message) {
            Ok((length, descriptors)) => (listener_of(&descriptors, &stream, &message[..length]), descriptors),
            Err(error) => (Err(error), Vec::new()),
        };
        // An unread message holds the port as long as its stream is open.
        held.push(stream.into());
        let message = came.as_ref().ok().map(|(_, message, _)| message.clone());
        (Held { descriptors: held, message, given: Vec::new() }, came)
    }

    fn listener_of(
        descriptors: &[OwnedFd],
        stream: &UnixStream,
        message: &[u8],
    ) -> io::Result<(TcpListener, Vec<u8>, Stream)> {
        let Some(listener) = descriptors.first() else {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "no port came"));
        };
        Ok((listener.try_clone()?.into(), message.to_vec(), Stream(stream.try_clone()?)))
    }
}

#[cfg(not(unix))]
mod system {
    use std::convert::Infallible;
    use std::io;
    use std::net::TcpListener;
    use std::os::windows::io::OwnedHandle;

    pub type Input = OwnedHandle;

    pub struct Held;

    impl Held {
        pub fn hand(&mut self) -> io::Result<Option<Input>> {
            Ok(None)
        }
    }

    pub(crate) struct Stream(Infallible);

    impl Stream {
        pub(crate) fn wait_for_end(&self) {
            match self.0 {}
        }

        pub(crate) fn stop_waiting(&self) {
            match self.0 {}
        }

        pub(crate) fn try_clone(&self) -> io::Result<Self> {
            match self.0 {}
        }
    }

    pub(crate) fn hand(_: &TcpListener, _: &[u8]) -> io::Result<Option<(Stream, Input)>> {
        Ok(None)
    }

    pub(crate) fn receive(_: Input) -> (Held, io::Result<(TcpListener, Vec<u8>, Stream)>) {
        (Held, Err(io::ErrorKind::Unsupported.into()))
    }
}

//! alacritty's pseudo terminal interface over a host's data connection and the exit signal.

use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::sync::{Arc, Mutex};

use alacritty_terminal::event::{OnResize, WindowSize};
use alacritty_terminal::tty::{ChildEvent, EventedPty, EventedReadWrite};
use polling::{Event, PollMode, Poller};

use crate::os::{Stream, exit_status};

/// alacritty's tokens (`tty/unix.rs`): the loop reads the terminal on 0 and the child's end on 1. A test pins them
/// against a real `Pty`.
const READ_WRITE_TOKEN: usize = 0;
const CHILD_EVENT_TOKEN: usize = 1;

/// The pseudo terminal of a session whose shell runs in the host: reads and writes the data connection (registered
/// on token 0 like alacritty's own `Pty`), and reports the shell's end (token 1) once `ExitSignal::exited` is called.
/// The event loop is built with `drain_on_exit`, so output written before the exit is read before it.
pub(crate) struct HostPty {
    /// The connection, after the bytes `read_first` gave.
    data: io::Chain<io::Cursor<Vec<u8>>, Data>,
    /// The read end of the exit pipe: it hangs up when the signal is given.
    exit_pipe: Stream,
    status: Arc<Mutex<Option<i32>>>,
    resize: Box<dyn Fn(WindowSize) + Send>,
}

/// The data connection as the event loop may see it. The loop ends on an error of either side and then never asks for
/// the exit, so a broken connection reads as ended and takes what is written; the exit signal follows it.
pub(crate) struct Data(Stream);

fn passes(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted)
}

impl Read for Data {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer).or_else(|error| if passes(&error) { Err(error) } else { Ok(0) })
    }
}

impl Write for Data {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes).or_else(|error| if passes(&error) { Err(error) } else { Ok(bytes.len()) })
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

/// The sending end of a `HostPty`'s exit signal: the control reader calls it when `Exited` arrives.
pub(crate) struct ExitSignal {
    exit_pipe: Stream,
    status: Arc<Mutex<Option<i32>>>,
}

impl HostPty {
    /// `data`: the data connection after its `Attached` frame. `resize`: how a size change reaches the host.
    pub(crate) fn new(data: Stream, resize: Box<dyn Fn(WindowSize) + Send>) -> io::Result<(HostPty, ExitSignal)> {
        data.set_nonblocking(true)?;
        let (exit_pipe, signal_pipe) = Stream::pair()?;
        exit_pipe.set_nonblocking(true)?;
        let status = Arc::new(Mutex::new(None));
        let signal = ExitSignal { exit_pipe: signal_pipe, status: status.clone() };
        let data = io::Cursor::new(Vec::new()).chain(Data(data));
        Ok((HostPty { data, exit_pipe, status, resize }, signal))
    }

    /// `bytes` are read before anything of the connection. They reach the loop with the connection's next bytes or its
    /// end, so this is for what means nothing without them.
    pub(crate) fn read_first(&mut self, bytes: Vec<u8>) {
        *self.data.get_mut().0 = io::Cursor::new(bytes);
    }
}

impl ExitSignal {
    /// The shell ended with `status`; wakes the event loop on token 1.
    pub(crate) fn exited(&self, status: i32) {
        *self.status.lock().unwrap() = Some(status);
        // An error means the pty is gone already.
        let _ = self.exit_pipe.shutdown(Shutdown::Write);
    }
}

impl EventedReadWrite for HostPty {
    type Reader = io::Chain<io::Cursor<Vec<u8>>, Data>;
    type Writer = Data;

    unsafe fn register(&mut self, poll: &Arc<Poller>, mut interest: Event, mode: PollMode) -> io::Result<()> {
        interest.key = READ_WRITE_TOKEN;
        // SAFETY: the sockets live as long as `self`, which the loop deregisters before it drops it.
        unsafe {
            poll.add_with_mode(&self.data.get_ref().1.0, interest, mode)?;
            poll.add_with_mode(&self.exit_pipe, Event::readable(CHILD_EVENT_TOKEN), PollMode::Level)
        }
    }

    fn reregister(&mut self, poll: &Arc<Poller>, mut interest: Event, mode: PollMode) -> io::Result<()> {
        interest.key = READ_WRITE_TOKEN;
        poll.modify_with_mode(&self.data.get_ref().1.0, interest, mode)?;
        poll.modify_with_mode(&self.exit_pipe, Event::readable(CHILD_EVENT_TOKEN), PollMode::Level)
    }

    fn deregister(&mut self, poll: &Arc<Poller>) -> io::Result<()> {
        poll.delete(&self.data.get_ref().1.0)?;
        poll.delete(&self.exit_pipe)
    }

    fn reader(&mut self) -> &mut Self::Reader {
        &mut self.data
    }

    fn writer(&mut self) -> &mut Data {
        self.data.get_mut().1
    }
}

impl EventedPty for HostPty {
    fn next_child_event(&mut self) -> Option<ChildEvent> {
        let status = (*self.status.lock().unwrap())?;
        Some(ChildEvent::Exited(exit_status(status)))
    }
}

impl OnResize for HostPty {
    fn on_resize(&mut self, size: WindowSize) {
        (self.resize)(size);
    }
}

#[cfg(test)]
#[path = "host_pty_tests.rs"]
mod tests;

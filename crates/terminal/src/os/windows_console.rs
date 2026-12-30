//! A host's pseudoconsole, which is no file a thread can block on.

use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex};

use alacritty_terminal::event::{OnResize, WindowSize};
use alacritty_terminal::tty::{self, EventedReadWrite};
use polling::{Event, Events, PollMode, Poller};

/// alacritty's Windows pseudoconsole is read and written without waiting, by threads of its own that wake a poller.
/// This waits on the poller, one per direction, with the terminal unlocked.
pub(crate) struct Console {
    /// `None` once closed.
    pty: Mutex<Option<tty::Pty>>,
    output: Arc<Poller>,
    input: Arc<Poller>,
    /// One writer at a time: a wake of `input` reaches one waiter.
    writing: Mutex<()>,
}

impl Console {
    pub fn new(mut pty: tty::Pty) -> io::Result<Console> {
        let (output, input) = (Arc::new(Poller::new()?), Arc::new(Poller::new()?));
        pty.reader().register(&output, Event::readable(0), PollMode::Level);
        pty.writer().register(&input, Event::writable(0), PollMode::Level);
        Ok(Console { pty: Mutex::new(Some(pty)), output, input, writing: Mutex::new(()) })
    }

    /// Calls `step` until it moves a byte, waiting on `woken` between the calls; `None` once the terminal is closed.
    fn blocking(
        &self,
        woken: &Poller,
        mut step: impl FnMut(&mut tty::Pty) -> io::Result<usize>,
    ) -> io::Result<Option<usize>> {
        let mut events = Events::new();
        loop {
            let Some(moved) = self.pty.lock().unwrap().as_mut().map(&mut step).transpose()? else {
                return Ok(None);
            };
            if moved > 0 {
                return Ok(Some(moved));
            }
            events.clear();
            woken.wait(&mut events, None)?;
        }
    }

    /// `size` is one the pseudoconsole takes (`Size::window_size`): it panics at a refusal.
    pub fn resize(&self, size: WindowSize) -> io::Result<()> {
        let mut pty = self.pty.lock().unwrap();
        pty.as_mut().ok_or(io::ErrorKind::BrokenPipe)?.on_resize(size);
        Ok(())
    }

    pub fn close(&self) {
        // Dropped unlocked: the close may take long, and a reader must not wait for it.
        let pty = self.pty.lock().unwrap().take();
        drop(pty);
        // An error leaves a waiter asleep until the process ends; there is nothing to do about it.
        let _ = self.output.notify();
        let _ = self.input.notify();
    }
}

/// Reads as ended once the terminal is closed.
impl Read for &Console {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        Ok(self.blocking(&self.output, |pty| pty.reader().read(buffer))?.unwrap_or(0))
    }
}

impl Write for &Console {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.is_empty() {
            return Ok(0);
        }
        let _one = self.writing.lock().unwrap();
        let written = self.blocking(&self.input, |pty| pty.writer().write(bytes))?;
        written.ok_or_else(|| io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(crate) struct CloseConsole(pub Arc<Console>);

impl Drop for CloseConsole {
    fn drop(&mut self) {
        self.0.close();
    }
}

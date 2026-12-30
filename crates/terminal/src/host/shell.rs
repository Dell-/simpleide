//! One shell of the host: its terminal, what is kept of its output, and the data connection attached to it.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::kept::Kept;
use crate::os::{Process, Stream, path_bytes};
use crate::protocol::{MAX_PATH, Message, SessionInfo, write_message};
use crate::session::open_pty;
use crate::values::{Running, Size};

/// How long the output a shell left behind may take to reach its log after the shell has gone; a program the shell
/// left running that still holds the terminal open must not keep the session alive.
const DRAIN_GRACE: Duration = Duration::from_millis(200);

/// How long the report of an ended shell waits for the groups it was told to end: beyond the 2 s of their kill, for
/// a group that cannot be killed.
const END_LIMIT: Duration = Duration::from_secs(3);

/// How long the terminal stays one row smaller, so that a program that looks finds the size changed.
const NUDGE_PAUSE: Duration = Duration::from_millis(300);

/// The data connection that gets the live output; `connection` tells which one it is.
struct Attachment {
    connection: u64,
    stream: Arc<Stream>,
}

/// What the reader thread and an attach both touch: one lock keeps the join of kept and live output exact.
struct Relay {
    kept: Kept,
    attached: Option<Attachment>,
}

/// The size the owner set last, and whether a nudge holds the terminal a row smaller meanwhile.
struct OwnerSize {
    set: Size,
    nudging: bool,
}

pub struct Shell {
    folder: PathBuf,
    /// Holds the terminal's one master side, which the reader and the client's bytes share.
    process: Process,
    /// Mirrors the log's cut flag, so that listing sessions never waits for the relay lock, which a client that
    /// stopped reading holds.
    log_cut: AtomicBool,
    relay: Mutex<Relay>,
    /// Its own lock, under which no lock that is held for long is taken: a resize must not wait for the relay.
    size: Mutex<OwnerSize>,
    /// The output has reached the log to its end.
    drained: (Mutex<bool>, Condvar),
}

impl Shell {
    /// Starts the shell and its two threads: the reader of its output and the waiter that reaps it; `on_exit` gets
    /// the exit status once the shell has gone and its output is relayed, and, if it was told to end, the programs
    /// that were in it too: the host may exit on that report, and their kill would go with it.
    pub fn start(
        shell: &str,
        folder: &Path,
        env: HashMap<String, String>,
        size: Size,
        on_exit: impl FnOnce(i32) + Send + 'static,
    ) -> io::Result<Arc<Shell>> {
        let pty = open_pty(shell, folder, env, size)?;
        let mut process = Process::capture(&pty)?;
        let pty = process.make_blocking(pty)?;
        let shell = Arc::new(Shell {
            folder: folder.into(),
            process,
            log_cut: AtomicBool::new(false),
            relay: Mutex::new(Relay { kept: Kept::new(size.cols, size.lines), attached: None }),
            size: Mutex::new(OwnerSize { set: size, nudging: false }),
            drained: (Mutex::new(false), Condvar::new()),
        });
        let relaying = shell.clone();
        std::thread::spawn(move || {
            relaying.relay();
            *relaying.drained.0.lock().unwrap() = true;
            relaying.drained.1.notify_all();
        });
        let waiting = shell.clone();
        std::thread::spawn(move || {
            let status = waiting.process.wait_exit();
            waiting.wait_drained();
            // Dropping the terminal reaps the shell.
            drop(pty);
            waiting.wait_gone();
            on_exit(status);
        });
        Ok(shell)
    }

    pub fn wait_drained(&self) {
        let drained = self.drained.0.lock().unwrap();
        drop(self.drained.1.wait_timeout_while(drained, DRAIN_GRACE, |drained| !*drained));
    }

    fn wait_gone(&self) {
        let asked = Instant::now();
        while !self.process.is_gone() && asked.elapsed() < END_LIMIT {
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn relay(&self) {
        let mut master = self.process.master();
        let mut buffer = [0; 64 * 1024];
        loop {
            match master.read(&mut buffer) {
                Ok(0) => return,
                Ok(count) => self.output(&buffer[..count]),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => return,
            }
        }
    }

    fn output(&self, chunk: &[u8]) {
        let mut relay = self.relay.lock().unwrap();
        let size = self.size.lock().unwrap().set;
        relay.kept.resized(size.cols, size.lines);
        relay.kept.push(chunk);
        self.log_cut.store(relay.kept.log_cut(), Ordering::Relaxed);
        if let Some(attachment) = &relay.attached
            && (&*attachment.stream).write_all(chunk).is_err()
        {
            relay.attached = None;
        }
    }

    /// Sends the attach reply and the kept output in its parts to `stream`, then lets it have the live output; the
    /// connection that had it is closed.
    pub fn attach(self: &Arc<Self>, session: u32, connection: u64, stream: &Arc<Stream>) -> io::Result<()> {
        let mut out: &Stream = stream;
        let mut relay = self.relay.lock().unwrap();
        let (parts, replay) = relay.kept.parts();
        let size = self.size.lock().unwrap().set;
        let attached = Message::Attached { session, log_cut: relay.kept.log_cut(), size, parts };
        write_message(&mut out, &attached)?;
        out.write_all(&replay)?;
        if let Some(old) = relay.attached.replace(Attachment { connection, stream: stream.clone() }) {
            // An error means the old connection is closed already.
            let _ = old.stream.shutdown(Shutdown::Both);
        }
        if relay.kept.needs_repaint() {
            self.nudge();
        }
        Ok(())
    }

    /// Makes the terminal one row smaller and sets it back, so that the program in it paints its screen again.
    fn nudge(self: &Arc<Self>) {
        let shell = self.clone();
        // Without a thread the program repaints at its own next change; the terminal is never left smaller.
        let _ = std::thread::Builder::new().spawn(move || {
            {
                let mut size = shell.size.lock().unwrap();
                if size.nudging || size.set.lines < 2 {
                    return;
                }
                size.nudging = true;
                // An error means the shell has ended.
                let _ = shell.process.resize(Size { lines: size.set.lines - 1, ..size.set });
            }
            std::thread::sleep(NUDGE_PAUSE);
            let mut size = shell.size.lock().unwrap();
            size.nudging = false;
            let _ = shell.process.resize(size.set);
        });
    }

    pub fn detach(&self, connection: u64) {
        let mut relay = self.relay.lock().unwrap();
        if relay.attached.as_ref().is_some_and(|attachment| attachment.connection == connection)
            && let Some(attachment) = relay.attached.take()
        {
            // An error means the connection is closed already.
            let _ = attachment.stream.shutdown(Shutdown::Both);
        }
    }

    /// Bytes typed by the client, to the shell; blocks while the terminal's input is full.
    pub fn write(&self, bytes: &[u8]) -> io::Result<()> {
        self.process.master().write_all(bytes)
    }

    pub fn resize(&self, size: Size) {
        let mut owner = self.size.lock().unwrap();
        owner.set = size;
        // A nudge sets the stored size when its pause ends.
        if !owner.nudging {
            // An error means the shell has ended.
            let _ = self.process.resize(size);
        }
    }

    /// Hang-up now, the kill after 2 s.
    pub fn end(&self) {
        self.process.end();
    }

    pub fn running(&self) -> Running {
        self.process.running()
    }

    /// Where the program in front works, then the shell.
    pub fn folders(&self) -> Vec<Vec<u8>> {
        let folders = self.process.folders();
        folders.iter().map(|folder| path_bytes(folder)).filter(|folder| folder.len() <= MAX_PATH).collect()
    }

    pub fn info(&self, id: u32) -> SessionInfo {
        SessionInfo {
            id,
            folder: path_bytes(&self.folder),
            shell_pid: self.process.pid(),
            log_cut: self.log_cut.load(Ordering::Relaxed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Bug: a shorter pause, which a program that looks late misses. Its two signals, noted by the program,
    // cannot be timed closely enough to tell 250 ms from 300.
    #[test]
    fn the_nudge_pause_is_300_ms() {
        assert_eq!(NUDGE_PAUSE, Duration::from_millis(300));
    }
}

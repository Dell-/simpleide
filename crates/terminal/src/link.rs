//! The window's link to its terminal host: one control connection, shared by the window's sessions.

mod connect;

use std::collections::HashMap;
use std::fmt;
use std::io::{self, Write};
use std::net::Shutdown;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use alacritty_terminal::event::WindowSize;

use crate::deadline::Until;
use crate::host::remove_dead_socket;
use crate::host_pty::{ExitSignal, HostPty};
use crate::os::{Stream, path_bytes, path_from_bytes};
use crate::protocol::{MAX_SIDE, Message, NotStartedReason, Part, encode, read_message, write_message};
use crate::session::StartError;
use crate::values::{Running, Size};

/// One bound for a shell's `Spawn` and data connection, once the host is there.
pub const OPEN_LIMIT: Duration = Duration::from_secs(2);

/// How long a question about a shell waits; it is asked off the UI thread.
const QUESTION_LIMIT: Duration = Duration::from_secs(1);
/// How long a write to the host may wait. `Session::end` writes on the UI thread.
const CONTROL_WRITE_LIMIT: Duration = Duration::from_millis(500);
/// The status of a shell whose host was lost or taken.
const HOST_LOST: i32 = -1;

/// Why a link could not be made. Every case is an error value; none is a hang.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkError {
    /// The helper's host was not reached.
    Start(StartFault),
    /// The host answered `Hello` with another protocol (or refused it) and closed the connection.
    Refused { host_protocol: u32 },
    /// The process behind the socket is not the host the link was to reach.
    Peer,
    /// The runtime folder is not one a host may listen in; the reason.
    Runtime { reason: String },
    /// A system call on the socket failed.
    Io(String),
    /// The host to be taken has ended or is ending, and its shells with it.
    Gone,
}

/// Why a helper's host was not reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartFault {
    /// The system's text, alone.
    System(String),
    /// The helper ended before its host was listening.
    Ended { status: String },
    /// No host answered before the caller stopped waiting; `connect` is the last failed connection's error.
    Silent { connect: Option<String> },
}

impl fmt::Display for StartFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StartFault::System(reason) => f.write_str(reason),
            StartFault::Ended { status } => write!(f, "the helper ended with {status} before its host listened"),
            StartFault::Silent { .. } => f.write_str("its host had not answered when the wait for it ended"),
        }
    }
}

impl fmt::Display for LinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LinkError::Start(fault) => write!(f, "cannot start the terminal host: {fault}"),
            LinkError::Refused { host_protocol } => write!(f, "the terminal host speaks protocol {host_protocol}"),
            LinkError::Peer => f.write_str("the terminal host is not the expected process"),
            LinkError::Runtime { reason } => write!(f, "the runtime folder cannot be used: {reason}"),
            LinkError::Io(reason) => write!(f, "terminal host connection failed: {reason}"),
            LinkError::Gone => f.write_str("the terminal host is gone"),
        }
    }
}

impl std::error::Error for LinkError {}

/// What the control reader knows of one session.
#[derive(Default)]
struct Slot {
    /// The shell's pid, once the host has started it.
    pid: Option<u32>,
    refused: Option<NotStartedReason>,
    exited: Option<i32>,
    /// The last answer, with the number of its question.
    running: Option<(u32, Running)>,
    folders: Option<(u32, Vec<Vec<u8>>)>,
    /// Wakes the session's event loop when the shell ends.
    signal: Option<ExitSignal>,
}

#[derive(Default)]
struct Sessions {
    slots: HashMap<u32, Slot>,
    /// The control connection ended or a write to it failed: no session is served any more.
    lost: bool,
    /// Another window has the shells.
    taken: bool,
}

/// How long after a failure the control connection of a host that has ended may still look alive.
const END_HEARD: Duration = Duration::from_millis(200);

/// What the control reader thread and the sessions share.
#[derive(Default)]
struct Shared {
    sessions: Mutex<Sessions>,
    changed: Condvar,
    /// The link itself is closing the control connection.
    closed: AtomicBool,
    /// The control connection ended without `Taken`; the sessions hear of it once the host's socket is removed.
    ended: AtomicBool,
    /// A write ran into its limit: the host does not read.
    stuck: AtomicBool,
}

impl Shared {
    fn sessions(&self) -> MutexGuard<'_, Sessions> {
        self.sessions.lock().unwrap()
    }

    /// Waits until `ready` holds for the session's slot; no longer than `deadline`, and not for a session that is
    /// unknown or a link that is over.
    fn wait_for(&self, session: u32, deadline: Instant, ready: impl Fn(&Slot) -> bool) {
        let limit = deadline.saturating_duration_since(Instant::now());
        let waited = self.changed.wait_timeout_while(self.sessions(), limit, |sessions| {
            !sessions.lost && !sessions.taken && sessions.slots.get(&session).is_some_and(|slot| !ready(slot))
        });
        drop(waited.unwrap());
    }

    fn handle(&self, message: Message) {
        let mut sessions = self.sessions();
        let session = match message {
            Message::Spawned { session, .. }
            | Message::NotStarted { session, .. }
            | Message::Exited { session, .. }
            | Message::Running { session, .. }
            | Message::Folders { session, .. } => session,
            Message::Taken => {
                sessions.taken = true;
                sessions.exit_all();
                self.changed.notify_all();
                return;
            }
            _ => return,
        };
        let Some(slot) = sessions.slots.get_mut(&session) else {
            return;
        };
        match message {
            Message::Spawned { shell_pid, .. } => slot.pid = Some(shell_pid),
            Message::NotStarted { reason, .. } => slot.refused = Some(reason),
            Message::Exited { status, .. } => slot.exit(status),
            Message::Running { question, kind, .. } => slot.running = Some((question, kind)),
            Message::Folders { question, folders, .. } => slot.folders = Some((question, folders)),
            _ => {}
        }
        self.changed.notify_all();
    }

    /// The control connection ended without `Taken`: every shell of the window is as good as gone.
    fn lose(&self) {
        let mut sessions = self.sessions();
        sessions.lost = true;
        sessions.exit_all();
        self.changed.notify_all();
    }
}

impl Sessions {
    fn exit_all(&mut self) {
        self.slots.values_mut().filter(|slot| slot.exited.is_none()).for_each(|slot| slot.exit(HOST_LOST));
    }
}

impl Slot {
    fn exit(&mut self, status: i32) {
        self.exited = Some(status);
        if let Some(signal) = &self.signal {
            signal.exited(status);
        }
    }
}

fn within_limits(size: Size) -> Size {
    Size { cols: size.cols.clamp(1, MAX_SIDE), lines: size.lines.clamp(1, MAX_SIDE), ..size }
}

/// A control connection to one host. `Send + Sync`: the sessions of a window share it (`Arc<HostLink>`). Dropping the
/// last copy closes the connection, which ends the window's shells.
pub struct HostLink {
    socket: PathBuf,
    /// The process that must be behind `socket`.
    host_pid: u32,
    /// Control frames are small and the host reads them at once; a write that waits `CONTROL_WRITE_LIMIT` ends the
    /// connection, so the lock is never held for long.
    control: Mutex<Stream>,
    shared: Arc<Shared>,
    next_session: AtomicU32,
    /// The asker's number: only the answer that repeats it counts.
    next_question: AtomicU32,
    /// The host's number of the control connection; a data connection repeats it.
    connection: u64,
}

impl fmt::Debug for HostLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostLink").field("socket", &self.socket).finish_non_exhaustive()
    }
}

impl HostLink {
    /// The control connection ended without `Taken`.
    pub fn is_lost(&self) -> bool {
        let sessions = self.shared.sessions();
        sessions.lost && !sessions.taken
    }

    /// Whether a failure just met is the host's end: `is_lost` comes a moment later, as the connections of a process
    /// that ends close one after another. Waits for that moment, so not for the UI thread.
    pub fn ends_now(&self) -> bool {
        let deadline = Instant::now() + END_HEARD;
        while !self.shared.ended.load(Ordering::SeqCst) {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        true
    }

    /// The host said `Taken`: another window has the shells.
    pub fn is_taken(&self) -> bool {
        self.shared.sessions().taken
    }

    /// The host has reported the end of this session's shell.
    pub fn has_exited(&self, session: u32) -> bool {
        let sessions = self.shared.sessions();
        // A link that is over marks every shell as ended.
        !sessions.lost && !sessions.taken && sessions.slots.get(&session).is_some_and(|slot| slot.exited.is_some())
    }

    pub fn host_pid(&self) -> u32 {
        self.host_pid
    }

    /// The file name of the host's socket in the runtime folder.
    pub fn socket_name(&self) -> Option<&str> {
        self.socket.file_name()?.to_str()
    }

    /// `End` for a session of the link that no `Session` holds.
    pub fn end(&self, session: u32) {
        // An error means the host is gone, and the shells with it.
        let _ = self.send(&Message::End { session });
    }

    /// Ends every shell of the host, also those no `Session` holds. Nothing more can be sent: the host answers by
    /// closing the connection, which `LinkWatch::host_hangs` waits for. Never from a `Drop`: a panic keeps the shells.
    pub fn end_all(&self) {
        // A failed write has ended the connection, or another window has the shells.
        if self.send(&Message::EndAll).is_ok() {
            let _ = self.control.lock().unwrap().shutdown(Shutdown::Write);
        }
    }

    /// What can still be asked about the link's host once the link is dropped.
    pub fn watch(&self) -> LinkWatch {
        LinkWatch(self.shared.clone())
    }

    /// Nothing is sent once another window has the shells.
    fn send(&self, message: &Message) -> io::Result<()> {
        if self.is_taken() {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let frame = encode(message).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        self.write_frame(&frame)
    }

    fn write_frame(&self, frame: &[u8]) -> io::Result<()> {
        let mut control = self.control.lock().unwrap();
        control.write_all(frame).map_err(|error| {
            // A frame may be cut in the middle: nothing may follow it.
            let _ = control.shutdown(Shutdown::Both);
            // The reader sees the end a moment later; a terminal asked for until then is to get another host.
            self.shared.sessions().lost = true;
            match error.kind() {
                // What a socket's write limit answers.
                io::ErrorKind::WouldBlock => {
                    self.shared.stuck.store(true, Ordering::SeqCst);
                    io::ErrorKind::TimedOut.into()
                }
                _ => error,
            }
        })
    }

    /// Starts a shell in the host and attaches its data connection, by `deadline`.
    pub(crate) fn open(
        self: &Arc<Self>,
        shell: &str,
        folder: &Path,
        env: &[(String, String)],
        size: Size,
        deadline: Instant,
    ) -> Result<(HostPty, HostedShell), StartError> {
        let unanswered = |error: io::Error| StartError::Host { kind: error.kind() };
        let id = self.next_session.fetch_add(1, Ordering::Relaxed);
        self.shared.sessions().slots.insert(id, Slot::default());
        // Whatever fails below, dropping it forgets the session.
        let mut hosted = HostedShell { link: self.clone(), id, pid: 0 };
        let spawn = Message::Spawn {
            session: id,
            shell: shell.into(),
            folder: path_bytes(folder),
            env: env.to_vec(),
            size: within_limits(size),
        };
        // A message the host would refuse fails this start alone: nothing of it is sent.
        let frame = encode(&spawn).map_err(|_| unanswered(io::ErrorKind::InvalidInput.into()))?;
        if self.is_taken() {
            return Err(unanswered(io::ErrorKind::NotConnected.into()));
        }
        self.write_frame(&frame).map_err(unanswered)?;
        let attached = self.attach_new(shell, id, deadline).and_then(|(data, pid)| {
            hosted.pid = pid;
            self.terminal(id, data).map_err(unanswered)
        });
        let pty = attached.inspect_err(|_| self.end(id))?;
        Ok((pty, hosted))
    }

    fn attach_new(&self, shell: &str, id: u32, deadline: Instant) -> Result<(Stream, u32), StartError> {
        self.shared
            .wait_for(id, deadline, |slot| slot.pid.is_some() || slot.refused.is_some() || slot.exited.is_some());
        let (pid, refused) =
            self.shared.sessions().slots.get(&id).map(|slot| (slot.pid, slot.refused)).unwrap_or_default();
        if let Some(reason) = refused {
            let kind = match reason {
                NotStartedReason::Limit => return Err(StartError::Limit),
                NotStartedReason::NotFound => io::ErrorKind::NotFound,
                NotStartedReason::Denied => io::ErrorKind::PermissionDenied,
                NotStartedReason::Other => io::ErrorKind::Other,
            };
            return Err(StartError::Shell { program: shell.into(), kind });
        }
        let unanswered = |kind| StartError::Host { kind };
        let pid = pid.ok_or(unanswered(io::ErrorKind::TimedOut))?;
        let (data, _) = self.data_connection(id, deadline).map_err(|error| unanswered(error.kind()))?;
        Ok((data, pid))
    }

    /// The data connection of `session` after its `Attached` frame, and what the frame said, by `deadline`.
    fn data_connection(&self, session: u32, deadline: Instant) -> io::Result<(Stream, Listed)> {
        // A socket whose file is gone answers `NotFound`, which the notices tell apart.
        let mut data = connect::reach(&self.socket, self.host_pid)?.ok_or(io::ErrorKind::PermissionDenied)?;
        write_message(&mut data, &Message::Data { session, owner: self.connection })?;
        let Some(Message::Attached { log_cut, size, parts, .. }) =
            read_message(&mut Until { stream: &data, deadline })
        else {
            return Err(io::ErrorKind::ConnectionAborted.into());
        };
        Ok((data, Listed { log_cut, size, parts }))
    }
}

impl Drop for HostLink {
    fn drop(&mut self) {
        self.shared.closed.store(true, Ordering::SeqCst);
        // An error means the connection is closed already.
        let _ = self.control.lock().unwrap().shutdown(Shutdown::Both);
    }
}

/// What the `Attached` frame of a data connection said.
pub(crate) struct Listed {
    pub log_cut: bool,
    pub size: Size,
    pub parts: Vec<Part>,
}

impl HostLink {
    /// The data connection of a session the link's slots hold, after its `Attached` frame, by `deadline`, and the
    /// shell's pid.
    pub(crate) fn open_listed(&self, session: u32, deadline: Instant) -> io::Result<(Stream, Listed, u32)> {
        let pid = self.shared.sessions().slots.get(&session).and_then(|slot| slot.pid);
        let pid = pid.ok_or(io::ErrorKind::NotFound)?;
        let (data, listed) = self.data_connection(session, deadline)?;
        Ok((data, listed, pid))
    }

    /// The listed session as its `Session` holds it: dropping it forgets the session, so it is made only once the
    /// attach has succeeded.
    pub(crate) fn hosted(self: &Arc<Self>, id: u32, pid: u32) -> HostedShell {
        HostedShell { link: self.clone(), id, pid }
    }

    /// The session's terminal over `data`; the shell's end reaches it, also one the link has read already.
    pub(crate) fn terminal(self: &Arc<Self>, id: u32, data: Stream) -> io::Result<HostPty> {
        let link = self.clone();
        let resize = move |size: WindowSize| {
            let size = within_limits(Size {
                cols: size.num_cols,
                lines: size.num_lines,
                cell_width: size.cell_width,
                cell_height: size.cell_height,
            });
            // An error means the host is gone, and the shell with it.
            let _ = link.send(&Message::Resize { session: id, size });
        };
        // The socket stands in the runtime folder.
        let runtime = self.socket.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let (pty, signal) = HostPty::new(data, runtime, Box::new(resize))?;
        if let Some(slot) = self.shared.sessions().slots.get_mut(&id) {
            if let Some(status) = slot.exited {
                signal.exited(status);
            }
            slot.signal = Some(signal);
        }
        Ok(pty)
    }
}

pub struct LinkWatch(Arc<Shared>);

impl LinkWatch {
    /// The link gave the connection up itself, at a write that ran into its limit or by being dropped: the host's end
    /// cannot be heard on it, nor can `Taken`.
    pub fn is_cut(&self) -> bool {
        self.0.stuck.load(Ordering::SeqCst) || self.0.closed.load(Ordering::SeqCst)
    }

    /// Waits, until `deadline` at the latest, for the host to close the connection. `true`: the shells are not known to
    /// be another window's, and the host has not let go of them or the link is cut.
    pub fn host_hangs(&self, deadline: Instant) -> bool {
        let shared = &self.0;
        let limit = deadline.saturating_duration_since(Instant::now());
        let waited = shared.changed.wait_timeout_while(shared.sessions(), limit, |sessions| {
            !sessions.taken && !shared.ended.load(Ordering::SeqCst)
        });
        let taken = waited.unwrap().0.taken;
        // A cut link's `ended` is its own shutdown, not the host's.
        !taken && (self.is_cut() || !shared.ended.load(Ordering::SeqCst))
    }
}

/// One shell of a host, as the session that owns it sees it.
pub(crate) struct HostedShell {
    link: Arc<HostLink>,
    id: u32,
    pid: u32,
}

impl HostedShell {
    pub(crate) fn end(&self) {
        self.link.end(self.id);
    }

    /// The host has reported the shell's end.
    pub(crate) fn is_gone(&self) -> bool {
        self.link.shared.sessions().slots.get(&self.id).is_none_or(|slot| slot.exited.is_some())
    }

    pub(crate) fn id(&self) -> u32 {
        self.id
    }

    pub(crate) fn pid(&self) -> u32 {
        self.pid
    }

    pub(crate) fn link(&self) -> &HostLink {
        &self.link
    }

    /// Asks the host under a new number and takes only the answer that repeats it; `None` without one in time.
    fn ask<T>(&self, question: impl Fn(u32) -> Message, answer: impl Fn(&Slot, u32) -> Option<T>) -> Option<T> {
        let number = self.link.next_question.fetch_add(1, Ordering::Relaxed);
        self.link.send(&question(number)).ok()?;
        let shared = &self.link.shared;
        let deadline = Instant::now() + QUESTION_LIMIT;
        shared.wait_for(self.id, deadline, |slot| answer(slot, number).is_some() || slot.exited.is_some());
        shared.sessions().slots.get(&self.id).and_then(|slot| answer(slot, number))
    }

    /// No answer is `Unknown`, never `Idle`.
    pub(crate) fn running(&self) -> Running {
        if self.is_gone() {
            return Running::Idle;
        }
        let answer = self.ask(
            |question| Message::AskRunning { session: self.id, question },
            |slot, number| slot.running.as_ref().filter(|(of, _)| *of == number).map(|(_, kind)| kind.clone()),
        );
        answer.unwrap_or(Running::Unknown)
    }

    pub(crate) fn foreground(&self) -> crate::Foreground {
        if self.is_gone() {
            return crate::Foreground::Unknown;
        }
        match self.running() {
            Running::Front(name) => crate::Foreground::Program(name),
            Running::Idle | Running::Background(_) => crate::Foreground::Shell,
            Running::Unknown => crate::Foreground::Unknown,
        }
    }

    /// Where the program in front works, then the shell; empty without an answer.
    pub(crate) fn folders(&self) -> Vec<PathBuf> {
        let answer = self.ask(
            |question| Message::AskFolders { session: self.id, question },
            |slot, number| slot.folders.as_ref().filter(|(of, _)| *of == number).map(|(_, paths)| paths.clone()),
        );
        answer.unwrap_or_default().into_iter().map(path_from_bytes).collect()
    }
}

impl Drop for HostedShell {
    fn drop(&mut self) {
        self.link.shared.sessions().slots.remove(&self.id);
    }
}

/// Removes the socket a host that is gone left. Its end may close this connection a moment before its listener, so
/// the look is repeated for a short while.
fn remove_socket_of_gone_host(socket: &Path) {
    for _ in 0..25 {
        remove_dead_socket(socket);
        if !socket.exists() {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

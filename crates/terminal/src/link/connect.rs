//! How a link reaches a host: by starting its helper, at its socket, or by taking a running one over.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{
    CONTROL_WRITE_LIMIT, HostLink, LinkError, QUESTION_LIMIT, Shared, Slot, StartFault, remove_socket_of_gone_host,
};
use crate::deadline::{ASK_EVERY, Until, While};
use crate::host::{HelperProcess, remove_dead_socket, socket_prefix};
use crate::os::{RuntimeFault, Stream, check_runtime, is_own_socket, own_uid, peer, set_read_limit, set_write_limit};
use crate::protocol::{Message, PROTOCOL, Role, SessionInfo, read_message, write_message};
use crate::values::Running;

const START_POLL: Duration = Duration::from_millis(2);

fn io_error(error: io::Error) -> LinkError {
    LinkError::Io(error.to_string())
}

fn silent() -> LinkError {
    LinkError::Io("the host did not answer".into())
}

/// A connection to `socket`, if the process on its other end is this user's `host_pid` (`None`: another's): every
/// connection of a link is made here, and nothing is sent before the look.
pub(super) fn reach(socket: &Path, host_pid: u32) -> io::Result<Option<Stream>> {
    let stream = Stream::connect(socket)?;
    let expected = peer(&stream)? == (own_uid(), host_pid);
    Ok(expected.then_some(stream))
}

/// What a failed connect to a running host, or look at who is behind it, says of it.
fn unreached(error: io::Error) -> LinkError {
    match error.kind() {
        // `NotConnected`: macOS answers that when the peer's pid is asked after the host has gone.
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused | io::ErrorKind::NotConnected => LinkError::Gone,
        _ => io_error(error),
    }
}

/// A host that ends closes the connection; past `deadline` the failure says only that it did not answer.
fn cut_off(deadline: Instant) -> LinkError {
    if Instant::now() < deadline { LinkError::Gone } else { silent() }
}

fn reach_host(socket: &Path, host_pid: u32) -> Result<Stream, LinkError> {
    reach(socket, host_pid).map_err(io_error)?.ok_or(LinkError::Peer)
}

/// Says `Hello` and takes the host's answer as `hello` reads it.
fn greet(
    mut stream: Stream,
    role: Role,
    hello: impl FnOnce(&Stream) -> Option<Message>,
) -> Result<(Stream, u64), LinkError> {
    write_message(&mut stream, &Message::Hello { protocol: PROTOCOL, role }).map_err(io_error)?;
    match hello(&stream) {
        Some(Message::HostHello { protocol: PROTOCOL, connection }) => Ok((stream, connection)),
        Some(Message::HostHello { protocol, .. }) => Err(LinkError::Refused { host_protocol: protocol }),
        _ => Err(silent()),
    }
}

/// The socket `host::run` made for the process `pid` in `runtime`.
fn find_socket(runtime: &Path, pid: u32) -> Option<PathBuf> {
    let prefix = socket_prefix(pid);
    let entries = std::fs::read_dir(runtime).ok()?;
    entries
        .filter_map(Result::ok)
        .find(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
        .map(|e| e.path())
}

/// Connects to the host `child` runs once it listens; gives up when `child` ends, when nothing can cure the fault, or
/// when `goes_on` says no.
fn wait_for_host(child: &mut HelperProcess, runtime: &Path, goes_on: &dyn Fn() -> bool) -> Result<HostLink, LinkError> {
    let system = |error: io::Error| LinkError::Start(StartFault::System(error.to_string()));
    let waiting_since = Instant::now();
    let mut connect_error = None;
    loop {
        if let Some(status) = child.try_wait().map_err(system)? {
            return Err(LinkError::Start(StartFault::Ended { status: status.to_string() }));
        }
        if let Some(socket) = find_socket(runtime, child.id()) {
            match reach(&socket, child.id()) {
                Ok(Some(stream)) => {
                    // One greeting is waited on: the first makes the host's owner, and dropping it ends the host.
                    let hello = |stream: &Stream| read_message(&mut While { stream, goes_on });
                    match HostLink::greeted(&socket, child.id(), stream, hello) {
                        Ok(link) => return Ok(link),
                        Err(refused @ LinkError::Refused { .. }) => return Err(refused),
                        // The helper is ending, and its own end names the fault; or the wait was given up.
                        Err(error) => connect_error = Some(error.to_string()),
                    }
                }
                Ok(None) => return Err(LinkError::Peer),
                // Bound, not listening yet.
                Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused) => {
                    connect_error = Some(io_error(error).to_string());
                }
                Err(error) => return Err(system(error)),
            }
        }
        if !goes_on() {
            return Err(LinkError::Start(StartFault::Silent { connect: connect_error }));
        }
        // Rarer the longer it takes: a wait with no end must not look hundreds of times a second.
        std::thread::sleep((waiting_since.elapsed() / 10).clamp(START_POLL, ASK_EVERY));
    }
}

/// A connection of `role` to the host of the process `host_pid` whose socket in `runtime` is named `socket_name`,
/// greeted by `deadline`, with its number and the sessions the host holds. It changes nothing in the host.
fn visit(
    runtime: &Path,
    socket_name: &str,
    host_pid: u32,
    role: Role,
    deadline: Instant,
) -> Result<(Stream, u64, Vec<SessionInfo>), LinkError> {
    let socket = runtime.join(socket_name);
    let named = HostLink::is_socket_name(socket_name, host_pid);
    if !named || !is_own_socket(&socket) {
        let missing = socket.symlink_metadata().is_err_and(|error| error.kind() == io::ErrorKind::NotFound);
        return Err(if named && missing {
            LinkError::Gone
        } else {
            LinkError::Io(format!("{socket_name} is not the socket of a terminal host"))
        });
    }
    let stream = reach(&socket, host_pid).map_err(unreached)?.ok_or(LinkError::Peer)?;
    let hello = |stream: &Stream| read_message(&mut Until { stream, deadline });
    let (mut stream, connection) = greet(stream, role, hello).map_err(|error| match error {
        LinkError::Io(_) => cut_off(deadline),
        other => other,
    })?;
    write_message(&mut stream, &Message::AskSessions).map_err(|_| cut_off(deadline))?;
    let Some(Message::Sessions(sessions)) = read_message(&mut Until { stream: &stream, deadline }) else {
        return Err(cut_off(deadline));
    };
    Ok((stream, connection, sessions))
}

impl HostLink {
    /// Starts the helper that `spawn` gives (`host::spawn`), waits until its host listens in `runtime`, and attaches
    /// to it, for as long as `goes_on` says. Nothing is spawned for a folder no host may listen in.
    pub fn start(
        runtime: &Path,
        spawn: impl FnOnce() -> io::Result<HelperProcess>,
        goes_on: &dyn Fn() -> bool,
    ) -> Result<HostLink, LinkError> {
        // The helper's standard error is closed: only here can the folder's fault be named.
        check_runtime(runtime).map_err(|fault| {
            let reason = match fault {
                RuntimeFault::Unfit(reason) => reason,
                RuntimeFault::Unsupported => "not supported on this system".into(),
            };
            LinkError::Runtime { reason }
        })?;
        let mut child = spawn().map_err(|error| LinkError::Start(StartFault::System(error.to_string())))?;
        let link = wait_for_host(&mut child, runtime, goes_on);
        if link.is_err() {
            // The helper is ours: nothing is left running or lying behind a failed start.
            let _ = child.kill();
            let _ = child.wait();
            if let Some(socket) = find_socket(runtime, child.id()) {
                remove_dead_socket(&socket);
            }
        } else {
            // The helper outlives this call; waiting for it keeps it from lingering as a zombie.
            std::thread::spawn(move || drop(child.wait()));
        }
        link
    }

    /// Connects to the socket of the host that is the process `host_pid` and says `Hello` (role `Open`); a host of
    /// another protocol is `Refused`.
    pub fn connect(socket: &Path, host_pid: u32, deadline: Instant) -> Result<HostLink, LinkError> {
        let stream = reach_host(socket, host_pid)?;
        HostLink::greeted(socket, host_pid, stream, |stream| read_message(&mut Until { stream, deadline }))
    }

    /// The link over `stream`, just reached, once the host has answered its `Hello` (role `Open`).
    fn greeted(
        socket: &Path,
        host_pid: u32,
        stream: Stream,
        hello: impl FnOnce(&Stream) -> Option<Message>,
    ) -> Result<HostLink, LinkError> {
        let (stream, connection) = greet(stream, Role::Open, hello)?;
        let reader = stream.try_clone().map_err(io_error)?;
        HostLink::new(socket.into(), host_pid, stream, reader, connection, &[])
    }

    /// Whether `name` is the file name of a socket of the host that is the process `host_pid`: the number alone may
    /// follow the prefix, so the name holds no separator and leaves its folder for no other.
    pub fn is_socket_name(name: &str, host_pid: u32) -> bool {
        name.strip_prefix(&socket_prefix(host_pid))
            .is_some_and(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
    }

    /// What the host of the process `host_pid` in `runtime` runs, asked as a bystander: it takes nothing, so an owner
    /// keeps its shells and a host without one keeps its clock. It gives up at `deadline`, and after `QUESTION_LIMIT`
    /// at the latest. As with `adopt`, the caller compares the process's start time first.
    pub fn look(runtime: &Path, host_pid: u32, deadline: Instant) -> Result<Vec<(SessionInfo, Running)>, LinkError> {
        let deadline = deadline.min(Instant::now() + QUESTION_LIMIT);
        let socket = find_socket(runtime, host_pid).ok_or(LinkError::Gone)?;
        let socket_name = socket.file_name().and_then(|name| name.to_str()).ok_or(LinkError::Gone)?;
        let (mut stream, _, sessions) = visit(runtime, socket_name, host_pid, Role::Inspect, deadline)?;
        sessions
            .into_iter()
            .map(|info| {
                let question = Message::AskRunning { session: info.id, question: info.id };
                write_message(&mut stream, &question).map_err(|_| cut_off(deadline))?;
                match read_message(&mut Until { stream: &stream, deadline }) {
                    Some(Message::Running { kind, .. }) => Ok((info, kind)),
                    _ => Err(cut_off(deadline)),
                }
            })
            .collect()
    }

    /// Takes over the running host of the process `host_pid`, whose socket in `runtime` is named `socket_name`, and
    /// returns the link with the sessions the host holds. Until its `Take` it changes nothing in the host and gives up
    /// at `deadline`; no `Take` is sent once `goes_on` says no.
    ///
    /// It belongs off the UI thread: after its `Take` it waits for the answer or the connection's end and cannot be
    /// cancelled. A caller that stops waiting still gets the shells when the host answers, so it either uses the late
    /// answer or closes the link with the wait, which for a host that had obeyed is an owner's loss.
    ///
    /// It proves that the peer is the process `host_pid`, not that this process is the host the caller's record meant:
    /// a pid can be used again, so the caller compares the process's start time first.
    pub fn adopt(
        runtime: &Path,
        socket_name: &str,
        host_pid: u32,
        deadline: Instant,
        goes_on: &dyn Fn() -> bool,
    ) -> Result<(Arc<HostLink>, Vec<SessionInfo>), LinkError> {
        let (mut stream, connection, _) = visit(runtime, socket_name, host_pid, Role::Attach, deadline)?;
        // Cloned before `Take`: a failure after it would close the owner's connection, and end every shell.
        let reader = stream.try_clone().map_err(io_error)?;
        // No deadline from here: closing a connection the host has made the owner would end every shell.
        set_read_limit(&stream, None).map_err(io_error)?;
        if !goes_on() {
            return Err(LinkError::Io("the take was given up".into()));
        }
        write_message(&mut stream, &Message::Take).map_err(|_| LinkError::Gone)?;
        let sessions = loop {
            match read_message(&mut stream) {
                Some(Message::Sessions(sessions)) => break sessions,
                Some(_) => {}
                None => return Err(LinkError::Gone),
            }
        };
        let link = HostLink::new(runtime.join(socket_name), host_pid, stream, reader, connection, &sessions)?;
        Ok((Arc::new(link), sessions))
    }

    /// The link over a greeted control connection that holds `held`, with `reader`, a clone of it, being read.
    fn new(
        socket: PathBuf,
        host_pid: u32,
        stream: Stream,
        mut reader: Stream,
        connection: u64,
        held: &[SessionInfo],
    ) -> Result<HostLink, LinkError> {
        set_read_limit(&stream, None).map_err(io_error)?;
        set_write_limit(&stream, Some(CONTROL_WRITE_LIMIT)).map_err(io_error)?;
        let shared = Arc::new(Shared::default());
        // Filled before the reader runs, so that an `Exited` at once finds its session.
        shared.sessions().slots.extend(held.iter().map(|info| {
            let slot = Slot { pid: Some(info.shell_pid), ..Slot::default() };
            (info.id, slot)
        }));
        let highest = held.iter().map(|info| info.id).max().unwrap_or(0);
        let reading = shared.clone();
        let gone = socket.clone();
        std::thread::spawn(move || {
            while let Some(message) = read_message(&mut reader) {
                reading.handle(message);
            }
            if !reading.sessions().taken {
                reading.ended.store(true, Ordering::SeqCst);
                // Before the sessions hear of the loss, so that the socket is gone when they do.
                if !reading.closed.load(Ordering::SeqCst) {
                    remove_socket_of_gone_host(&gone);
                }
                reading.lose();
            }
        });
        Ok(HostLink {
            socket,
            host_pid,
            control: Mutex::new(stream),
            shared,
            next_session: AtomicU32::new(highest.saturating_add(1)),
            next_question: AtomicU32::new(1),
            connection,
        })
    }
}

//! How a link reaches a host: by starting its helper, at its socket, or by taking a running one over.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{CONTROL_WRITE_LIMIT, HostLink, LinkError, Shared, Slot, StartFault, remove_socket_of_gone_host};
use crate::deadline::Until;
use crate::host::{remove_dead_socket, socket_prefix};
use crate::os::{RuntimeFault, Stream, check_runtime, is_own_socket, own_uid, peer, spawn_detached};
use crate::protocol::{Message, PROTOCOL, Role, SessionInfo, read_message, write_message};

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

fn greet(socket: &Path, host_pid: u32, role: Role, deadline: Instant) -> Result<(Stream, u64), LinkError> {
    let mut stream = reach(socket, host_pid).map_err(io_error)?.ok_or(LinkError::Peer)?;
    write_message(&mut stream, &Message::Hello { protocol: PROTOCOL, role }).map_err(io_error)?;
    match read_message(&mut Until { stream: &stream, deadline }) {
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

/// Connects to the host `child` runs once it listens; gives up when `child` ends or at `deadline`.
fn wait_for_host(child: &mut Child, runtime: &Path, deadline: Instant) -> Result<HostLink, LinkError> {
    let system = |error: io::Error| LinkError::Start(StartFault::System(error.to_string()));
    let mut connect_error = None;
    loop {
        if let Some(status) = child.try_wait().map_err(system)? {
            return Err(LinkError::Start(StartFault::Ended { status: status.to_string() }));
        }
        if let Some(socket) = find_socket(runtime, child.id()) {
            match HostLink::connect(&socket, child.id(), deadline) {
                Ok(link) => return Ok(link),
                Err(final_answer @ (LinkError::Refused { .. } | LinkError::Peer)) => return Err(final_answer),
                // Not listening or not answering yet; only the deadline ends this.
                Err(error) => connect_error = Some(error.to_string()),
            }
        }
        if Instant::now() >= deadline {
            return Err(LinkError::Start(StartFault::Silent { connect: connect_error }));
        }
        std::thread::sleep(START_POLL);
    }
}

impl HostLink {
    /// Starts `helper` detached (its own session, standard input, output and error to null), waits until its
    /// host listens in `runtime`, and attaches to it, by `deadline`. The helper
    /// is called as `helper --runtime <runtime>` and runs the host there, so its socket is
    /// `terminal-host-<helper pid>-<n>`.
    ///
    /// `env` is added to the helper's inherited environment; production passes none.
    pub fn start(
        helper: &Path,
        runtime: &Path,
        env: &[(String, String)],
        deadline: Instant,
    ) -> Result<HostLink, LinkError> {
        // The helper's standard error is closed: only here can the folder's fault be named.
        check_runtime(runtime).map_err(|fault| {
            let reason = match fault {
                RuntimeFault::Unfit(reason) => reason,
                RuntimeFault::Unsupported => "not supported on this system".into(),
            };
            LinkError::Runtime { reason }
        })?;
        let mut child = spawn_detached(helper, runtime, env)
            .map_err(|error| LinkError::Start(StartFault::System(error.to_string())))?;
        let link = wait_for_host(&mut child, runtime, deadline);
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
        let (stream, connection) = greet(socket, host_pid, Role::Open, deadline)?;
        let reader = stream.try_clone().map_err(io_error)?;
        HostLink::new(socket.into(), host_pid, stream, reader, connection, &[])
    }

    /// Takes over the running host of the process `host_pid`, whose socket in `runtime` is named `socket_name`, and
    /// returns the link with the sessions the host holds. Until its `Take` it changes nothing in the host and gives up
    /// at `deadline`.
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
    ) -> Result<(Arc<HostLink>, Vec<SessionInfo>), LinkError> {
        // The number alone may follow the prefix, so the name holds no separator and leaves `runtime` for no other
        // folder.
        let numbered = socket_name
            .strip_prefix(&socket_prefix(host_pid))
            .is_some_and(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()));
        let socket = runtime.join(socket_name);
        if !numbered || !is_own_socket(&socket) {
            return Err(LinkError::Io(format!("{socket_name} is not the socket of a terminal host")));
        }
        let (mut stream, connection) = greet(&socket, host_pid, Role::Attach, deadline)?;
        write_message(&mut stream, &Message::AskSessions).map_err(io_error)?;
        let Some(Message::Sessions(_)) = read_message(&mut Until { stream: &stream, deadline }) else {
            return Err(silent());
        };
        // Cloned before `Take`: a failure after it would close the owner's connection, and end every shell.
        let reader = stream.try_clone().map_err(io_error)?;
        // No deadline from here: closing a connection the host has made the owner would end every shell.
        stream.set_read_timeout(None).map_err(io_error)?;
        write_message(&mut stream, &Message::Take).map_err(io_error)?;
        let sessions = loop {
            match read_message(&mut stream) {
                Some(Message::Sessions(sessions)) => break sessions,
                Some(_) => {}
                None => return Err(silent()),
            }
        };
        let link = HostLink::new(socket, host_pid, stream, reader, connection, &sessions)?;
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
        stream.set_read_timeout(None).map_err(io_error)?;
        stream.set_write_timeout(Some(CONTROL_WRITE_LIMIT)).map_err(io_error)?;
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

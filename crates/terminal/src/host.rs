//! The terminal host's logic, in-process: `run` serves one window's shells over Unix stream sockets in
//! the runtime folder.
//!
//! Wire contract the tests pin: one listening socket per host, named `terminal-host-<pid>-<n>` in `HostConfig::runtime`.
//! A connection opens with `Message::Hello` (a control connection; the host answers `HostHello`) or `Message::Data`
//! (a data connection; the host answers one `Attached` frame, then its parts, as many bytes as it announces, and
//! then live output as raw bytes). Every request on a control connection is answered on it: `Spawn` by `Spawned` or
//! `NotStarted`, `AskSessions` and an obeyed `Take` by `Sessions`, `AskRunning` by `Running`, `AskFolders` by
//! `Folders`; a shell's end is pushed to the owner as `Exited`, unless the host itself is ending. Who may say what is
//! `registry`'s.

mod mark;
mod registry;
mod serve;
mod shell;

use std::collections::HashMap;
use std::io;
use std::net::Shutdown;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::os::{
    self, Listener, RuntimeFault, Stream, check_runtime, file_identity, is_own_socket, is_self_or_gone,
    on_stop_signals, own_uid,
};
use registry::{Registry, Shared};

pub use crate::os::{HelperProcess, close_inherited_descriptors, folder_fault, on_this_system, window_rights};
pub use crate::values::{FolderFault, HelperProblem, WindowRights};
pub use mark::marked;
/// For the tests of the system where no host runs yet.
#[cfg(feature = "test-support")]
pub use shell::Shell as TestShell;

/// The file name of the host's helper.
pub const HELPER_NAME: &str = "simple-ide-terminal-host";

/// How long a requested stop waits for the shells to go; they are killed after 2 s.
const STOP_LIMIT: Duration = Duration::from_millis(2500);

/// What the name of every host's socket starts with; the host's process id follows.
const SOCKET_NAME_START: &str = "terminal-host-";

/// Numbers the sockets of the hosts of one process (`terminal-host-<pid>-<n>`).
static SOCKETS: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Default)]
struct StopState {
    requested: bool,
    finished: bool,
}

/// The handle that asks a running host to stop: no signal handler is installed by `run`. It is also how the
/// host's own threads wake `run` when the host is done.
#[derive(Clone, Debug, Default)]
pub struct StopHandle(Arc<(Mutex<StopState>, Condvar)>);

impl StopHandle {
    pub fn new() -> StopHandle {
        StopHandle::default()
    }

    /// Ask the host to end its shells and make `run` return. Safe to call from any thread, more than once.
    pub fn request(&self) {
        self.0.0.lock().unwrap().requested = true;
        self.0.1.notify_all();
    }

    pub fn is_requested(&self) -> bool {
        self.0.0.lock().unwrap().requested
    }

    fn finish(&self) {
        self.0.0.lock().unwrap().finished = true;
        self.0.1.notify_all();
    }

    /// Blocks until a stop is requested or the host has finished; `false` when `limit` passed first.
    fn wait(&self, limit: Option<Duration>) -> bool {
        let state = self.0.0.lock().unwrap();
        let running = |state: &mut StopState| !state.requested && !state.finished;
        match limit {
            None => {
                drop(self.0.1.wait_while(state, running));
                true
            }
            Some(limit) => !self.0.1.wait_timeout_while(state, limit, running).unwrap().1.timed_out(),
        }
    }
}

/// What `run` needs; the host never reads the environment.
#[derive(Clone, Debug)]
pub struct HostConfig {
    /// `places.runtime`: an existing folder, 0700; the sockets are created in it.
    pub runtime: PathBuf,
    /// How long the shells run on after the loss of the owner's control connection, before the host ends them and
    /// returns; only a `Take` stops that clock. None, the default, ends them at the loss.
    pub orphan: Option<Duration>,
    /// The stop request; clone it before `run` to keep a copy.
    pub stop: StopHandle,
    /// The user id a peer must have; `None` = the host's own user.
    pub peer_uid: Option<u32>,
    /// A host that got no owner within this time removes its socket and returns.
    pub first_owner_wait: Duration,
    /// Called once by `run`, on its thread, after the host has marked itself as ending (the owner's loss, a stop, the
    /// end of `first_owner_wait`) and before it shuts a connection or removes its socket, holding no lock. A test
    /// holds the host there.
    pub on_ending: Option<EndingHook>,
    /// What the host's shells are started with, after their own: a PowerShell of a test must be told to keep no
    /// history, and the thread that starts it is the host's.
    #[cfg(feature = "test-support")]
    pub shell_arguments: Vec<String>,
}

/// See `HostConfig::on_ending`.
#[derive(Clone)]
pub struct EndingHook(pub Arc<dyn Fn() + Send + Sync>);

impl std::fmt::Debug for EndingHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("EndingHook")
    }
}

/// Whether the longest socket name of a host fits the system's limit of a socket path under the folder `runtime`.
pub fn socket_fits(runtime: &Path) -> bool {
    os::socket_fits(runtime)
}

/// Starts `helper` detached (no standard stream of the caller, a session or process group of its own) as
/// `helper --runtime <runtime>`, which runs the host there, so its socket is `terminal-host-<helper pid>-<n>`.
/// `env` is added to the helper's inherited environment; production passes none. `HostLink::start` waits for it.
pub fn spawn(helper: &Path, runtime: &Path, env: &[(String, String)]) -> io::Result<HelperProcess> {
    os::spawn_detached(helper, runtime, env)
}

/// What keeps the helper at `path` (a link is followed) from being run; its metadata alone is read.
pub fn helper_problem(path: &Path) -> Option<HelperProblem> {
    os::helper_problem(path)
}

/// The start of the name of a socket that the process `pid` hosts; a number follows.
pub(crate) fn socket_prefix(pid: u32) -> String {
    format!("{SOCKET_NAME_START}{pid}-")
}

/// The process that hosts the socket at `path`, as its name says.
fn socket_pid(path: &Path) -> Option<u32> {
    let numbers = path.file_name()?.to_str()?.strip_prefix(SOCKET_NAME_START)?;
    numbers.split_once('-')?.0.parse().ok()
}

impl HostConfig {
    pub fn new(runtime: impl Into<PathBuf>) -> HostConfig {
        HostConfig {
            runtime: runtime.into(),
            orphan: None,
            stop: StopHandle::new(),
            peer_uid: None,
            first_owner_wait: Duration::from_secs(10),
            on_ending: None,
            #[cfg(feature = "test-support")]
            shell_arguments: Vec::new(),
        }
    }
}

#[derive(Debug)]
pub enum HostError {
    /// Not returned by `run`.
    NotBuilt,
    /// A system call of the host failed (socket, folder).
    Io(String),
    /// The runtime folder is not one the host may listen in; the reason.
    Runtime(String),
    /// This system has no terminal host.
    Unsupported,
}

impl std::fmt::Display for HostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HostError::NotBuilt => f.write_str("the host is not built"),
            HostError::Io(reason) => f.write_str(reason),
            HostError::Runtime(reason) => write!(f, "the runtime folder cannot be used: {reason}"),
            HostError::Unsupported => f.write_str("not supported on this system"),
        }
    }
}

impl std::error::Error for HostError {}

impl From<RuntimeFault> for HostError {
    fn from(fault: RuntimeFault) -> HostError {
        match fault {
            RuntimeFault::Unfit(reason) => HostError::Runtime(reason),
            RuntimeFault::Unsupported => HostError::Unsupported,
        }
    }
}

/// Removes the socket a dead host left: a socket of this user that refuses a connection and whose process, named in
/// it, is gone or is this one. A refusal alone proves nothing: macOS refuses also when a living host's queue of
/// waiting connections is full. Anything else stays.
pub(crate) fn remove_dead_socket(path: &Path) {
    let refused = |error: io::Error| error.kind() == io::ErrorKind::ConnectionRefused;
    if is_own_socket(path)
        && Stream::connect(path).err().is_some_and(refused)
        && socket_pid(path).is_some_and(is_self_or_gone)
    {
        // An error leaves the file, and the next bind says so.
        let _ = std::fs::remove_file(path);
    }
}

/// Makes SIGTERM and SIGHUP request `stop`; on a system without them it answers `Ok` and does nothing. With
/// `hard_end`, a process that is still there that long after the first of them ends at once, with no clean-up: for a
/// program that is nothing but its host.
pub fn stop_on_signals(stop: &StopHandle, hard_end: Option<Duration>) -> io::Result<()> {
    let stop = stop.clone();
    on_stop_signals(move || stop.request(), hard_end)
}

/// Lets the process hold the open files of a full host; the helper's `main` asks for it before `run`.
pub fn raise_open_files() {
    os::raise_open_files();
}

/// Serve until the last shell has ended with no window attached, until no window took ownership within
/// `config.first_owner_wait`, until the shells were without an owner for `config.orphan`, or until `config.stop` is
/// requested (then the shells end first). Blocks.
pub fn run(config: HostConfig) -> Result<(), HostError> {
    check_runtime(&config.runtime)?;
    let io_error = |error: io::Error| HostError::Io(error.to_string());
    let pid = std::process::id();
    let number = SOCKETS.fetch_add(1, Ordering::Relaxed);
    let path = config.runtime.join(format!("{}{number}", socket_prefix(pid)));
    let mark = config.orphan.map(|_| mark::path(&config.runtime, pid, number));
    // Before the bind, so that a pair that fails leaves no socket name, and before `inheritance_lock` is taken, which
    // it takes itself on Windows.
    let (stopped, stop) = os::pair_in(&config.runtime).map_err(io_error)?;
    remove_dead_socket(&path);
    mark::remove_all_of(&config.runtime, pid).map_err(io_error)?;
    let listener = Listener::bind(&path).map_err(io_error)?;
    let bound = file_identity(&path);
    let shared = Arc::new(Shared {
        registry: Mutex::new(Registry::default()),
        emptied: Condvar::new(),
        stop: config.stop,
        uid: config.peer_uid.unwrap_or_else(own_uid),
        orphan: config.orphan,
        mark,
        connections: Mutex::new(HashMap::new()),
        next_connection: AtomicU64::new(0),
        #[cfg(feature = "test-support")]
        shell_arguments: config.shell_arguments,
    });
    listener.set_nonblocking(true).map_err(io_error)?;
    // Keeps the socket's inode after the accepting thread has ended, until the file is removed.
    let _held = listener.try_clone().map_err(io_error)?;
    let accepting = shared.clone();
    let accept = std::thread::spawn(move || accepting.accept(&listener, &stopped));
    let first_owner = Instant::now() + config.first_owner_wait;
    let mut wait = shared.registry().time_left(first_owner, config.orphan);
    // The last look for an owner and the mark are one step: an `Open` or a `Take` comes before both or finds the host
    // ending.
    let mut registry = loop {
        let woken = shared.stop.wait(wait);
        let registry = shared.registry();
        wait = registry.time_left(first_owner, config.orphan);
        if woken || wait.is_some_and(|left| left.is_zero()) {
            break registry;
        }
    };
    registry.mark_ending();
    shared.end_shells(registry, None);
    if let Some(EndingHook(hook)) = &config.on_ending {
        hook();
    }
    // Longer than the 2 s after which what did not hang up is killed; past it `run` returns all the same.
    drop(shared.emptied.wait_timeout_while(shared.registry(), STOP_LIMIT, |registry| !registry.is_empty()));
    // Not by a connect to `path`: the file may be gone, or another's by now.
    // An error means the accepting thread has gone already.
    let _ = stop.shutdown(Shutdown::Both);
    let _ = accept.join();
    // Before the connections go, so that no link finds a dead socket to remove first.
    // Only the file this host bound, whose inode `_held` still holds: the name may be another's by now.
    let removed = if file_identity(&path) == bound { std::fs::remove_file(&path) } else { Ok(()) };
    shared.unmark();
    shared.close_connections();
    match removed {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(io_error(error)),
        _ => Ok(()),
    }
}

#[cfg(test)]
#[path = "host_tests.rs"]
mod tests;

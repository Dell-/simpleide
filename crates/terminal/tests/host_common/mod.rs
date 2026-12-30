//! Test utilities of the in-process host tests: a host on a thread with its own runtime folder, a control and a
//! data client built on `terminal::protocol`, and the guard that leaves no process behind.
#![allow(dead_code)]

pub mod owner;
mod process;
pub mod replay;

pub use process::{pid_alive, state};

use std::cell::{Cell, RefCell};
use std::fmt::Debug;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tempfile::TempDir;
use terminal::host::{self, HostConfig, StopHandle};
use terminal::protocol::{Message, PROTOCOL, ProtocolError, Role, SessionInfo, decode, encode};
use terminal::{HostLink, Size};

pub const LIMIT: Duration = Duration::from_secs(10);
/// For a command whose output is megabytes: 900000 lines take about 10 s through the host, so `LIMIT` is no bound for it.
pub const BIG_OUTPUT_LIMIT: Duration = Duration::from_secs(60);

/// A host running on its own thread; dropping it stops it and checks that it and every tracked process are gone.
pub struct Host {
    pub stop: StopHandle,
    pub runtime: TempDir,
    thread: RefCell<Option<JoinHandle<()>>>,
    done: Receiver<Result<(), String>>,
    result: RefCell<Option<Result<(), String>>>,
    pids: RefCell<Vec<u32>>,
    /// The number of the connection that owns the shells, as the last `Open` or `Take` of a test made it: what a
    /// data connection names.
    pub owner: Cell<u64>,
}

impl Host {
    pub fn start() -> Host {
        Host::start_with(|_| {})
    }

    pub fn start_with(adjust: impl FnOnce(&mut HostConfig)) -> Host {
        // This host runs in the test process, and macOS starts one with too few files for the tests with many shells.
        host::raise_open_files();
        // The host listens only in a folder nobody else can enter; a plain temporary folder follows the umask.
        let runtime = tempfile::Builder::new().permissions(std::fs::Permissions::from_mode(0o700)).tempdir().unwrap();
        let mut config = HostConfig::new(runtime.path());
        adjust(&mut config);
        let stop = config.stop.clone();
        let (tx, done) = channel();
        let thread = std::thread::spawn(move || {
            let _ = tx.send(host::run(config).map_err(|e| format!("{e:?}")));
        });
        Host {
            stop,
            runtime,
            thread: RefCell::new(Some(thread)),
            done,
            result: RefCell::new(None),
            pids: RefCell::new(Vec::new()),
            owner: Cell::new(0),
        }
    }

    /// The host's listening socket: `terminal-host-<pid>-<n>` in the runtime folder.
    pub fn socket(&self) -> PathBuf {
        let prefix = format!("terminal-host-{}-", std::process::id());
        let started = Instant::now();
        loop {
            let found = std::fs::read_dir(self.runtime.path())
                .unwrap()
                .filter_map(|e| e.ok())
                .find(|e| e.file_name().to_str().is_some_and(|name| name.starts_with(&prefix)));
            if let Some(entry) = found {
                return entry.path();
            }
            self.assert_running("a socket in the runtime folder");
            assert!(started.elapsed() < LIMIT, "no terminal-host-<pid>-<n> socket appeared");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn connect(&self) -> UnixStream {
        self.once_listening(|socket| UnixStream::connect(socket))
    }

    pub fn link(&self) -> Arc<HostLink> {
        let connect = |socket: &Path| HostLink::connect(socket, std::process::id(), Instant::now() + LIMIT);
        Arc::new(self.once_listening(connect))
    }

    /// The socket's file is there from the bind, a moment before the host listens: `reach` is tried until it does.
    fn once_listening<T, E: Debug>(&self, reach: impl Fn(&Path) -> Result<T, E>) -> T {
        let path = self.socket();
        let started = Instant::now();
        loop {
            match reach(&path) {
                Ok(reached) => return reached,
                Err(e) => {
                    assert!(started.elapsed() < LIMIT, "cannot connect to the host: {e:?}");
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        }
    }

    fn poll_result(&self, wait: Duration) -> bool {
        if self.result.borrow().is_some() {
            return true;
        }
        match self.done.recv_timeout(wait) {
            Ok(result) => {
                *self.result.borrow_mut() = Some(result);
                true
            }
            Err(_) => false,
        }
    }

    fn assert_running(&self, what: &str) {
        if self.poll_result(Duration::ZERO) {
            panic!("host::run returned {:?} before {what}", self.result.borrow());
        }
    }

    /// `run` has returned (`Ok`) within `within`.
    pub fn finished_within(&self, within: Duration) -> bool {
        self.poll_result(within) && matches!(*self.result.borrow(), Some(Ok(())))
    }

    /// `run` is still serving after `for_`: the negative half of a lifetime test (bounded, never waits on echo).
    pub fn still_running_after(&self, for_: Duration) -> bool {
        !self.poll_result(for_)
    }

    /// Register a process (shell or child) that must be gone when the host is.
    pub fn track(&self, pid: u32) {
        self.pids.borrow_mut().push(pid);
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.stop.request();
        let ended = self.poll_result(LIMIT);
        let panicking = std::thread::panicking();
        if ended && let Some(t) = self.thread.borrow_mut().take() {
            let _ = t.join();
        }
        let leftovers: Vec<u32> =
            self.pids.borrow().iter().copied().filter(|p| !wait_dead(*p, Duration::from_secs(5))).collect();
        for pid in &leftovers {
            let _ = std::process::Command::new("kill").args(["-KILL", &pid.to_string()]).status();
        }
        if !panicking {
            assert!(ended, "the host did not return within {LIMIT:?} of a stop");
            assert!(leftovers.is_empty(), "processes left behind: {leftovers:?}");
        }
    }
}

pub fn wait_dead(pid: u32, within: Duration) -> bool {
    let started = Instant::now();
    while pid_alive(pid) {
        if started.elapsed() > within {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

/// `set_read_timeout`, but for the `EINVAL` macOS answers once the peer has closed: such a socket never blocks.
pub fn read_limit(stream: &UnixStream, limit: Duration) {
    if let Err(error) = stream.set_read_timeout(Some(limit)) {
        let closed = cfg!(target_os = "macos") && error.raw_os_error() == Some(rustix::io::Errno::INVAL.raw_os_error());
        assert!(closed, "no read limit: {error}");
    }
}

/// A control connection (one per window).
pub struct Control {
    stream: UnixStream,
    buf: Vec<u8>,
    /// The last message sent and the last one read, for the panic of a wait that ends without one.
    last: [Option<String>; 2],
    /// The host's number of this connection, from `HostHello`.
    pub connection: u64,
}

impl Control {
    pub fn raw(stream: UnixStream) -> Control {
        read_limit(&stream, Duration::from_millis(50));
        Control { stream, buf: Vec::new(), last: [None, None], connection: 0 }
    }

    /// Connect and say `Hello`; the host's answer is checked.
    pub fn open(host: &Host, role: Role) -> Control {
        let mut control = Control::raw(host.connect());
        control.send(&Message::Hello { protocol: PROTOCOL, role });
        match control.next() {
            Some(Message::HostHello { protocol, connection }) => {
                assert_eq!(protocol, PROTOCOL);
                control.connection = connection;
            }
            other => panic!("expected HostHello, got {other:?}"),
        }
        if role == Role::Open {
            host.owner.set(control.connection);
        }
        control
    }

    pub fn send(&mut self, message: &Message) {
        self.last[0] = Some(format!("{message:?}"));
        self.send_bytes(&encode(message).unwrap());
    }

    /// A send that may fail (the host may already have closed a refused peer).
    pub fn try_send(&mut self, message: &Message) -> bool {
        self.stream.write_all(&encode(message).unwrap()).is_ok()
    }

    pub fn send_bytes(&mut self, bytes: &[u8]) {
        self.stream.write_all(bytes).expect("the host takes the frame");
    }

    /// The next message; `None` once the host closed the connection. Panics after `LIMIT` of silence.
    pub fn next(&mut self) -> Option<Message> {
        let started = Instant::now();
        loop {
            match decode(&self.buf) {
                Ok((message, used)) => {
                    self.buf.drain(..used);
                    self.last[1] = Some(format!("{message:?}"));
                    return Some(message);
                }
                Err(ProtocolError::Truncated) => {}
                Err(e) => panic!("the host sent a bad frame: {e:?}"),
            }
            let mut chunk = [0u8; 4096];
            match self.stream.read(&mut chunk) {
                Ok(0) => return None,
                Ok(n) => self.buf.extend_from_slice(&chunk[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted
                    ) =>
                {
                    let [sent, read] = &self.last;
                    let load = || std::fs::read_to_string("/proc/loadavg").unwrap_or_default();
                    assert!(
                        started.elapsed() < LIMIT,
                        "timed out waiting for a message; last sent {sent:?}, last read {read:?}, load {}",
                        load()
                    );
                }
                Err(_) => return None,
            }
        }
    }

    /// Messages until `pick` takes one (others, such as `Exited` of another session, are skipped).
    pub fn wait_for<T>(&mut self, what: &str, mut pick: impl FnMut(&Message) -> Option<T>) -> T {
        loop {
            match self.next() {
                Some(message) => {
                    if let Some(found) = pick(&message) {
                        return found;
                    }
                }
                None => panic!("the connection closed while waiting for {what}"),
            }
        }
    }

    /// True once the host has closed the connection (any other message is skipped); bounded by `LIMIT`.
    pub fn closed_by_host(&mut self) -> bool {
        let started = Instant::now();
        while started.elapsed() < LIMIT {
            let mut chunk = [0u8; 4096];
            match self.stream.read(&mut chunk) {
                Ok(0) => return true,
                Ok(_) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted
                    ) => {}
                Err(_) => return true,
            }
        }
        false
    }

    /// `Spawn` a `/bin/sh` of `session` in `folder` with the test's temporary HOME `home` and wait for `Spawned`.
    pub fn spawn(&mut self, session: u32, folder: &std::path::Path, home: Vec<(String, String)>) {
        self.send(&spawn_message(session, "/bin/sh", folder, home));
        self.wait_for("Spawned", |m| matches!(m, Message::Spawned { session: s, .. } if *s == session).then_some(()));
    }

    pub fn sessions(&mut self) -> Vec<SessionInfo> {
        self.send(&Message::AskSessions);
        self.wait_for("Sessions", |m| if let Message::Sessions(list) = m { Some(list.clone()) } else { None })
    }

    /// The shell pid of `session`, registered with the host guard.
    pub fn shell_pid(&mut self, host: &Host, session: u32) -> u32 {
        let pid = self.sessions().iter().find(|s| s.id == session).expect("the session is listed").shell_pid;
        host.track(pid);
        pid
    }
}

/// A terminal of `cols` x `lines` with cells of 8 x 17 pixels.
pub fn size(cols: u16, lines: u16) -> Size {
    Size { cols, lines, cell_width: 8, cell_height: 17 }
}

/// `home` is the test's temporary HOME (`temp_home_env`), added to the shell's variables.
pub fn spawn_message(session: u32, shell: &str, folder: &std::path::Path, home: Vec<(String, String)>) -> Message {
    let mut env = vec![("TERM".to_string(), "xterm-256color".to_string())];
    if let Ok(path) = std::env::var("PATH") {
        env.push(("PATH".into(), path));
    }
    env.extend(home);
    let folder = folder.to_str().unwrap().as_bytes().to_vec();
    Message::Spawn { session, shell: shell.into(), folder, env, size: size(80, 24) }
}

/// A data connection: the host's `Attached` frame, then raw bytes.
pub struct Data {
    stream: UnixStream,
    /// Every byte after the `Attached` frame.
    pub seen: Vec<u8>,
    cursor: usize,
    pub attached: Message,
}

impl Data {
    pub fn attach(host: &Host, session: u32) -> Data {
        let mut stream = host.connect();
        stream.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
        let owner = host.owner.get();
        stream.write_all(&encode(&Message::Data { session, owner }).unwrap()).unwrap();
        let mut buf = Vec::new();
        let started = Instant::now();
        let (attached, used) = loop {
            match decode(&buf) {
                Ok(frame) => break frame,
                Err(ProtocolError::Truncated) => {}
                Err(e) => panic!("bad first frame on a data connection: {e:?}"),
            }
            let mut chunk = [0u8; 4096];
            match stream.read(&mut chunk) {
                Ok(0) => panic!("the host closed the data connection before Attached"),
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted
                    ) =>
                {
                    assert!(started.elapsed() < LIMIT, "no Attached frame");
                }
                Err(e) => panic!("data connection failed: {e}"),
            }
        };
        assert!(matches!(attached, Message::Attached { session: s, .. } if s == session), "{attached:?}");
        Data { stream, seen: buf.split_off(used), cursor: 0, attached }
    }

    pub fn log_cut(&self) -> bool {
        matches!(self.attached, Message::Attached { log_cut: true, .. })
    }

    pub fn send(&mut self, text: &str) {
        self.stream.write_all(text.as_bytes()).expect("the host takes the typed bytes");
    }

    /// Read until `marker` appears after what was consumed so far; returns the bytes consumed up to and including it.
    /// A marker must be output-only text (`$((1+1))` computes it), never the echo of the typed command.
    pub fn read_until(&mut self, marker: &str, limit: Duration) -> Vec<u8> {
        let started = Instant::now();
        loop {
            if let Some(at) = find(&self.seen[self.cursor..], marker.as_bytes()) {
                let end = self.cursor + at + marker.len();
                let out = self.seen[self.cursor..end].to_vec();
                self.cursor = end;
                return out;
            }
            assert!(started.elapsed() < limit, "timed out waiting for {marker:?}; tail: {:?}", tail(&self.seen));
            let mut chunk = vec![0u8; 65536];
            match self.stream.read(&mut chunk) {
                Ok(0) => panic!("the data connection was closed while waiting for {marker:?}"),
                Ok(n) => self.seen.extend_from_slice(&chunk[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted
                    ) => {}
                Err(e) => panic!("data connection failed: {e}"),
            }
        }
    }

    /// True when the host closes this connection (EOF or an error) within `within`; other bytes are kept in `seen`.
    pub fn closed_within(&mut self, within: Duration) -> bool {
        let started = Instant::now();
        while started.elapsed() < within {
            let mut chunk = vec![0u8; 65536];
            match self.stream.read(&mut chunk) {
                Ok(0) => return true,
                Ok(n) => self.seen.extend_from_slice(&chunk[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted
                    ) => {}
                Err(_) => return true,
            }
        }
        false
    }

    /// Type `command` and wait for its output-only `marker`.
    pub fn run(&mut self, command: &str, marker: &str) -> String {
        self.run_within(command, marker, LIMIT)
    }

    /// `run` with its own time limit.
    pub fn run_within(&mut self, command: &str, marker: &str, limit: Duration) -> String {
        self.send(&format!("{command}\n"));
        String::from_utf8_lossy(&self.read_until(marker, limit)).into_owned()
    }

    /// The shell's own pid, from `echo tag=[$$]` (the typed echo has `$$`, so only the output matches).
    pub fn echo_pid(&mut self, tag: &str) -> u32 {
        let out = self.run(&format!("echo {tag}[$$]; echo {tag}-$((1+1))"), &format!("{tag}-2"));
        pid_after(&out, tag).unwrap_or_else(|| panic!("no {tag}[<pid>] in {out:?}"))
    }

    /// Start a foreground `sleep 1000` (an `exec` of a child shell) and return its pid.
    pub fn start_sleeper(&mut self, tag: &str) -> u32 {
        let out =
            self.run(&format!("sh -c 'echo {tag}[$$]; echo {tag}-$((1+1)); exec sleep 1000'"), &format!("{tag}-2"));
        pid_after(&out, tag).unwrap_or_else(|| panic!("no {tag}[<pid>] in {out:?}"))
    }
}

pub fn pid_after(text: &str, tag: &str) -> Option<u32> {
    let open = format!("{tag}[");
    text.match_indices(&open).find_map(|(at, _)| {
        let rest = &text[at + open.len()..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        (!digits.is_empty() && rest[digits.len()..].starts_with(']')).then(|| digits.parse().ok()).flatten()
    })
}

pub fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn tail(bytes: &[u8]) -> String {
    String::from_utf8_lossy(&bytes[bytes.len().saturating_sub(200)..]).into_owned()
}

pub fn own_uid() -> u32 {
    rustix::process::getuid().as_raw()
}

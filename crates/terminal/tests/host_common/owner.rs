//! Helpers of the owner rule's tests: scripts that hold a shell at a known point, raw connections
//! that stop reading, and the waits that tell that a side has got there.

use std::io::{Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

use terminal::protocol::{Message, PROTOCOL, Role, SessionInfo, decode, encode};

use super::{Control, Host, LIMIT, find, spawn_message};
use crate::temp_home::temp_home_env;

/// A test's own folder, which is also the HOME of its shells.
pub struct Folder(pub tempfile::TempDir);

impl Folder {
    pub fn new() -> Folder {
        Folder(tempfile::tempdir().unwrap())
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }

    /// An executable `sh` script of this folder, to be a session's shell.
    pub fn script(&self, name: &str, body: &str) -> String {
        let path = self.path().join(name);
        std::fs::write(&path, format!("#!/bin/sh\ncd '{}'\n{body}\n", self.path().display())).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        path.to_str().unwrap().into()
    }

    /// A script that outlives its hang-up: it notes the hang-up in `hup-<name>` and ends, with status 5, only when
    /// the file `go` is there. `ready-<name>` says that the trap is set. The note starts no program: on a busy PC
    /// that can outlast the 2 s before the kill.
    pub fn stubborn(&self, name: &str) -> String {
        let body =
            format!("trap ': >hup-{name}' HUP\ntouch ready-{name}\nwhile [ ! -e go ]; do sleep 0.02; done\nexit 5");
        self.script(name, &body)
    }

    pub fn touch(&self, name: &str) {
        std::fs::write(self.path().join(name), "").unwrap();
    }

    pub fn read(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.path().join(name)).unwrap_or_default()
    }

    pub fn wait_file(&self, name: &str) {
        wait_until(&format!("the file {name}"), || self.path().join(name).exists());
    }
}

/// Bounded by `LIMIT`.
pub fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < LIMIT, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The host has reaped the process, so it has seen the shell's end (a zombie still counts as not reaped).
pub fn wait_reaped(pid: u32) {
    wait_until("the shell to be reaped", || !Path::new(&format!("/proc/{pid}")).exists());
}

/// The process sleeps for 300 ms on end: a flooding program is then blocked on a terminal nobody takes from.
pub fn wait_blocked(pid: u32) {
    let mut since = Instant::now();
    wait_until("the program to block", || {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        let state = stat.rsplit(')').next().and_then(|rest| rest.trim().chars().next());
        if state != Some('S') {
            since = Instant::now();
        }
        since.elapsed() > Duration::from_millis(300)
    });
}

/// Writes `chunk` again and again until the peer has taken nothing for 300 ms: both its buffers and ours are full.
pub fn fill(stream: &mut UnixStream, chunk: &[u8]) {
    stream.set_nonblocking(true).unwrap();
    let started = Instant::now();
    let mut stuck = Instant::now();
    let mut rest = chunk;
    while stuck.elapsed() < Duration::from_millis(300) {
        assert!(started.elapsed() < LIMIT, "the host never stopped taking bytes");
        match stream.write(rest) {
            Ok(written) => {
                rest = &rest[written..];
                if rest.is_empty() {
                    rest = chunk;
                }
                stuck = Instant::now();
            }
            Err(_) => std::thread::sleep(Duration::from_millis(10)),
        }
    }
    stream.set_nonblocking(false).unwrap();
}

/// Whole frames of `message`, many in one buffer.
pub fn many(message: &Message, count: usize) -> Vec<u8> {
    encode(message).unwrap().repeat(count)
}

/// A data connection that has sent its `Data` frame and reads only when the test says so.
pub fn raw_data(host: &Host, session: u32, owner: u64) -> UnixStream {
    let mut stream = host.connect();
    stream.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
    stream.write_all(&encode(&Message::Data { session, owner }).unwrap()).unwrap();
    stream
}

/// Reads exactly the `Attached` frame of `session` and leaves every byte after it unread.
pub fn read_attached(stream: &mut UnixStream, session: u32) {
    stream.set_read_timeout(Some(LIMIT)).unwrap();
    let mut frame = vec![0; 4];
    stream.read_exact(&mut frame).expect("an Attached frame");
    let length = u32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]) as usize;
    frame.resize(4 + length, 0);
    stream.read_exact(&mut frame[4..]).expect("the whole Attached frame");
    let (message, _) = decode(&frame).expect("a good frame");
    assert!(matches!(message, Message::Attached { session: s, .. } if s == session), "{message:?}");
}

/// Everything the host sends until it closes the connection or `marker` is there; panics after `LIMIT`.
pub fn read_to(stream: &mut UnixStream, marker: Option<&str>) -> Vec<u8> {
    stream.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
    let started = Instant::now();
    let mut seen = Vec::new();
    loop {
        assert!(started.elapsed() < LIMIT, "neither {marker:?} nor the end after {} bytes", seen.len());
        let mut chunk = [0u8; 65536];
        match stream.read(&mut chunk) {
            Ok(0) => return seen,
            Ok(count) => {
                seen.extend_from_slice(&chunk[..count]);
                let tail = &seen[seen.len().saturating_sub(count + 64)..];
                if marker.is_some_and(|marker| find(tail, marker.as_bytes()).is_some()) {
                    return seen;
                }
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => return seen,
        }
    }
}

/// Closes a client's side and waits until the host has closed its own, so that it has finished with the connection.
pub fn close_and_wait(stream: &mut UnixStream) {
    stream.shutdown(Shutdown::Write).unwrap();
    read_to(stream, None);
}

impl Control {
    /// The socket, for a test that writes or reads it by itself.
    pub fn stream(&mut self) -> &mut UnixStream {
        &mut self.stream
    }

    /// `Spawn` the script `shell` as `session` and wait for `Spawned`; its pid, tracked by the host's guard.
    pub fn start_script(&mut self, host: &Host, session: u32, folder: &Folder, shell: &str) -> u32 {
        self.send(&spawn_message(session, shell, folder.path(), temp_home_env(folder.path())));
        let pid = self.wait_for("Spawned", |m| match m {
            Message::Spawned { session: s, shell_pid } if *s == session => Some(*shell_pid),
            _ => None,
        });
        host.track(pid);
        pid
    }

    /// `/bin/sh` of `session` in `folder`, its pid tracked.
    pub fn start_sh(&mut self, host: &Host, session: u32, folder: &Folder) -> u32 {
        self.spawn(session, folder.path(), temp_home_env(folder.path()));
        self.shell_pid(host, session)
    }

    /// `Take`: the `Sessions` that answers it is the first frame after it.
    pub fn take(&mut self, host: &Host) -> Vec<SessionInfo> {
        self.send(&Message::Take);
        match self.next() {
            Some(Message::Sessions(list)) => {
                host.owner.set(self.connection);
                list
            }
            other => panic!("the first frame after Take must be Sessions, got {other:?}"),
        }
    }

    /// The next `Exited`, whatever else comes before it.
    pub fn exited(&mut self) -> (u32, i32) {
        self.wait_for("Exited", |m| match m {
            Message::Exited { session, status } => Some((*session, *status)),
            _ => None,
        })
    }

    /// Nothing at all arrives for `for_`, and the connection stays.
    pub fn silent_for(&mut self, for_: Duration) {
        let started = Instant::now();
        while started.elapsed() < for_ {
            let mut chunk = [0u8; 4096];
            match self.stream.read(&mut chunk) {
                Ok(0) => panic!("the host closed the connection"),
                Ok(count) => self.buf.extend_from_slice(&chunk[..count]),
                Err(_) => {}
            }
        }
        assert!(self.buf.is_empty(), "the host sent {:?}", decode(&self.buf));
    }

    /// The host closes the connection and has sent nothing but (maybe) its `HostHello`.
    pub fn closed_without_a_word(&mut self) {
        loop {
            match self.next() {
                Some(Message::HostHello { .. }) => {}
                None => return,
                Some(other) => panic!("expected the connection's end, got {other:?}"),
            }
        }
    }

    /// Says `Hello` without waiting for the answer.
    pub fn hello(host: &Host, role: Role) -> Control {
        let mut control = Control::raw(host.connect());
        control.try_send(&Message::Hello { protocol: PROTOCOL, role });
        control
    }
}

/// The session ids of a list, in order.
pub fn ids(list: &[SessionInfo]) -> Vec<u32> {
    let mut ids: Vec<u32> = list.iter().map(|info| info.id).collect();
    ids.sort_unstable();
    ids
}

/// The file name of the host's socket.
pub fn socket_name(host: &Host) -> String {
    host.socket().file_name().unwrap().to_str().unwrap().into()
}

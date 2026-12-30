//! The limits of the host and its own life: no owner, a left-over socket, the first frame, the
//! counts, a question it cannot answer and the longest socket path.
#![cfg(unix)]

mod host_common;
mod temp_home;

use std::io::{Read, Write};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use host_common::owner::{Folder, ids, raw_data, read_attached, wait_until};
use host_common::{Control, Host, LIMIT, read_limit, spawn_message};
use temp_home::temp_home_env;
use terminal::Running;
use terminal::host::{self, HostConfig, HostError, socket_fits};
use terminal::protocol::{Message, NotStartedReason, PROTOCOL, Role, encode};

/// The host's limit for the first frame of a connection.
const FIRST_FRAME: Duration = Duration::from_secs(2);

/// Whether the host ends the connection within `within`; what it sends is dropped.
fn closed_within(stream: &mut UnixStream, within: Duration) -> bool {
    read_limit(stream, Duration::from_millis(20));
    let started = Instant::now();
    let mut chunk = [0; 256];
    while started.elapsed() < within {
        match stream.read(&mut chunk) {
            Ok(0) => return true,
            Ok(_) => {}
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => return true,
        }
    }
    false
}

// Bug caught: a helper left for ever by an app that died during the start.
#[test]
fn a_host_that_gets_no_owner_in_time_returns_and_removes_its_socket() {
    for visitor in [None, Some(Role::Inspect), Some(Role::Attach)] {
        let host = Host::start_with(|config| config.first_owner_wait = Duration::from_secs(1));
        let socket = host.socket();
        let _visitor = visitor.map(|role| Control::open(&host, role));
        assert!(host.finished_within(Duration::from_secs(5)), "{visitor:?}: still running without an owner");
        assert!(!socket.exists(), "{visitor:?}: the socket is left");
    }
    let host = Host::start_with(|config| config.first_owner_wait = Duration::from_secs(1));
    let _owner = Control::open(&host, Role::Open);
    assert!(host.still_running_after(Duration::from_secs(3)), "a host with an owner ended");
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    Stop,
    OwnersLoss,
    NoOwner,
}

// Bug caught: a host that never exits, or a stop that hangs in the wait for a client that has already left.
#[test]
fn a_host_that_clients_reach_and_leave_at_once_returns_and_removes_its_socket() {
    for end in [End::Stop, End::OwnersLoss, End::NoOwner] {
        let host = Host::start_with(|config| {
            if end == End::NoOwner {
                config.first_owner_wait = Duration::from_secs(1);
            }
        });
        let socket = host.socket();
        let owner = (end != End::NoOwner).then(|| Control::open(&host, Role::Open));
        let over = AtomicBool::new(false);
        let (stayed, returned) = std::thread::scope(|scope| {
            scope.spawn(|| {
                while !over.load(Ordering::SeqCst) {
                    drop(UnixStream::connect(&socket));
                }
            });
            let stayed = host.still_running_after(Duration::from_millis(500));
            match end {
                End::Stop => host.stop.request(),
                End::OwnersLoss => drop(owner),
                End::NoOwner => {}
            }
            let returned = host.finished_within(Duration::from_secs(5));
            over.store(true, Ordering::SeqCst);
            (stayed, returned)
        });
        assert!(stayed, "{end:?}: the clients that left ended the host");
        assert!(returned, "{end:?}: the host did not return");
        assert!(!socket.exists(), "{end:?}: the socket is left");
    }
}

/// More names than the hosts this test binary starts, so that the next host's name is among them.
const NAMES: usize = 200;

fn private_folder() -> tempfile::TempDir {
    tempfile::Builder::new().permissions(std::fs::Permissions::from_mode(0o700)).tempdir().unwrap()
}

fn host_names(folder: &Path) -> Vec<PathBuf> {
    (0..NAMES).map(|n| folder.join(format!("terminal-host-{}-{n}", std::process::id()))).collect()
}

/// `bind` also listens: the socket appears under `name` only when nobody listens on it any more.
fn leave_a_dead_socket(name: &Path) {
    let before = name.with_file_name("bound");
    drop(UnixListener::bind(&before).unwrap());
    std::fs::rename(before, name).unwrap();
}

// Bug caught: a start that fails for ever after a killed host.
#[test]
fn a_dead_socket_under_the_hosts_name_is_removed_and_the_host_starts() {
    let folder = private_folder();
    for name in host_names(folder.path()) {
        leave_a_dead_socket(&name);
    }
    let config = HostConfig::new(folder.path());
    let stop = config.stop.clone();
    let (tx, done) = channel();
    std::thread::spawn(move || tx.send(host::run(config).map_err(|e| format!("{e:?}"))));
    wait_until("a host that listens", || {
        if let Ok(result) = done.try_recv() {
            panic!("the host did not start: {result:?}");
        }
        host_names(folder.path()).iter().any(|name| UnixStream::connect(name).is_ok())
    });
    stop.request();
    assert_eq!(done.recv_timeout(LIMIT), Ok(Ok(())));
}

// Bug caught: a host that deletes another's file or takes the place of a running host.
#[test]
fn a_file_a_link_or_a_live_socket_under_the_hosts_name_is_left_and_the_start_fails() {
    let elsewhere = private_folder();
    let dead = elsewhere.path().join("dead");
    leave_a_dead_socket(&dead);
    type Plant<'a> = Box<dyn Fn(&Path) -> Option<UnixListener> + 'a>;
    let plants: [(&str, Plant); 3] = [
        (
            "a regular file",
            Box::new(|name| {
                std::fs::write(name, "keep").unwrap();
                None
            }),
        ),
        (
            "a link to a dead socket",
            Box::new(|name| {
                symlink(&dead, name).unwrap();
                None
            }),
        ),
        ("a socket that answers", Box::new(|name| Some(UnixListener::bind(name).unwrap()))),
    ];
    for (what, plant) in plants {
        let folder = private_folder();
        let _listeners: Vec<_> = host_names(folder.path()).iter().map(|name| plant(name)).collect();
        let config = HostConfig::new(folder.path());
        let (tx, done) = channel();
        std::thread::spawn(move || tx.send(host::run(config).is_err()));
        assert_eq!(done.recv_timeout(LIMIT), Ok(true), "{what}: the start did not fail");
        let left = host_names(folder.path()).iter().filter(|name| name.symlink_metadata().is_ok()).count();
        assert_eq!(left, NAMES, "{what}: removed");
    }
}

// Bug caught: threads and memory without a bound; and the limit ending the owner's idle connection, and
// every shell with it.
#[test]
fn a_connection_without_a_whole_first_frame_is_closed_and_an_idle_owner_stays() {
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    owner.start_sh(&host, 1, &folder);
    let silent_since = Instant::now();

    let mut long = host.connect();
    long.write_all(&65u32.to_le_bytes()).unwrap();
    assert!(closed_within(&mut long, Duration::from_secs(1)), "a first frame of 65 bytes is waited for");

    let mut partial = host.connect();
    partial.write_all(&[6, 0, 0]).unwrap();
    let mut slow = host.connect();
    let hello = encode(&Message::Hello { protocol: PROTOCOL, role: Role::Open }).unwrap();
    let started = Instant::now();
    // A byte a second: a bound for each read alone never ends it.
    let closed = hello
        .iter()
        .take(8)
        .any(|byte| slow.write_all(&[*byte]).is_err() || closed_within(&mut slow, Duration::from_secs(1)));
    assert!(closed, "a peer that sends a byte a second is served for {:?}", started.elapsed());
    assert!(closed_within(&mut partial, LIMIT), "three of the four length bytes");

    std::thread::sleep((FIRST_FRAME * 3).saturating_sub(silent_since.elapsed()));
    owner.start_sh(&host, 2, &folder);
    assert_eq!(ids(&owner.sessions()), [1, 2]);
}

const SESSIONS: u32 = 128;
const CONNECTIONS: usize = 256;

/// A data connection of `session` that has got its `Attached`.
fn attached(host: &Host, session: u32, owner: u64) -> UnixStream {
    let mut stream = raw_data(host, session, owner);
    read_attached(&mut stream, session);
    stream
}

// Bug caught: a host whose socket file is gone never returns, and its helper stays as an idle process.
#[test]
fn a_host_whose_socket_file_is_gone_still_returns() {
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    owner.start_sh(&host, 1, &folder);
    std::fs::remove_file(host.socket()).unwrap();
    drop(owner);
    assert!(host.finished_within(LIMIT), "the host did not return");
}

// Bug caught: a host that removes, at its end, whatever has taken its socket's name.
#[test]
fn a_socket_another_listens_on_under_the_hosts_name_is_left_at_the_end() {
    let host = Host::start();
    let _owner = Control::open(&host, Role::Open);
    let socket = host.socket();
    std::fs::remove_file(&socket).unwrap();
    let _other = UnixListener::bind(&socket).unwrap();
    host.stop.request();
    assert!(host.finished_within(LIMIT), "the host did not return");
    assert!(UnixStream::connect(&socket).is_ok(), "the other's socket is gone");
}

/// What a process may hold open unless someone raises it, the host as the app starts it.
const DEFAULT_OPEN_FILES: usize = 1024;

/// The test holds the clients' ends beside the host's, and must reach the host's own bounds wherever it runs.
fn raise_open_files() {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
    let limit = getrlimit(Resource::Nofile);
    // macOS refuses a soft limit above its `OPEN_MAX`, an unlimited one too.
    const OPEN_MAX: u64 = 10240;
    let current = match limit.maximum {
        maximum if !cfg!(target_os = "macos") => maximum,
        maximum => Some(maximum.map_or(OPEN_MAX, |maximum| maximum.min(OPEN_MAX))),
    };
    setrlimit(Resource::Nofile, Rlimit { current, maximum: limit.maximum }).unwrap();
}

// Bugs caught: a host without bounds; a full host that a new window cannot take, and one that runs out
// of open files below its own counts.
#[test]
fn a_full_host_refuses_one_more_and_can_still_be_taken() {
    raise_open_files();
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    for session in 1..=SESSIONS {
        owner.start_script(&host, session, &folder, "/bin/sh");
    }
    owner.send(&spawn_message(SESSIONS + 1, "/bin/sh", folder.path(), temp_home_env(folder.path())));
    let answer = owner.wait_for("the answer to the 129th Spawn", |m| match m {
        Message::NotStarted { .. } | Message::Spawned { .. } => Some(m.clone()),
        _ => None,
    });
    assert_eq!(answer, Message::NotStarted { session: SESSIONS + 1, reason: NotStartedReason::Limit });

    let _former: Vec<_> = (1..=SESSIONS).map(|session| attached(&host, session, owner.connection)).collect();
    let mut visitors: Vec<_> =
        (1 + SESSIONS as usize..CONNECTIONS).map(|_| Control::open(&host, Role::Attach)).collect();
    assert!(Control::raw(host.connect()).closed_by_host(), "the 257th connection is served");
    // One open file of each connection is this test's own end.
    let held = std::fs::read_dir("/dev/fd").unwrap().count() - CONNECTIONS;
    assert!(held < DEFAULT_OPEN_FILES, "a full host holds {held} open files");

    visitors.pop();
    let mut taker = None;
    wait_until("a free connection", || {
        let mut control = Control::hello(&host, Role::Attach);
        if let Some(Message::HostHello { connection, .. }) = control.next() {
            control.connection = connection;
            taker = Some(control);
        }
        taker.is_some()
    });
    let mut taker = taker.unwrap();
    assert_eq!(ids(&taker.take(&host)), (1..=SESSIONS).collect::<Vec<_>>());
    let _new: Vec<_> = (1..=SESSIONS).map(|session| attached(&host, session, taker.connection)).collect();
}

// Bug caught: an asker that waits its bound for nothing, and a `Spawn` that gets no answer.
#[test]
fn an_unknown_session_and_a_repeated_spawn_are_answered() {
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    owner.send(&Message::AskRunning { session: 99, question: 7 });
    assert_eq!(owner.next(), Some(Message::Running { session: 99, question: 7, kind: Running::Unknown }));
    owner.send(&Message::AskFolders { session: 99, question: 8 });
    assert_eq!(owner.next(), Some(Message::Folders { session: 99, question: 8, folders: vec![] }));
    owner.start_sh(&host, 1, &folder);
    owner.send(&spawn_message(1, "/bin/sh", folder.path(), temp_home_env(folder.path())));
    let reason = owner.wait_for("NotStarted", |m| match m {
        Message::NotStarted { session: 1, reason } => Some(*reason),
        _ => None,
    });
    assert_eq!(reason, NotStartedReason::Other);
}

/// The longest path of a socket (`sun_path` less its closing zero), and the longest name a host gives its socket: the largest process id and a
/// count of up to three digits.
const PATH_LIMIT: usize = if cfg!(target_os = "macos") { 103 } else { 107 };
const LONGEST_NAME: &str = "terminal-host-4294967295-999";

/// A private folder under `base` whose path is `length` bytes long.
fn folder_of(base: &Path, length: usize) -> PathBuf {
    let name = "f".repeat(length - base.as_os_str().len() - 1);
    let folder = base.join(name);
    std::fs::create_dir(&folder).unwrap();
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).unwrap();
    folder
}

// Bug caught: the Terminal on, and every first terminal failing, in a deep runtime folder.
#[test]
fn a_folder_one_byte_too_deep_for_a_socket_is_said_to_be_and_refused() {
    let base = tempfile::tempdir().unwrap();
    let longest = PATH_LIMIT - 1 - LONGEST_NAME.len();
    let fits = folder_of(base.path(), longest);
    let over = folder_of(base.path(), longest + 1);
    assert!(socket_fits(&fits), "{} bytes", fits.as_os_str().len());
    assert!(!socket_fits(&over), "{} bytes", over.as_os_str().len());
    drop(UnixListener::bind(fits.join(LONGEST_NAME)).expect("the longest name binds at the limit"));
    assert!(UnixListener::bind(over.join(LONGEST_NAME)).is_err(), "the limit is the system's");
    let refused = host::run(HostConfig::new(&over));
    assert!(matches!(refused, Err(HostError::Runtime(_))), "{refused:?}");
}

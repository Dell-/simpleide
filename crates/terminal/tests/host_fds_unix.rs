//! A start and a take-over that run out of file descriptors part of the way: neither leaves a shell behind with no
//! tab, nor ends the shells it was to take. Each try allows one descriptor more than the last, until it succeeds.
//! The limit is the whole process's, so these tests have a binary of their own and take turns. And no shell of the
//! host is born with a socket.
#![cfg(unix)]

mod host_common;
mod temp_home;

use std::collections::VecDeque;
use std::fs::File;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use host_common::owner::*;
use host_common::{Control, Host, spawn_message};
use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
use temp_home::temp_home_env;
use terminal::protocol::{Message, Role};
use terminal::{HostLink, Palette, Rgb, Session, SessionConfig};

const TRIES: usize = 64;

fn alone() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The process can open `free` more files until this is dropped.
struct Scarce {
    limit: Rlimit,
    _filling: Vec<File>,
}

impl Scarce {
    fn new(free: usize) -> Scarce {
        let limit = getrlimit(Resource::Nofile);
        let open = std::fs::read_dir("/dev/fd").unwrap();
        let highest = open.filter_map(|fd| fd.unwrap().file_name().to_str()?.parse::<u64>().ok()).max().unwrap();
        let near = Rlimit { current: Some(highest + 1 + TRIES as u64), maximum: limit.maximum };
        setrlimit(Resource::Nofile, near).unwrap();
        let mut filling: Vec<File> = std::iter::from_fn(|| File::open("/dev/null").ok()).collect();
        filling.truncate(filling.len() - free);
        Scarce { limit, _filling: filling }
    }
}

impl Drop for Scarce {
    fn drop(&mut self) {
        setrlimit(Resource::Nofile, self.limit).unwrap();
    }
}

fn bound() -> Instant {
    Instant::now() + Duration::from_secs(1)
}

// Bug: the host's shell runs on with no tab when the window cannot set up the session that was to show it.
#[test]
fn a_start_that_fails_part_of_the_way_leaves_no_shell_in_the_host() {
    let _turn = alone();
    let host = Host::start();
    let folder = Folder::new();
    let link = host.link();
    let mut inspect = Control::open(&host, Role::Inspect);
    let grey = Rgb(0x80, 0x80, 0x80);
    let started = (0..TRIES).any(|free| {
        let config = SessionConfig {
            shell: "/bin/sh".into(),
            folder: folder.path().into(),
            size: host_common::size(80, 24),
            palette: Palette { ansi: [grey; 16], foreground: grey, background: Rgb(0, 0, 0) },
            host: Some(link.clone()),
            env: temp_home_env(folder.path()),
            deadline: Some(bound()),
        };
        let scarce = Scarce::new(free);
        let session = Session::start(config, |_| {});
        drop(scarce);
        if session.is_err() {
            wait_until(&format!("no shell after a start with {free} free files"), || inspect.sessions().is_empty());
        }
        session.is_ok()
    });
    assert!(started, "no start succeeded");
}

// Bug: the taker fails after its `Take`, so its connection's end is an owner's loss and every shell ends.
#[test]
fn a_take_over_that_fails_leaves_the_shells_with_their_owner() {
    let _turn = alone();
    let host = Host::start();
    let folder = Folder::new();
    let mut owner = Control::open(&host, Role::Open);
    owner.start_sh(&host, 1, &folder);
    let socket = host.socket();
    let name = socket.file_name().unwrap().to_str().unwrap();
    let adopted = (0..TRIES).any(|free| {
        let scarce = Scarce::new(free);
        let adopted = HostLink::adopt(host.runtime.path(), name, std::process::id(), bound(), &|| true);
        drop(scarce);
        if adopted.is_err() {
            owner.silent_for(Duration::from_millis(200));
            assert_eq!(ids(&owner.sessions()), [1], "after a take-over with {free} free files");
        }
        adopted.is_ok()
    });
    assert!(adopted, "no take-over succeeded");
}

/// Set in the process that keeps connecting: the host's socket.
const CONNECT_TO: &str = "SIMPLE_IDE_TEST_CONNECT_TO";

// Not a test of its own: without the variable it does nothing. With it, this binary is the client of the test below,
// in a process of its own so that every socket of the test's process is the host's.
#[test]
fn a_child_process_of_this_test() {
    let Some(socket) = std::env::var_os(CONNECT_TO) else { return };
    let started = Instant::now();
    let mut held = VecDeque::new();
    while started.elapsed() < Duration::from_secs(60) {
        held.extend(UnixStream::connect(&socket).ok());
        if held.len() > 32 {
            held.pop_front();
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

struct Kill(Child);

impl Drop for Kill {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The descriptors that each run of the looking script found to be sockets.
fn looks(folder: &Folder) -> Vec<String> {
    let files = std::fs::read_dir(folder.path()).unwrap().filter_map(Result::ok);
    let looked = files.filter(|file| file.file_name().to_string_lossy().starts_with("looked."));
    looked.map(|file| std::fs::read_to_string(file.path()).unwrap()).collect()
}

// Bug: a shell holds a connection of the host that another terminal's input passes through, and hands it on to what it
// starts, another user's program too.
#[test]
fn no_shell_has_a_socket_of_the_host_while_clients_keep_connecting() {
    const SHELLS: u32 = 50;
    let _turn = alone();
    let host = Host::start();
    let folder = Folder::new();
    let script = folder.script(
        "look",
        "n=0; while [ $n -lt 1024 ]; do [ -S /dev/fd/$n ] && echo $n; n=$((n+1)); done >found.$$\nmv found.$$ looked.$$",
    );
    let (socket, _other) = UnixStream::pair().unwrap();
    assert!(Command::new(&script).stdin(Stdio::from(OwnedFd::from(socket))).status().unwrap().success());
    assert_eq!(looks(&folder), ["0\n"], "the script does not see a socket it has");
    let mut owner = Control::open(&host, Role::Open);
    let _client = Kill(
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "a_child_process_of_this_test"])
            .env(CONNECT_TO, host.socket())
            .stdout(Stdio::null())
            .spawn()
            .unwrap(),
    );
    for session in 1..=SHELLS {
        owner.send(&spawn_message(session, &script, folder.path(), temp_home_env(folder.path())));
        owner.wait_for("Spawned", |m| matches!(m, Message::Spawned { .. }).then_some(()));
    }
    wait_until("every shell to have looked", || looks(&folder).len() == SHELLS as usize + 1);
    let held: Vec<String> = looks(&folder).into_iter().filter(|found| !found.is_empty()).collect();
    assert_eq!(held, ["0\n"], "shells were born with sockets");
}

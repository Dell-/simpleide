//! A start and a take-over that run out of file descriptors part of the way: neither leaves a shell behind with no
//! tab, nor ends the shells it was to take. Each try allows one descriptor more than the last, until it succeeds.
//! The limit is the whole process's, so these tests have a binary of their own and take turns. Linux (`/proc`).
#![cfg(target_os = "linux")]

mod host_common;
mod temp_home;

use std::fs::File;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use host_common::owner::*;
use host_common::{Control, Host};
use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
use temp_home::temp_home_env;
use terminal::protocol::Role;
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
        let open = std::fs::read_dir("/proc/self/fd").unwrap();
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
        let adopted = HostLink::adopt(host.runtime.path(), name, std::process::id(), bound());
        drop(scarce);
        if adopted.is_err() {
            owner.silent_for(Duration::from_millis(200));
            assert_eq!(ids(&owner.sessions()), [1], "after a take-over with {free} free files");
        }
        adopted.is_ok()
    });
    assert!(adopted, "no take-over succeeded");
}

//! Which socket a host that is gone left behind.

#![cfg(unix)]

use std::process::Command;
use std::time::Instant;

use super::*;
use crate::os::Listener;

// Bug: a socket that refuses taken for a dead one while the host that made it lives, which nobody can then
// reach again: macOS refuses a connection also when the queue of waiting ones is full.
#[test]
fn a_socket_that_refuses_goes_only_once_its_maker_is_gone_or_is_this_process() {
    let folder = tempfile::tempdir().unwrap();
    let refusing = |pid: u32| {
        let path = folder.path().join(format!("{}0", socket_prefix(pid)));
        drop(Listener::bind(&path).unwrap());
        // A shell that another test starts holds a copy of the listener until it runs its program.
        let asked = Instant::now();
        while Stream::connect(&path).is_ok() {
            assert!(asked.elapsed() < Duration::from_secs(10), "the closed socket still accepts");
            std::thread::sleep(Duration::from_millis(2));
        }
        path
    };
    let mut other = Command::new("sleep").arg("60").spawn().unwrap();
    let of_living = refusing(other.id());
    remove_dead_socket(&of_living);
    let stayed = of_living.exists();
    other.kill().unwrap();
    other.wait().unwrap();
    assert!(stayed, "the socket of a living process is removed");
    remove_dead_socket(&of_living);
    assert!(!of_living.exists(), "the socket of a process that has gone is left");
    let own = refusing(std::process::id());
    remove_dead_socket(&own);
    assert!(!own.exists(), "the socket of this process is left");
}

#[cfg(target_os = "macos")]
#[test]
fn the_socket_of_a_living_process_with_a_full_queue_stays() {
    raise_open_files();
    let folder = tempfile::tempdir().unwrap();
    let mut other = Command::new("sleep").arg("60").spawn().unwrap();
    let path = folder.path().join(format!("{}0", socket_prefix(other.id())));
    let _listener = Listener::bind(&path).unwrap();
    let waiting: Vec<_> = std::iter::from_fn(|| Stream::connect(&path).ok()).take(10_000).collect();
    let full = Stream::connect(&path).err().map(|error| error.kind());
    remove_dead_socket(&path);
    let stayed = path.exists();
    other.kill().unwrap();
    other.wait().unwrap();
    assert_eq!(full, Some(io::ErrorKind::ConnectionRefused), "{} connections wait", waiting.len());
    assert!(stayed);
}

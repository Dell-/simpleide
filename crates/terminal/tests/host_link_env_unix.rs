//! `host::spawn(helper, runtime, env)`: the pairs are added to the helper's inherited
//! environment, so the shells the helper's host starts get the test's temporary HOME. The helper is a stand-in script
//! that records its environment.
#![cfg(unix)]

mod temp_home;

use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use temp_home::temp_home_env;
use terminal::HostLink;

const LIMIT: Duration = Duration::from_secs(10);
const NAMES: [&str; 5] = ["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME"];

/// Script files are written and executed in this process: one at a time ("text file busy").
static SCRIPTS: Mutex<()> = Mutex::new(());

fn kill(pid: u32) {
    let _ = std::process::Command::new("kill").args(["-KILL", &pid.to_string()]).status();
}

/// Kills the recorded pid when the test ends, also by a failed assertion.
struct Killer(u32);

impl Drop for Killer {
    fn drop(&mut self) {
        kill(self.0);
    }
}

/// A folder only its owner may enter: `HostLink::start` refuses any other as its runtime folder.
fn private_dir() -> tempfile::TempDir {
    tempfile::Builder::new().permissions(std::fs::Permissions::from_mode(0o700)).tempdir().unwrap()
}

/// Starts a helper script that records its pid and environment, then stays alive; returns the recorded environment.
/// `start` gets no host from the stand-in, so it ends with a start error once the stand-in is killed.
fn recorded_environment(env: &[(String, String)]) -> HashMap<String, String> {
    let _one = SCRIPTS.lock().unwrap_or_else(|e| e.into_inner());
    let dir = private_dir();
    let record = dir.path().join("record");
    let helper = dir.path().join("stand-in");
    let body = format!(
        "#!/bin/sh\n{{ echo \"pid=$$\"; env; }} > {tmp}; mv {tmp} {record}; exec sleep 60\n",
        tmp = dir.path().join("record.tmp").display(),
        record = record.display()
    );
    std::fs::write(&helper, body).unwrap();
    std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let runtime = dir.path().to_path_buf();
    let pairs = env.to_vec();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let deadline = Instant::now() + LIMIT;
        let _ = tx.send(
            HostLink::start(&runtime, || terminal::host::spawn(&helper, &runtime, &pairs), &|| {
                Instant::now() < deadline
            })
            .map(|_| ()),
        );
    });
    let started = Instant::now();
    while !record.exists() {
        assert!(started.elapsed() < LIMIT, "the stand-in never ran (start returned {:?})", rx.try_recv());
        std::thread::sleep(Duration::from_millis(20));
    }
    let text = std::fs::read_to_string(&record).unwrap();
    let mut variables: HashMap<String, String> =
        text.lines().filter_map(|l| l.split_once('=')).map(|(n, v)| (n.to_string(), v.to_string())).collect();
    let pid: u32 = variables.remove("pid").expect("the stand-in recorded its pid").parse().unwrap();
    let _ends = Killer(pid);
    kill(pid);
    let _ = rx.recv_timeout(LIMIT);
    variables
}

fn own(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

// Breaks: the pairs are ignored (the helper, and the shells its host starts, inherit the user's HOME), or only HOME
// is passed, or the pairs replace the environment instead of being added to it (PATH lost: the helper cannot find a
// program). A bug. The five are in the helper's environment with the given values, and an inherited PATH is still there.
#[test]
fn the_helper_gets_the_given_variables_added_to_its_inherited_environment() {
    let dir = tempfile::tempdir().unwrap();
    let env = temp_home_env(&dir.path().canonicalize().unwrap());
    assert_eq!(env.len(), 5, "the helper gives the five variables: {env:?}");
    let seen = recorded_environment(&env);
    for name in NAMES {
        let wanted = env.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone());
        assert_eq!(seen.get(name).cloned(), wanted, "{name} in the helper's environment");
        assert_ne!(seen.get(name).cloned(), own(name), "{name} must not be the test process's own value");
    }
    assert_eq!(seen.get("PATH").cloned(), own("PATH"), "the inherited environment is kept");
}

// Breaks: an empty list changes the helper's environment (cleared, or HOME blanked). A bug: production passes none and
// the helper inherits everything. Expected: each of the five is the test process's own value, or absent when
// the process has none.
#[test]
fn an_empty_list_leaves_the_helpers_environment_as_inherited() {
    let seen = recorded_environment(&[]);
    for name in NAMES {
        assert_eq!(seen.get(name).cloned(), own(name), "{name} in the helper's environment");
    }
    assert_eq!(seen.get("PATH").cloned(), own("PATH"));
}

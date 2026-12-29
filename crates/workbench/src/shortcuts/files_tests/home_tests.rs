//! A scratch installation with the keys file that a test reads: the global one, or a project's `.side/keys`.

use std::fs;
#[cfg(unix)]
use std::path::Path;
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use super::super::{KeysError, Lines, ProjectKeys, read_global, read_project};
use crate::places::Places;
use crate::signed::{self, Answer};

pub(super) const LIMIT: Duration = Duration::from_secs(20);

/// Which of the two files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum At {
    Global,
    Project,
}

pub(super) struct Home {
    pub(super) at: At,
    pub(super) places: Places,
    pub(super) project: PathBuf,
    pub(super) scratch: tempfile::TempDir,
}

impl Home {
    pub(super) fn new(at: At) -> Home {
        let scratch = tempfile::tempdir().unwrap();
        let places = Places::at(&scratch.path().join("state"));
        let project = scratch.path().join("project");
        fs::create_dir(places.state()).unwrap();
        fs::create_dir(&project).unwrap();
        Home { at, places, project, scratch }
    }

    /// A home whose file holds `bytes`, accepted if it is a project's.
    pub(super) fn with(at: At, bytes: &[u8]) -> Home {
        let home = Home::new(at);
        home.put(bytes);
        home.accept();
        home
    }

    /// Where the file is; for a project, `.side` is made.
    pub(super) fn file(&self) -> PathBuf {
        match self.at {
            At::Global => self.places.state().join("keys"),
            At::Project => {
                let side = self.project.join(".side");
                if fs::symlink_metadata(&side).is_err() {
                    fs::create_dir(&side).unwrap();
                }
                side.join("keys")
            }
        }
    }

    pub(super) fn put(&self, bytes: &[u8]) {
        fs::write(self.file(), bytes).unwrap();
    }

    /// The opening of the project, answered with this to its question if it has one.
    pub(super) fn open(&self, answer: Answer) {
        let (places, project) = (self.places.clone(), self.project.clone());
        in_time(move || {
            let arrived = signed::check(&places, &project).unwrap().arrived;
            if !arrived.is_empty() {
                signed::answer(&places, &project, &arrived, answer).unwrap();
            }
        });
    }

    /// What makes the file that stands now usable; the global file needs nothing.
    pub(super) fn accept(&self) {
        if self.at == At::Project {
            self.open(Answer::Accept);
        }
    }

    /// The lines of the file, as the window gets them.
    pub(super) fn read(&self) -> Result<Lines, KeysError> {
        let (at, places, project) = (self.at, self.places.clone(), self.project.clone());
        in_time(move || match at {
            At::Global => read_global(&places),
            At::Project => read_project(&places, &project).map(|keys| match keys {
                ProjectKeys::Lines(lines) => lines,
                ProjectKeys::Refused => Lines::default(),
                ProjectKeys::Deleted => panic!("told as deleted"),
            }),
        })
    }
}

/// The work on a thread of its own: a reader that waits or never ends fails the test instead of the run.
pub(super) fn in_time<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (send, done) = mpsc::channel();
    let worker = thread::spawn(move || {
        let _ = send.send(work());
    });
    match done.recv_timeout(LIMIT) {
        Ok(value) => value,
        Err(RecvTimeoutError::Timeout) => panic!("not done in {LIMIT:?}"),
        Err(RecvTimeoutError::Disconnected) => std::panic::resume_unwind(worker.join().unwrap_err()),
    }
}

#[cfg(unix)]
const CHILD_STATE: &str = "SIMPLE_IDE_TEST_KEYS_STATE";
#[cfg(unix)]
const CHILD_PROJECT: &str = "SIMPLE_IDE_TEST_KEYS_PROJECT";

/// Not a test: the process that `read_in_a_process` starts.
#[test]
#[ignore = "the helper process of the pipe and endless-link tests"]
#[cfg(unix)]
fn helper_process_reads_the_keys_file() {
    let state = std::env::var_os(CHILD_STATE).expect("started by a test of this file");
    let places = Places::at(Path::new(&state));
    match std::env::var_os(CHILD_PROJECT) {
        Some(project) => println!("OUTCOME {:?}", read_project(&places, Path::new(&project))),
        None => println!("OUTCOME {:?}", read_global(&places)),
    }
}

/// The read in a process of its own, so that a read that blocks or grows ends with it: killed after `LIMIT`, and with
/// `kibibytes` as the most memory it can map. The answer is its `Debug` form.
#[cfg(unix)]
pub(super) fn read_in_a_process(home: &Home, kibibytes: Option<u32>) -> String {
    use std::process::{Command, Stdio};
    let cap = kibibytes.map_or_else(String::new, |size| format!("ulimit -v {size} && "));
    let mut command = Command::new("sh");
    command
        .arg("-c")
        .arg(format!("{cap}exec \"$0\" \"$@\""))
        .arg(std::env::current_exe().unwrap())
        .args(["shortcuts::files_tests::home_tests::helper_process_reads_the_keys_file", "--exact", "--ignored"])
        .args(["--nocapture", "--test-threads=1"])
        .env(CHILD_STATE, home.places.state())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if home.at == At::Project {
        command.env(CHILD_PROJECT, &home.project);
    }
    let mut child = command.spawn().unwrap();
    let start = std::time::Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > LIMIT {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("the reader was not done in {LIMIT:?}");
        }
        thread::sleep(Duration::from_millis(20));
    }
    let output = child.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    match text.split_once("OUTCOME ") {
        Some((_, rest)) => rest.lines().next().unwrap_or_default().to_string(),
        None => panic!("the reader gave no answer: {text}{}", String::from_utf8_lossy(&output.stderr)),
    }
}

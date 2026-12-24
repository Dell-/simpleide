//! The legacy listing must inspect file kind without blocking on a session-shaped named pipe.
#![cfg(target_os = "linux")]

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use claude_code::{home::ClaudeHome, sessions};
use rustix::fs::{CWD, Mode, mkfifoat};

const FIFO_ID: &str = "00000000-0000-4000-8000-000000000001";
const HEALTHY_ID: &str = "00000000-0000-4000-8000-000000000002";
const CHILD_HOME: &str = "SIMPLE_IDE_TEST_FIFO_HOME";

// Opening a named pipe before checking file kind hangs listing and hides even healthy siblings. Bug.
#[test]
fn legacy_listing_reports_a_fifo_and_keeps_the_healthy_sibling() {
    if let Some(home) = std::env::var_os(CHILD_HOME) {
        let listing = sessions::list(&ClaudeHome::at(home), Path::new("/p"), &sessions::Known::new());
        assert_eq!(listing.cards.iter().map(|card| card.id.as_str()).collect::<Vec<_>>(), vec![HEALTHY_ID]);
        assert_eq!(listing.faults.iter().map(|fault| fault.session.as_str()).collect::<Vec<_>>(), vec![FIFO_ID]);
        return;
    }

    let scratch = tempfile::tempdir().unwrap();
    let project = scratch.path().join("projects/-p");
    fs::create_dir_all(&project).unwrap();
    mkfifoat(CWD, project.join(format!("{FIFO_ID}.jsonl")), Mode::RUSR | Mode::WUSR).unwrap();
    fs::write(
        project.join(format!("{HEALTHY_ID}.jsonl")),
        common::user_line(HEALTHY_ID, common::FIRST, "/p", "healthy session"),
    )
    .unwrap();

    // No writer ever opens the pipe. Bound the entire child process even if the read never returns,
    // and reap it before dropping the scratch folder.
    let output = Command::new("/usr/bin/timeout")
        .args(["--signal=KILL", "4s"])
        .arg(std::env::current_exe().unwrap())
        .args(["--exact", "legacy_listing_reports_a_fifo_and_keeps_the_healthy_sibling", "--nocapture"])
        .env_clear()
        .envs(common::temp_home_env(scratch.path()))
        .env(CHILD_HOME, scratch.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "legacy listing failed or exceeded its deadline: {}\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

//! The thread store's layout: pure path functions.

use std::path::{Path, PathBuf};

/// `<app_home>/claude/threads/<session>.json`.
pub fn thread_file(app_home: &Path, session: &str) -> PathBuf {
    app_home.join("claude/threads").join(format!("{session}.json"))
}

/// `<app_home>/claude/threads/<session>.lock`.
pub fn lock_file(app_home: &Path, session: &str) -> PathBuf {
    app_home.join("claude/threads").join(format!("{session}.lock"))
}

/// `<app_home>/claude/images/<session>/`.
pub fn images_dir(app_home: &Path, session: &str) -> PathBuf {
    app_home.join("claude/images").join(session)
}

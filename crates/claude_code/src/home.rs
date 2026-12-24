//! Where Claude Code keeps its files.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::os;

/// Claude Code's folder and the user's `.claude.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudeHome {
    dir: PathBuf,
    user_config: PathBuf,
    temp: Option<PathBuf>,
}

impl ClaudeHome {
    /// `CLAUDE_CONFIG_DIR` if absolute, else `<HOME>/.claude`; `None` without a usable `HOME` and no absolute
    /// `CLAUDE_CONFIG_DIR`. The user's `.claude.json` is `$HOME/.claude.json`, or inside `CLAUDE_CONFIG_DIR` when that is used.
    pub fn from_env(var: &dyn Fn(&str) -> Option<OsString>) -> Option<Self> {
        let absolute = |name: &str| var(name).map(PathBuf::from).filter(|path| path.is_absolute());
        let temp = os::user_id().map(|uid| {
            let base = absolute("CLAUDE_CODE_TMPDIR").unwrap_or_else(|| PathBuf::from("/tmp"));
            base.join(format!("claude-{uid}"))
        });
        if let Some(dir) = absolute("CLAUDE_CONFIG_DIR") {
            return Some(Self { temp, ..Self::at(dir) });
        }
        let home = absolute("HOME")?;
        Some(Self { dir: home.join(".claude"), user_config: home.join(".claude.json"), temp })
    }

    /// A home at `dir` (tests); its `.claude.json` is `<dir>/.claude.json`.
    pub fn at(dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        let user_config = dir.join(".claude.json");
        Self { dir, user_config, temp: None }
    }

    /// Claude Code's per-user temporary folder `<CLAUDE_CODE_TMPDIR if absolute, else /tmp>/claude-<uid>`; `None` for
    /// a home made by `at` (and without a known user id).
    pub fn temp(&self) -> Option<&Path> {
        self.temp.as_deref()
    }

    /// This home with the temporary folder `dir` (tests).
    pub fn with_temp(self, dir: impl Into<PathBuf>) -> Self {
        Self { temp: Some(dir.into()), ..self }
    }

    /// Claude Code's folder (holds `projects/`).
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The user's `.claude.json`.
    pub fn user_config(&self) -> &Path {
        &self.user_config
    }
}

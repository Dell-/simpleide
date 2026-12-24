use std::path::{Path, PathBuf};

use crate::os;

/// The install layout under `D`.
#[derive(Clone, Debug)]
pub struct Install {
    dir: PathBuf,
}

impl Install {
    /// `None` where the system has no per-user install (updates are off).
    pub fn for_user() -> Option<Install> {
        os::user_install_dir().map(Install::at)
    }

    pub fn at(dir: impl Into<PathBuf>) -> Install {
        Install { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn binary(&self) -> PathBuf {
        self.dir.join("simple-ide")
    }

    pub fn manifest(&self) -> PathBuf {
        self.dir.join("manifest")
    }

    pub fn previous(&self) -> PathBuf {
        self.previous_of("simple-ide")
    }

    pub(crate) fn previous_manifest(&self) -> PathBuf {
        self.dir.join("manifest.previous")
    }

    pub fn helper(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    pub fn previous_helper(&self, name: &str) -> PathBuf {
        self.previous_of(name)
    }

    /// Where the file of the previous build that is installed as `name` is kept.
    pub(crate) fn previous_of(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.previous"))
    }

    pub fn updates(&self) -> PathBuf {
        self.dir.join("updates")
    }

    pub fn restarts(&self) -> PathBuf {
        self.dir.join("restarts")
    }

    /// Whether `own_exe` is the installed program (a dev copy has no updates). `own_exe` must be captured at
    /// start: after a swap the system names the old file differently.
    pub fn is_running_copy(&self, own_exe: &Path) -> bool {
        match (own_exe.canonicalize(), self.binary().canonicalize()) {
            (Ok(own), Ok(installed)) => own == installed,
            _ => false,
        }
    }
}

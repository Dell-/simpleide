use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::install_build::is_the_named;
use crate::manifest::{PROGRAM, published_version};
use crate::{Manifest, Version, os};

/// The folder beside a program that updates itself where it lies; it holds all but the program and its helpers.
const STATE: &str = ".simple-ide";

/// The install layout: the program and its helpers in `dir`, everything else in `state`, which is `dir` itself where an
/// install script made the folder.
#[derive(Clone, Debug)]
pub struct Install {
    dir: PathBuf,
    state: PathBuf,
}

impl Install {
    /// Where a build that runs as `own_exe` is updated: the per-user install on Linux, elsewhere the folder it lies in.
    /// `None`: nowhere.
    pub fn for_program(own_exe: &Path) -> Option<Install> {
        if os::has_installer() { os::user_install_dir().map(Install::at) } else { Install::beside(own_exe) }
    }

    /// The program `own_exe` updated where it lies. `None` when it has another name, when cargo built it there, or when
    /// nothing can be written there.
    pub fn beside(own_exe: &Path) -> Option<Install> {
        let own_exe = own_exe.canonicalize().ok()?;
        let dir = own_exe.parent()?;
        if own_exe.file_name()? != os::program_file(PROGRAM).as_str() || dir.join(".cargo-lock").exists() {
            return None;
        }
        let install = Install { dir: dir.into(), state: dir.join(STATE) };
        fs::create_dir_all(install.updates()).ok()?;
        // The program itself is replaced in `dir`, which may be closed to us although the folder in it is there.
        let probe = dir.join(format!("{STATE}.probe-{}", std::process::id()));
        fs::write(&probe, "").and_then(|()| fs::remove_file(&probe)).ok()?;
        Some(install)
    }

    pub fn at(dir: impl Into<PathBuf>) -> Install {
        let dir = dir.into();
        Install { state: dir.clone(), dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The folder of the manifests, the previous build, `updates` and `restarts`.
    pub fn state(&self) -> &Path {
        &self.state
    }

    pub fn binary(&self) -> PathBuf {
        self.file_of(PROGRAM)
    }

    /// Where the program or the helper `name` is installed.
    pub(crate) fn file_of(&self, name: &str) -> PathBuf {
        self.dir.join(os::program_file(name))
    }

    pub fn manifest(&self) -> PathBuf {
        self.state.join("manifest")
    }

    pub fn previous(&self) -> PathBuf {
        self.previous_of(PROGRAM)
    }

    pub(crate) fn previous_manifest(&self) -> PathBuf {
        self.state.join("manifest.previous")
    }

    /// Where the file of the previous build that is installed as `name` is kept.
    pub(crate) fn previous_of(&self, name: &str) -> PathBuf {
        self.state.join(format!("{name}.previous"))
    }

    pub fn updates(&self) -> PathBuf {
        self.state.join("updates")
    }

    pub fn restarts(&self) -> PathBuf {
        self.state.join("restarts")
    }

    /// Whether `own_exe` is the installed program (a dev copy has no updates). `own_exe` must be captured at
    /// start: after a swap the system names the old file differently.
    pub fn is_running_copy(&self, own_exe: &Path) -> bool {
        match (own_exe.canonicalize(), self.binary().canonicalize()) {
            (Ok(own), Ok(installed)) => own == installed,
            _ => false,
        }
    }

    /// Does once per process, for a program that updates itself where it lies, what the install script does elsewhere:
    /// describes the running build `own` in the manifest, so that it can be put back, and removes what earlier updates
    /// left.
    pub fn adopt(&self, own: Version, deadline: Instant) {
        if self.state == self.dir {
            return;
        }
        for entry in [&self.dir, &self.state].into_iter().flat_map(fs::read_dir).flatten().flatten() {
            if os::is_left_over(&entry.file_name().to_string_lossy()) {
                // Fails while a window still runs it; a later start removes it.
                let _ = fs::remove_file(entry.path());
            }
        }
        for entry in fs::read_dir(self.updates()).into_iter().flatten().flatten() {
            if published_version(&entry.file_name().to_string_lossy()).is_some_and(|version| version <= own) {
                let _ = fs::remove_file(entry.path());
            }
        }

        let Ok(size) = fs::metadata(self.binary()).map(|meta| meta.len()) else { return };
        let described = fs::read_to_string(self.manifest()).ok().and_then(|text| Manifest::parse(&text).ok());
        if described.is_some_and(|manifest| manifest.version == own && manifest.size == size) {
            return;
        }
        let manifest = Manifest {
            version: own,
            commit: None,
            published: None,
            binary: PROGRAM.into(),
            size,
            keeps: Vec::new(),
            helpers: Vec::new(),
            notes: Vec::new(),
        };
        // Another window may have put a newer build there since this one started.
        if manifest.executables().iter().all(|file| matches!(is_the_named(&self.binary(), file, deadline), Ok(true))) {
            let temporary = self.state.join(format!(".manifest.new-{}", std::process::id()));
            let _ = fs::write(&temporary, manifest.write()).and_then(|()| fs::rename(&temporary, self.manifest()));
        }
    }
}

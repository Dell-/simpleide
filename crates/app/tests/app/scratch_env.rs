//! The process-wide scratch of the tests that reach outside their own folder: a stand-in `gio` that "trashes"
//! into a folder of the test run, and the run's state folder for the kept layouts, which `open_set_up` gives its windows
//! in their launch facts. Made once; nothing here touches the user's trash or state.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub(crate) struct Scratch {
    /// Where the stand-in `gio trash` moves what it is given.
    trash: PathBuf,
    /// The `XDG_STATE_HOME` of the windows of this run.
    pub(crate) state: PathBuf,
}

static SCRATCH: OnceLock<Scratch> = OnceLock::new();

/// Installs the stand-in `gio` first on `PATH` and makes the state folder; later calls return the same.
pub(crate) fn scratch() -> &'static Scratch {
    SCRATCH.get_or_init(|| {
        let root = tempfile::tempdir().expect("scratch folder").keep();
        let (bin, trash, state) = (root.join("bin"), root.join("trash"), root.join("state"));
        for folder in [&bin, &trash, &state] {
            std::fs::create_dir_all(folder).unwrap();
        }
        // `gio trash [--] PATH...`: moves each path to `trash`, named by the path with `/` as `_` and the process id.
        let script = format!(
            "#!/bin/sh\n[ \"$1\" = trash ] || exit 2\nshift\n[ \"$1\" = -- ] && shift\nfor p in \"$@\"; do\n  \
             mv -- \"$p\" '{}'/\"$(printf %s \"$p\" | tr / _).$$\" || exit 1\ndone\n",
            trash.display()
        );
        let gio = bin.join("gio");
        std::fs::write(&gio, script).unwrap();
        std::fs::set_permissions(&gio, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
        // SAFETY: done once, first thing in the tests that need it. The windows' shells get their own explicit
        // environment; the other tests read `PATH` for nothing they assert.
        unsafe {
            std::env::set_var("PATH", path);
        }
        Scratch { trash, state }
    })
}

impl Scratch {
    /// What the stand-in `gio` took of `path`, if it did: the moved item.
    pub(crate) fn trashed(&self, path: &Path) -> Option<PathBuf> {
        let prefix = format!("{}.", path.to_string_lossy().replace('/', "_"));
        std::fs::read_dir(&self.trash)
            .ok()?
            .flatten()
            .find(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                name.strip_prefix(&prefix).is_some_and(|pid| !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()))
            })
            .map(|entry| entry.path())
    }
}

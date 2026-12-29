//! A made-up home of stand-in programs: each writes a file beside it when run, and the look-up must run none.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

pub struct Home {
    _dir: tempfile::TempDir,
    pub root: PathBuf,
}

impl Home {
    pub fn new() -> Home {
        // The space makes every whole path a word that needs quotes, so it differs from the path's plain text.
        let dir = tempfile::Builder::new().prefix("made home ").tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        Home { _dir: dir, root }
    }

    pub fn folder(&self, below: impl AsRef<Path>) -> PathBuf {
        let folder = self.root.join(below);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    pub fn stand_in(&self, folder: impl AsRef<Path>, name: &str) -> PathBuf {
        let file = self.folder(folder).join(name);
        fs::write(&file, "#!/bin/sh\necho > \"$0.ran\"\n").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        file
    }

    pub fn assert_nothing_run(&self) {
        fn ran(folder: &Path) -> bool {
            fs::read_dir(folder).into_iter().flatten().flatten().any(|entry| {
                let is_folder = entry.file_type().unwrap().is_dir();
                if is_folder { ran(&entry.path()) } else { entry.path().extension().is_some_and(|end| end == "ran") }
            })
        }
        assert!(!ran(&self.root), "a stand-in was run");
    }
}

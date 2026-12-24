//! What one install changes, with a hard link of its own to each file as it was, so that a failed rename or write
//! leaves every file as before, the `.previous` ones included.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::process;

use crate::os;

pub(crate) struct Undo {
    /// Each file with the link to it; no link for a file that was not there.
    files: Vec<(PathBuf, Option<PathBuf>)>,
}

impl Undo {
    /// Links every one of `paths`; on a failure nothing of this is left.
    pub(crate) fn save(paths: Vec<PathBuf>) -> Result<Undo, (PathBuf, io::Error)> {
        let mut undo = Undo { files: Vec::with_capacity(paths.len()) };
        for path in paths {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let mut link = path.with_file_name(format!(".{name}{}{}", os::UNDO, process::id()));
            let mut number = 0;
            // Windows does not remove a name of a running program: the link of this window's last install may still be there.
            while fs::remove_file(&link).is_err() && link.exists() && number < 100 {
                number += 1;
                link = path.with_file_name(format!(".{name}{}{}-{number}", os::UNDO, process::id()));
            }
            let saved = match fs::hard_link(&path, &link) {
                Ok(()) => Some(link),
                Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                // A folder is no file to save; the rename over it fails by itself.
                Err(_) if path.is_dir() => continue,
                Err(error) => {
                    undo.discard();
                    return Err((path, error));
                }
            };
            undo.files.push((path, saved));
        }
        Ok(undo)
    }

    /// Puts every file back as it was; a file that was not there is removed. Returns the paths this failed for; their
    /// links stay, as each may be the only name the old file has left.
    pub(crate) fn restore(self) -> Vec<PathBuf> {
        let mut left = Vec::new();
        for (path, saved) in self.files {
            let undone = match &saved {
                Some(link) => os::replace(link, &path),
                None => fs::remove_file(&path).or_else(|error| match error.kind() {
                    io::ErrorKind::NotFound => Ok(()),
                    _ => Err(error),
                }),
            };
            match (undone, saved) {
                // Left in place when the file was never replaced.
                (Ok(()), Some(link)) => {
                    let _ = fs::remove_file(link);
                }
                (Ok(()), None) => {}
                (Err(_), _) => left.push(path),
            }
        }
        left
    }

    pub(crate) fn discard(self) {
        for link in self.files.into_iter().filter_map(|(_, saved)| saved) {
            let _ = fs::remove_file(link);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bug: a file that cannot be put back loses the only copy of its old content, and nobody is told.
    #[test]
    fn a_file_that_cannot_be_put_back_keeps_its_link_and_is_named_as_two_builds() {
        let dir = tempfile::tempdir().unwrap();
        let (blocked, restored) = (dir.path().join("blocked"), dir.path().join("restored"));
        fs::write(&blocked, "old blocked").unwrap();
        fs::write(&restored, "old restored").unwrap();
        let undo = Undo::save(vec![blocked.clone(), restored.clone()]).unwrap();
        fs::remove_file(&blocked).unwrap();
        fs::create_dir_all(blocked.join("x")).unwrap();
        fs::remove_file(&restored).unwrap();
        fs::write(&restored, "new").unwrap();

        let left = undo.restore();

        assert_eq!(left, [blocked]);
        let link = dir.path().join(format!(".blocked.undo-{}", process::id()));
        assert_eq!(fs::read_to_string(link).unwrap(), "old blocked");
        assert_eq!(fs::read_to_string(restored).unwrap(), "old restored");
    }
}

//! The committed version of one file.

use std::ffi::OsString;
use std::path::Path;

use crate::command::{ANSWER, command, output, run};
use crate::os;

/// The committed version of an open file, or an empty baseline for a file added to the index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileHead {
    Blob(String),
    Added,
}

/// Git keeps the name a link points to as the link's text, while who opens the link sees the text of the file behind it.
pub(crate) fn is_link(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|found| found.is_symlink())
}

impl FileHead {
    /// None for what has no committed text to compare with, a symbolic link among them.
    pub fn find(path: &Path) -> Option<Self> {
        if is_link(path) {
            return None;
        }
        let (parent, name) = (path.parent()?, path.file_name()?);
        let mut spec = OsString::from("HEAD:./");
        spec.push(name);
        let mut known = command(parent).ok()?;
        known.args(["rev-parse", "--verify"]).arg(spec);
        if let Ok(oid) = run(known, &[], ANSWER) {
            let oid = String::from_utf8(oid).ok()?;
            return Some(Self::Blob(oid.trim_end().to_owned()));
        }
        let mut tracked = command(parent).ok()?;
        tracked.args(["--literal-pathspecs", "ls-files", "--error-unmatch", "--"]).arg(name);
        run(tracked, &[], ANSWER).ok()?;
        // No answer about the commit is no proof that the file is not in it: a committed file would be marked as added.
        let mut committed = command(parent).ok()?;
        committed.args(["--literal-pathspecs", "ls-tree", "HEAD", "--"]).arg(name);
        let absent = run(committed, &[], ANSWER).map_or_else(|_| has_no_commit(parent), |listed| listed.is_empty());
        absent.then_some(Self::Added)
    }

    /// Reads a known object without touching the index or running a diff driver.
    pub fn read(&self, path: &Path, max_bytes: u64) -> Option<Vec<u8>> {
        let Self::Blob(oid) = self else { return Some(Vec::new()) };
        let parent = path.parent()?;
        let size = output(parent, &["cat-file", "-s", oid]).ok()?;
        if std::str::from_utf8(&size).ok()?.trim().parse::<u64>().ok()? > max_bytes {
            return None;
        }
        let bytes = output(parent, &["cat-file", "blob", oid]).ok()?;
        // Git LFS commits a note in the file's place, which is not the file's text.
        (!bytes.starts_with(b"version https://git-lfs.github.com/spec/")).then_some(bytes)
    }
}

/// The branch of HEAD is not born yet. False where that is not certain.
fn has_no_commit(root: &Path) -> bool {
    let line = |args: &[&str]| {
        let printed = output(root, args).ok()?;
        String::from_utf8(os::prefix(&printed).to_vec()).ok()
    };
    let Some(branch) = line(&["symbolic-ref", "-q", "HEAD"]) else { return false };
    // Asked about all: the one of HEAD is not found under a name in another letter case, though the disk takes it.
    if line(&["for-each-ref", "--count=1", "--format=%(refname)"]).is_none_or(|known| !known.is_empty()) {
        return false;
    }
    // A branch that is there and cannot be read is missing from the list too.
    line(&["rev-parse", "--git-path", &branch]).is_some_and(|file| matches!(root.join(file).try_exists(), Ok(false)))
}

//! Edits that are not saved, kept beside the user's files so that they come back after a close or a crash. One
//! text is `<hash of the file's path>-<number>.edits` in a folder only the user can read, with a lock file that the
//! tab holds: the edits of a tab that lives, in this window or another, are nobody else's.

use std::fs::{self, File, TryLockError};
use std::hash::{BuildHasher as _, RandomState};
use std::io::{self, BufWriter, ErrorKind, Write as _};
use std::path::{Path, PathBuf};

use local_link::os;

const HEAD: &[u8] = b"simple-ide unsaved edits 1\n";
const EDITS: &str = "edits";
const LOCK: &str = "lock";

/// Edits as they were kept.
#[derive(Debug, PartialEq, Eq)]
pub struct Edits {
    pub text: String,
    /// `Seen::hash` of the version of the file that was edited.
    pub base: u64,
}

/// What is kept of a file.
#[derive(Debug)]
pub enum Found {
    Nothing,
    /// A tab that lives has them.
    Elsewhere,
    /// The keeper has them now.
    Edits(Edits),
}

/// Keeps the edits of one tab. Dropped, it leaves them for the next tab of the file.
#[derive(Debug)]
pub struct Keeper {
    dir: PathBuf,
    held: Option<Held>,
}

#[derive(Debug)]
struct Held {
    /// `disk::identity` of the file.
    of: PathBuf,
    edits: PathBuf,
    /// Locked for as long as it is open.
    _lock: File,
}

impl Keeper {
    /// `dir` is made with the first text; its own folder has to be there.
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, held: None }
    }

    /// Takes over the newest edits of the file that no tab holds.
    pub fn find(&mut self, of: &Path) -> Found {
        let mut elsewhere = false;
        for edits in self.texts_of(of) {
            let lock = match lock(&edits.with_extension(LOCK)) {
                Ok(Some(lock)) => lock,
                Ok(None) => {
                    elsewhere = true;
                    continue;
                }
                Err(_) => continue,
            };
            // Read under the lock: its tab may have dropped them meanwhile.
            if let Some(found) = fs::read(&edits).ok().and_then(|bytes| parse(bytes, of)) {
                self.held = Some(Held { of: of.to_path_buf(), edits, _lock: lock });
                return Found::Edits(found);
            }
        }
        if elsewhere { Found::Elsewhere } else { Found::Nothing }
    }

    /// The texts that may be of the file, the newest first.
    fn texts_of(&self, of: &Path) -> Vec<PathBuf> {
        let Ok(entries) = fs::read_dir(&self.dir) else { return Vec::new() };
        let start = format!("{:016x}-", hash(of));
        let mut texts: Vec<_> = entries
            .filter_map(|entry| {
                let entry = entry.ok()?;
                let path = entry.path();
                let ours = entry.file_name().to_str()?.starts_with(&start) && path.extension()? == EDITS;
                ours.then(|| Some((entry.metadata().ok()?.modified().ok()?, path)))?
            })
            .collect();
        texts.sort_by(|a, b| b.cmp(a));
        texts.into_iter().map(|(_, path)| path).collect()
    }

    /// Keeps `text`, given in pieces, in place of what it kept before. A crash leaves the one or the other.
    pub fn keep<'a>(&mut self, of: &Path, base: u64, text: impl Iterator<Item = &'a str>) -> io::Result<()> {
        // The file was renamed: its edits get the new name first.
        let old = self.held.take_if(|held| held.of != of);
        let held = match self.held.take() {
            Some(held) => held,
            None => self.hold(of)?,
        };
        let written = write(&held.edits, of, base, text);
        self.held = Some(held);
        written?;
        old.map_or(Ok(()), remove)
    }

    fn hold(&self, of: &Path) -> io::Result<Held> {
        os::private_dir(&self.dir)?;
        let number = RandomState::new().hash_one(std::process::id());
        let edits = self.dir.join(format!("{:016x}-{number:016x}.{EDITS}", hash(of)));
        let file = os::private_file(&edits.with_extension(LOCK))?;
        file.lock()?;
        Ok(Held { of: of.to_path_buf(), edits, _lock: file })
    }

    /// Nothing is unsaved any more, or the user gave it up.
    pub fn forget(&mut self) -> io::Result<()> {
        self.held.take().map_or(Ok(()), remove)
    }
}

/// `None` when somebody has it.
fn lock(path: &Path) -> io::Result<Option<File>> {
    let file = match os::private_file(path) {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => File::options().write(true).open(path)?,
        made => made?,
    };
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

/// The text goes first: a lock without a text says nothing, a text without a lock can be taken.
fn remove(held: Held) -> io::Result<()> {
    for path in [held.edits.clone(), held.edits.with_extension(LOCK)] {
        match fs::remove_file(&path) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

fn write<'a>(edits: &Path, of: &Path, base: u64, text: impl Iterator<Item = &'a str>) -> io::Result<()> {
    let new = edits.with_extension("new");
    let written = write_new(&new, of, base, text).and_then(|()| fs::rename(&new, edits));
    if written.is_err() {
        // The first error is the one to report.
        let _ = fs::remove_file(&new);
    }
    written
}

fn write_new<'a>(new: &Path, of: &Path, base: u64, text: impl Iterator<Item = &'a str>) -> io::Result<()> {
    // Left by a crash in the middle of a write.
    let _ = fs::remove_file(new);
    let mut out = BufWriter::new(os::private_file(new)?);
    let path = of.as_os_str().as_encoded_bytes();
    out.write_all(HEAD)?;
    out.write_all(format!("{base:016x} {}\n", path.len()).as_bytes())?;
    out.write_all(path)?;
    out.write_all(b"\n")?;
    for piece in text {
        out.write_all(piece.as_bytes())?;
    }
    // A power cut after the rename must not leave an empty file.
    out.into_inner().map_err(io::IntoInnerError::into_error)?.sync_data()
}

/// `None` when the bytes are damaged, of a newer build or of another file with the same hash: they stay as they are.
fn parse(bytes: Vec<u8>, of: &Path) -> Option<Edits> {
    let rest = bytes.strip_prefix(HEAD)?;
    let line = rest.iter().position(|byte| *byte == b'\n')?;
    let (base, length) = std::str::from_utf8(&rest[..line]).ok()?.split_once(' ')?;
    let base = u64::from_str_radix(base, 16).ok()?;
    let (path, text) = rest[line + 1..].split_at_checked(length.parse().ok()?)?;
    let text = text.strip_prefix(b"\n").filter(|_| path == of.as_os_str().as_encoded_bytes())?;
    Some(Edits { text: std::str::from_utf8(text).ok()?.to_string(), base })
}

/// The same in every build, unlike the hashers of the standard library.
fn hash(path: &Path) -> u64 {
    path.as_os_str()
        .as_encoded_bytes()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3))
}

#[cfg(test)]
#[path = "kept_tests.rs"]
mod tests;

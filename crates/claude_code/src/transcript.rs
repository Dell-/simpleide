//! The transcript reader: blocks of a session file from its end, cut at line starts, and the
//! lines appended later. Plain blocking functions: the component calls them on the executor.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::os;
use crate::record::{Record, Span, split_lines};

/// The size of a block read from the end of a transcript (4 MiB).
pub const BLOCK_BYTES: u64 = 4 * 1024 * 1024;
const MAX_PROVIDER_READ: u64 = 4 * BLOCK_BYTES;

/// Reads one transcript file: `tail` first, `before` for each earlier block, `follow` for the lines appended since.
#[derive(Debug)]
pub struct Reader {
    path: PathBuf,
    block: u64,
    read_limit: Option<u64>,
    project: Option<PathBuf>,
    changed: Option<(i64, i64)>,
    /// Where the earliest block read starts (a line start); 0 when the file's start is reached.
    low: u64,
    /// Where the next `follow` reads from: the end of the last complete line any call returned.
    next: u64,
    /// The file's identity when it was read, to tell a replacement from an append.
    identity: Option<u64>,
    length: u64,
    modified: Option<SystemTime>,
    /// Whether the last `follow` started over from the file's start.
    restarted: bool,
}

impl Reader {
    /// A reader of `path` with blocks of `BLOCK_BYTES`; it reads nothing yet.
    pub fn open(path: &Path) -> Self {
        Self::with_block(path, BLOCK_BYTES)
    }

    /// The same with blocks of `block` bytes (a test makes small ones).
    pub fn with_block(path: &Path, block: u64) -> Self {
        Self {
            path: path.to_path_buf(),
            block,
            read_limit: None,
            project: None,
            changed: None,
            low: 0,
            next: 0,
            identity: None,
            length: 0,
            modified: None,
            restarted: false,
        }
    }

    pub(crate) fn for_provider(path: &Path, folder: &Path) -> Self {
        Self { read_limit: Some(MAX_PROVIDER_READ), project: Some(folder.to_path_buf()), ..Self::open(path) }
    }

    /// The records of the last block of the file, in file order, from the first line start inside the block to the
    /// last complete line; an incomplete last line is left for `follow`. Reads at most one block.
    pub fn tail(&mut self) -> io::Result<Vec<Record>> {
        let mut file = self.open_source()?;
        let metadata = file.metadata()?;
        self.identity = os::file_identity(&metadata);
        self.length = metadata.len();
        self.modified = metadata.modified().ok();
        self.changed = os::file_change(&metadata);
        let (records, low, used_to) = read_block(&mut file, metadata.len(), self.block, self.read_limit)?;
        self.low = low;
        self.next = used_to;
        Ok(records)
    }

    /// The records of the block before the one `tail` / `before` returned last, in file order; empty at the file's
    /// start. The blocks joined are the file's records in order, none cut in two.
    pub fn before(&mut self) -> io::Result<Vec<Record>> {
        if self.low == 0 {
            return Ok(Vec::new());
        }
        let mut file = self.open_source()?;
        if self.read_limit.is_some() {
            self.check_source(&file)?;
        }
        let (records, low, _) = read_block(&mut file, self.low, self.block, self.read_limit)?;
        self.low = low;
        Ok(records)
    }

    /// The complete lines appended after the last line any call returned; a file that shrank or was replaced (a new
    /// inode) is read again from its start.
    pub fn follow(&mut self) -> io::Result<Vec<Record>> {
        let mut file = self.open_source()?;
        let metadata = file.metadata()?;
        let new_identity = os::file_identity(&metadata);
        self.restarted = metadata.len() < self.length
            || (self.identity.is_some() && new_identity != self.identity)
            || self.same_length_edit(&metadata);
        if self.restarted && self.read_limit.is_some() {
            let (records, low, next) = read_block(&mut file, metadata.len(), self.block, self.read_limit)?;
            self.low = low;
            self.next = next;
            self.identity = new_identity;
            self.length = metadata.len();
            self.modified = metadata.modified().ok();
            self.changed = os::file_change(&metadata);
            return Ok(records);
        }
        if self.restarted {
            self.next = 0;
            self.low = 0;
        }
        self.identity = new_identity;
        self.length = metadata.len();
        self.modified = metadata.modified().ok();
        self.changed = os::file_change(&metadata);
        file.seek(SeekFrom::Start(self.next))?;
        let mut bytes = Vec::new();
        file.take(self.read_limit.unwrap_or(u64::MAX)).read_to_end(&mut bytes)?;
        let (records, used) = split_lines(&bytes, self.next);
        if used == 0 && self.read_limit == Some(bytes.len() as u64) {
            return Err(io::Error::other("transcript line exceeds the read limit"));
        }
        self.next += used as u64;
        Ok(records)
    }

    /// True after following a replacement or a truncated file. The returned records replace the caller's view.
    /// The provider reader starts at the new tail, and the legacy reader restarts at the beginning.
    pub fn restarted(&self) -> bool {
        self.restarted
    }

    /// The bytes of the line at `span`, as text (without its line break).
    pub fn read_span(&self, span: Span) -> io::Result<String> {
        read_at(self.open_source()?, span)
    }

    pub(crate) fn read_current_span(&self, span: Span) -> io::Result<String> {
        let file = self.open_source()?;
        self.check_source(&file)?;
        if self.read_limit.is_some_and(|limit| u64::from(span.len) > limit) {
            return Err(io::Error::other("transcript detail exceeds the read limit"));
        }
        if self.identity.is_none() {
            return Err(io::Error::other("transcript identity unavailable"));
        }
        read_at(file, span)
    }

    fn open_source(&self) -> io::Result<File> {
        let Some(folder) = &self.project else {
            return File::open(&self.path);
        };
        let mut file = os::owned_file(&self.path)?;
        let metadata = file.metadata()?;
        let unchanged = self.identity == os::file_identity(&metadata)
            && self.length == metadata.len()
            && self.modified == metadata.modified().ok()
            && self.changed == os::file_change(&metadata);
        let id = self
            .path
            .file_stem()
            .and_then(|value| value.to_str())
            .ok_or_else(|| io::Error::other("invalid transcript filename"))?;
        if !unchanged && !crate::sessions::belongs_to(&mut file, folder, id)? {
            return Err(io::Error::other("transcript no longer belongs to the selected session and project"));
        }
        Ok(file)
    }

    fn check_source(&self, file: &File) -> io::Result<()> {
        let metadata = file.metadata()?;
        if metadata.len() < self.length
            || self.identity != os::file_identity(&metadata)
            || self.same_length_edit(&metadata)
        {
            return Err(io::Error::other("transcript changed; follow it again"));
        }
        Ok(())
    }

    fn same_length_edit(&self, metadata: &std::fs::Metadata) -> bool {
        self.read_limit.is_some()
            && metadata.len() == self.length
            && self.modified.is_some_and(|previous| metadata.modified().ok() != Some(previous))
    }
}

fn read_at(mut file: File, span: Span) -> io::Result<String> {
    file.seek(SeekFrom::Start(span.offset))?;
    let mut bytes = Vec::new();
    file.take(u64::from(span.len)).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The records of the lines that start inside the `block` bytes before `end`, where the block's first line start is
/// found (a block with none grows until it has one, so a long line is never cut): the records, the block's first line
/// start and the end of its last complete line.
fn read_block(file: &mut File, end: u64, block: u64, limit: Option<u64>) -> io::Result<(Vec<Record>, u64, u64)> {
    let mut size = block.max(1);
    loop {
        // One byte more than the block, to tell whether its first byte starts a line.
        let from = end.saturating_sub(size).saturating_sub(1);
        file.seek(SeekFrom::Start(from))?;
        let mut bytes = Vec::new();
        file.take(end - from).read_to_end(&mut bytes)?;
        // Only a line break before the block's last byte puts a line start inside the block.
        let skip = if from == 0 {
            Some(0)
        } else {
            bytes[..bytes.len().saturating_sub(1)].iter().position(|byte| *byte == b'\n').map(|at| at + 1)
        };
        let Some(skip) = skip else {
            if limit.is_some_and(|limit| size >= limit) {
                return Err(io::Error::other("transcript line exceeds the read limit"));
            }
            size = size.saturating_mul(2);
            continue;
        };
        let start = from + skip as u64;
        let (records, used) = split_lines(&bytes[skip.min(bytes.len())..], start);
        return Ok((records, start, start + used as u64));
    }
}

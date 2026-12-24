//! A file that is never loaded whole (AR-24), GPUI-free: the line index and the reader, whose functions
//! block and name no thread, and the large tab's thread that calls them. Block sizes are arguments (1 MiB in the
//! product, small in tests).

use std::io;
use std::time::Duration;

use crate::file::{Encoding, TextFormat};

mod find;
mod index;
mod paint;
mod reader;
mod rows;
pub mod scroll;
mod source;
mod thread;

pub use find::{Current, Found, Mark};
pub use index::{LineIndex, Refresh, Scan};
pub use paint::{Painted, Painter};
pub use reader::{Place, Reader};
pub use rows::Row;
pub use source::Source;
pub use thread::{
    Anchor, Answer, Copied, LargeThread, Looked, MakeHighlighter, Open, Reach, Reply, Request, Setup, TextEnd, What,
    open_file,
};
use source::read_full;

/// The block the product scans and reads by.
pub const BLOCK: usize = 1024 * 1024;
/// The index keeps the byte offset of every this-many-th line.
pub const INDEX_STEP: u64 = 1_024;
/// The most decoded text a reader keeps.
pub const CACHE_BOUND: usize = 8 * 1024 * 1024;
/// The most bytes read above the first row shown to colour it: with longer lines there the colours start nearer.
pub const LEAD_BYTES: u64 = 4 * 1024 * 1024;
/// A line longer than this many characters is shown as rows of this many.
pub const ROW_CHARS: usize = 4_096;
/// The most places of matches a search keeps; the count goes on.
pub const FIND_CAP: usize = 100_000;
/// The longest the rows wait for their marks before they are sent with those found so far.
pub const MARKS_BOUND: Duration = Duration::from_millis(50);

/// The digits of the gutter of a large file of `len` bytes: a line count never exceeds it.
pub fn gutter_digits(len: u64) -> usize {
    (len.max(1).ilog10() as usize + 1).max(3)
}

/// Why a large-file call gave no answer.
#[derive(Debug)]
pub enum LargeError {
    /// The line asked for lies past what the index has scanned: scan more and ask again.
    NeedScan,
    /// The source failed; nothing was lost, the call can be repeated.
    Io(io::Error),
}

impl From<io::Error> for LargeError {
    fn from(error: io::Error) -> LargeError {
        LargeError::Io(error)
    }
}

/// The bytes of the BOM at the start of a file of `format`, which are neither scanned for lines nor shown.
fn bom_len(format: &TextFormat) -> u64 {
    match format.encoding {
        Encoding::Utf8 => 0,
        Encoding::Utf8Bom => 3,
        Encoding::Utf16Le | Encoding::Utf16Be => 2,
    }
}

/// The bytes of one code unit: lines are cut at `\n` units, and a UTF-16 unit never straddles a block.
fn unit_len(format: &TextFormat) -> usize {
    match format.encoding {
        Encoding::Utf8 | Encoding::Utf8Bom => 1,
        Encoding::Utf16Le | Encoding::Utf16Be => 2,
    }
}

/// The block size actually read: a whole number of units (rounded up, so no more calls than asked), so blocks counted from the BOM stay aligned.
fn block_len(format: &TextFormat, block: usize) -> usize {
    let unit = unit_len(format);
    block.div_ceil(unit).max(1) * unit
}

/// Whether the unit at the start of `bytes` is the ASCII character `ascii` in the file's encoding.
fn is_ascii_unit(format: &TextFormat, bytes: &[u8], ascii: u8) -> bool {
    match format.encoding {
        Encoding::Utf8 | Encoding::Utf8Bom => bytes[0] == ascii,
        Encoding::Utf16Le => bytes[0] == ascii && bytes[1] == 0,
        Encoding::Utf16Be => bytes[0] == 0 && bytes[1] == ascii,
    }
}

#[cfg(test)]
#[path = "large/test_support.rs"]
mod test_support;

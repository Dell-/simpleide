//! What a version control knows of a file: its committed text and who changed its lines.

use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use contract::{Point, PointId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attribution {
    pub author: String,
    /// As it is shown.
    pub date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlameSpan {
    /// Rows of the text that was asked about, from 0.
    pub rows: Range<usize>,
    /// None for lines that are not committed.
    pub attribution: Option<Arc<Attribution>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Version {
    /// The name of the committed text, for `read`.
    Committed(String),
    /// The file is known and in no commit: all its lines are marked as added. There is no text to go back to; the words
    /// say why.
    Added(&'static str),
}

/// The Editor marks the lines that differ from the committed text and shows who changed each line. The first
/// contribution counts. The four functions are called off the UI thread and may start a program.
#[derive(Clone, Copy)]
pub struct FileHistory {
    /// The entry in the menu of the line numbers.
    pub blame_label: &'static str,
    pub blame_loading: &'static str,
    /// The committed version of a file; None for a file that is not under version control, and when there is no answer.
    /// Asked every few seconds while the file is on screen.
    pub version: fn(&Path) -> Option<Version>,
    /// The bytes of that version; None when they cannot be had or are more than the limit.
    pub read: fn(&Path, &str, u64) -> Option<Vec<u8>>,
    /// Changes when the lines may have got other authors.
    pub revision: fn(&Path) -> Result<String, &'static str>,
    /// Who changed the lines of this text of the file, saved or not; the spans ascend. Here and in `revision` an
    /// error is the words to show in their place.
    pub blame: fn(&Path, &[u8]) -> Result<Vec<BlameSpan>, &'static str>,
}

impl Point for FileHistory {
    const ID: PointId = PointId { host: "editor", name: "file-history" };
    type Contribution = FileHistory;
}

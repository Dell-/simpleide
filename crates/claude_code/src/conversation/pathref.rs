//! Paths in text as candidates, and the batch check that makes them links.

use std::ops::Range;
use std::path::{Path, PathBuf};

/// What prose puts before a path (not `.`: `../x` and `./x` start with it) and after it.
const BEFORE: &[char] = &['`', '\'', '"', '(', '<', '['];
const AFTER: &[char] = &['`', '\'', '"', ')', '>', ']', ',', ';', ':', '!', '?', '.'];

/// A piece of text that looks like a path; nothing was checked on the disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathRef {
    /// The path as written (without quotes, backticks and trailing punctuation).
    pub text: String,
    /// Where it is in the scanned text, in bytes.
    pub range: Range<usize>,
}

/// The path candidates of `text`, in order: the words with a `/` in them, a URL excepted. Reads no disk.
pub fn path_refs(text: &str) -> Vec<PathRef> {
    let mut refs = Vec::new();
    let mut offset = 0;
    for word in text.split_inclusive(char::is_whitespace) {
        let trimmed = word.trim_end().trim_end_matches(AFTER);
        let lead = trimmed.len() - trimmed.trim_start_matches(BEFORE).len();
        let path = &trimmed[lead..];
        if path.contains('/') && !path.contains("://") {
            let start = offset + lead;
            refs.push(PathRef { text: path.to_string(), range: start..start + path.len() });
        }
        offset += word.len();
    }
    refs
}

/// The one batch check: for each candidate, in order, the absolute path when it is inside `folder` and exists (a
/// link resolving out of the folder is outside), else `None`. A plain blocking function: the component calls it on
/// the background executor, never on the UI thread.
pub fn check_paths(folder: &Path, candidates: &[PathRef]) -> Vec<Option<PathBuf>> {
    let Ok(folder) = folder.canonicalize() else {
        return vec![None; candidates.len()];
    };
    // `join` of an absolute path is that path; `canonicalize` fails for a missing one and resolves links and `..`.
    candidates.iter().map(|candidate| folder.join(&candidate.text).canonicalize().ok().filter(|found| found.starts_with(&folder))).collect()
}

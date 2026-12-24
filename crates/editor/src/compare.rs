//! The patch between the disk's version of a file and the text of its tab, for the kit's diff view.

use std::fmt::Write as _;
use std::ops::Range;
use std::time::Duration;

use similar::{ChangeTag, TextDiff};

use crate::file;

/// Without a limit two large texts with little in common are matched for seconds.
const MATCH_WITHIN: Duration = Duration::from_millis(500);

/// The kit shapes whole lines on the UI thread: with a line of this many bytes a pair held it for about 70 ms, with
/// one of 100 KB for about 100 ms.
pub const LONGEST_LINE: usize = 64 * 1024;

/// Whether a line of `text` is too long for the view. Scans the text; run it on a background executor.
pub fn too_long_to_show(text: &str) -> bool {
    file::has_line_over(text, LONGEST_LINE)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Patch {
    pub text: String,
    /// Runs of lines only the disk's text has, as 1-based line numbers in it.
    pub removed: Vec<Range<usize>>,
    /// Runs of lines only the tab's text has, in its own numbering.
    pub inserted: Vec<Range<usize>>,
}

/// Both texts whole, as one hunk: the view shows the files, not their changed parts. `name` goes in the header.
/// Past `MATCH_WITHIN` the lines not matched yet count as changed; both texts stay whole.
/// Scans and copies both texts; run it on a background executor.
pub fn patch(disk: &str, edits: &str, name: &str) -> Patch {
    patch_within(disk, edits, name, MATCH_WITHIN)
}

/// `patch` with its own limit for the matching.
pub fn patch_within(disk: &str, edits: &str, name: &str, match_within: Duration) -> Patch {
    // Cut at `\n` only, as the kit reads a patch: a `\r` of its own stays in its line.
    let old: Vec<&str> = disk.split_inclusive('\n').collect();
    let new: Vec<&str> = edits.split_inclusive('\n').collect();
    // A quote or a control character would be read as part of the header's syntax.
    let name: String = name.chars().map(|c| if c == '"' || c.is_control() { '_' } else { c }).collect();
    let first = |lines: &[&str]| usize::from(!lines.is_empty());
    let mut text =
        format!("--- a/{name}\n+++ b/{name}\n@@ -{},{} +{},{} @@\n", first(&old), old.len(), first(&new), new.len());
    let (mut removed, mut inserted) = (Vec::new(), Vec::new());
    let mut config = TextDiff::configure();
    config.timeout(match_within);
    for change in config.diff_slices(&old, &new).iter_all_changes() {
        let sign = match change.tag() {
            ChangeTag::Equal => ' ',
            ChangeTag::Delete => {
                mark(&mut removed, change.old_index());
                '-'
            }
            ChangeTag::Insert => {
                mark(&mut inserted, change.new_index());
                '+'
            }
        };
        let line = change.value();
        // Writing into a String does not fail.
        let _ = write!(text, "{sign}{line}");
        if !line.ends_with('\n') {
            text.push_str("\n\\ No newline at end of file\n");
        }
    }
    Patch { text, removed, inserted }
}

/// The runs of lines that match or changed between `old` and `new`, in order: the lines of each.
/// Scans both; run it on a background executor.
pub(crate) fn line_runs(old: &[&str], new: &[&str]) -> Vec<(Range<usize>, Range<usize>)> {
    let mut config = TextDiff::configure();
    config.timeout(MATCH_WITHIN);
    config.diff_slices(old, new).ops().iter().map(|op| (op.old_range(), op.new_range())).collect()
}

fn mark(runs: &mut Vec<Range<usize>>, index: Option<usize>) {
    let Some(line) = index.map(|index| index + 1) else { return };
    match runs.last_mut() {
        Some(run) if run.end == line => run.end += 1,
        _ => runs.push(line..line + 1),
    }
}

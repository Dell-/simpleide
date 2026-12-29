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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineChange {
    Added,
    Modified,
    Deleted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineHunk {
    /// Byte ranges in the committed and current text, respectively.
    pub before: Range<usize>,
    pub after: Range<usize>,
    /// Zero-based buffer rows in the current text. Empty for a deletion.
    pub rows: Range<usize>,
}

impl LineHunk {
    pub fn kind(&self) -> LineChange {
        if self.after.is_empty() {
            LineChange::Deleted
        } else if self.before.is_empty() {
            LineChange::Added
        } else {
            LineChange::Modified
        }
    }
}

/// The changed runs and the text on each side of the change.
pub fn line_hunks(base: &str, current: &str) -> Vec<LineHunk> {
    if base == current {
        return Vec::new();
    }
    let old: Vec<_> = base.split_inclusive('\n').collect();
    let new: Vec<_> = current.split_inclusive('\n').collect();
    let old_offsets = byte_offsets(&old);
    let new_offsets = byte_offsets(&new);
    line_runs(&old, &new)
        .into_iter()
        .filter_map(|(before, after)| {
            (old[before.clone()] != new[after.clone()]).then(|| LineHunk {
                before: old_offsets[before.start]..old_offsets[before.end],
                after: new_offsets[after.start]..new_offsets[after.end],
                rows: after,
            })
        })
        .collect()
}

fn byte_offsets(lines: &[&str]) -> Vec<usize> {
    let mut offsets = Vec::with_capacity(lines.len() + 1);
    offsets.push(0);
    for line in lines {
        offsets.push(offsets.last().unwrap() + line.len());
    }
    offsets
}

#[cfg(test)]
mod line_hunk_tests {
    use super::*;

    #[test]
    fn line_marks_cover_whole_lines_and_anchor_deletions_in_the_current_text() {
        let base = "delete me\nkeep\nold\nanchor\nlast\n";
        let current = "keep\nédit\nanchor\nlast\nnew\n";
        let hunks = line_hunks(base, current);
        let changes: Vec<_> = hunks
            .iter()
            .map(|hunk| (hunk.kind(), hunk.rows.clone(), &base[hunk.before.clone()], &current[hunk.after.clone()]))
            .collect();
        assert_eq!(
            changes,
            [
                (LineChange::Deleted, 0..0, "delete me\n", ""),
                (LineChange::Modified, 1..2, "old\n", "édit\n"),
                (LineChange::Added, 4..5, "", "new\n"),
            ]
        );
        assert_eq!(line_hunks("keep\nlast\n", "keep\n")[0].after, 5..5);
        assert_eq!(line_hunks("", "new")[0].after, 0..3);
        assert!(line_hunks(current, current).is_empty());
    }
}

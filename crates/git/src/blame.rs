//! Who last changed each line of a text, by Git.

use std::collections::HashMap;
use std::ffi::OsString;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use crate::command::{ANSWER, Failed, SEARCH, command, output, run, working_tree_command};
use crate::head::is_link;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlameSpan {
    /// Zero-based rows in the text passed to Git.
    pub rows: Range<usize>,
    pub attribution: Option<Arc<Attribution>>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Attribution {
    pub author: String,
    pub date: String,
}

/// The commit can change independently of the file's blob, for example after an amend.
pub fn blame_revision(path: &Path) -> Result<String, Failed> {
    let output = output(path.parent().ok_or(Failed::Refused)?, &["rev-parse", "--verify", "HEAD"])?;
    Ok(String::from_utf8_lossy(&output).trim_end().to_owned())
}

/// Attributes the editor's buffer, including lines modified since it was read.
pub fn blame(path: &Path, text: &[u8]) -> Result<Vec<BlameSpan>, Failed> {
    let (Some(root), Some(file), false) = (path.parent(), path.file_name(), is_link(path)) else {
        return Err(Failed::Refused);
    };
    let mut name = OsString::from("./");
    name.push(file);
    // `--contents` passes the text through the file's filter; `--no-textconv` keeps a converter out.
    let mut command = working_tree_command(root)?;
    command.args(["blame", "--no-textconv", "--incremental", "--encoding=UTF-8", "--contents", "-", "--"]).arg(name);
    spans(root, &String::from_utf8_lossy(&run(command, text, SEARCH)?)).unwrap_or(Err(Failed::Refused))
}

/// None when Git printed something else than blame does.
fn spans(root: &Path, output: &str) -> Option<Result<Vec<BlameSpan>, Failed>> {
    let mut authors = HashMap::new();
    let mut spans = Vec::new();
    let mut lines = output.lines();
    while let Some(header) = lines.next() {
        let mut fields = header.split_ascii_whitespace();
        let commit = fields.next()?;
        fields.next()?; // The line in the original file.
        let start = fields.next()?.parse::<usize>().ok()?.checked_sub(1)?;
        let end = start.checked_add(fields.next()?.parse().ok()?)?;
        let mut name = None;
        loop {
            let (key, value) = lines.next()?.split_once(' ').unwrap_or(("", ""));
            match key {
                "author" => name = Some(value),
                "filename" => break,
                _ => {}
            }
        }
        // Incremental output reports authorship metadata only on the first span of each commit.
        if let Some(name) = name.filter(|_| commit.bytes().any(|byte| byte != b'0')) {
            authors.insert(commit, name);
        }
        spans.push((start..end, commit));
    }
    let commits = match attributions(root, &authors) {
        Ok(commits) => commits,
        Err(failed) => return Some(Err(failed)),
    };
    spans.sort_unstable_by_key(|(rows, _)| rows.start);
    let spans = spans.into_iter().map(|(rows, commit)| BlameSpan { rows, attribution: commits.get(commit).cloned() });
    Some(Ok(spans.collect()))
}

fn attributions<'a>(root: &Path, authors: &HashMap<&'a str, &str>) -> Result<HashMap<&'a str, Arc<Attribution>>, Failed> {
    if authors.is_empty() {
        return Ok(HashMap::new());
    }
    // Git formats each author's date in its recorded time zone. Read all the dates in one call.
    let revisions = authors.keys().copied().collect::<Vec<_>>().join("\n");
    let mut command = command(root)?;
    command.args([
        "log",
        "--no-walk=unsorted",
        "--no-show-signature",
        "--format=%H%x00%ad",
        "--date=format:%d.%m.%Y",
        "--stdin",
    ]);
    let output = run(command, revisions.as_bytes(), ANSWER)?;
    Ok(
        std::str::from_utf8(&output)
            .map_err(|_| Failed::Refused)?
            .lines()
            .filter_map(|line| {
                let (revision, date) = line.split_once('\0')?;
                let (&revision, &author) = authors.get_key_value(revision)?;
                Some((revision, Arc::new(Attribution { author: author.into(), date: date.into() })))
            })
            .collect(),
    )
}

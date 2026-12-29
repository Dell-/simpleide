//! The keys files: the lines of `<state>/keys` and of a project's `.side/keys`, read and written.

use std::path::{Path, PathBuf};
use std::time::Instant;

use super::table::MAX_KEYS;
use super::{Edit, Key, Refusal, Table};
use crate::level_file::{LevelError, LevelFile, ProjectLines};
use crate::places::Places;
use crate::side::{self, Document, Pairs};

const HEADER: &str = "# simple-ide: keyboard shortcuts";
const FILE: LevelFile = LevelFile { name: side::KEYS, header: HEADER };

/// The pairs of a keys file in file order, `format` excluded; the values are not judged yet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lines(pub(super) Vec<(String, Vec<u8>)>);

/// Why one line is refused; `line` is its name, as `linux.save`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineFault {
    Twice {
        line: String,
    },
    Refused {
        line: String,
        refusal: Refusal,
    },
    /// More than 8 keys.
    TooMany {
        line: String,
    },
}

impl LineFault {
    pub fn line(&self) -> &str {
        match self {
            LineFault::Twice { line } | LineFault::Refused { line, .. } | LineFault::TooMany { line } => line,
        }
    }

    /// Why, as a notice says it; the value of the line is not quoted.
    pub fn reason(&self) -> String {
        let line = self.line();
        match self {
            LineFault::Twice { .. } => format!("{line} is there twice"),
            LineFault::Refused { refusal: Refusal::NotAKey, .. } => format!("{line} has something that is not a key"),
            LineFault::Refused { refusal: Refusal::Alone, .. } => {
                format!("{line} has a key that needs Ctrl, Alt or Cmd")
            }
            LineFault::Refused { refusal: Refusal::Fixed { row }, .. } => {
                format!("{line} has the key of {row}, which cannot be moved")
            }
            LineFault::TooMany { .. } => format!("{line} has more than {MAX_KEYS} keys"),
        }
    }
}

pub type KeysError = LevelError;

/// No file: no lines.
pub fn read_global(places: &Places) -> Result<Lines, KeysError> {
    Ok(Lines(FILE.read_global(places)?.unwrap_or_default()))
}

pub fn global_file(places: &Places) -> PathBuf {
    FILE.global(places)
}

/// What `.side/keys` of a project holds for this installation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectKeys {
    /// No lines for a file that never was.
    Lines(Lines),
    /// The user stays on the defaults for the file.
    Refused,
    /// This project had the file, and it is gone.
    Deleted,
}

/// The lines of the project's file, used only as far as `signed` knows it.
pub fn read_project(places: &Places, project: &Path) -> Result<ProjectKeys, KeysError> {
    Ok(match FILE.read_project(places, project)? {
        ProjectLines::Lines(pairs) => ProjectKeys::Lines(Lines(pairs)),
        ProjectLines::Refused => ProjectKeys::Refused,
        ProjectLines::Deleted => ProjectKeys::Deleted,
    })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectWrite {
    /// What the undo brings back.
    pub were: Vec<Edit>,
    /// The file was deleted outside and is made again.
    pub restored: bool,
}

/// `held`: the lines that the window has from its last read. A file in use is edited by line; in place of any other that
/// may be written, `held` and the edits make the whole file.
pub fn write_project(
    places: &Places,
    project: &Path,
    table: &Table,
    held: &Lines,
    edits: &[Edit],
) -> Result<ProjectWrite, KeysError> {
    let change = |current: &Pairs| edited(table, &Lines(current.clone()), edits);
    let (done, were) = FILE.change_project(places, project, &held.0, edits.is_empty(), change)?;
    let were = if done.in_use { were } else { Vec::new() };
    Ok(ProjectWrite { were, restored: done.restored })
}

/// Replaces or removes the lines of `edits` in the file; `deadline` bounds the wait for the lock. The lines that
/// `Table::read` refuses go too, and a file that is not lines is set aside first. A window shows the defaults for a
/// refused file, so the answer holds, for each edited row that had a good line in one, the edit that brings it back.
pub fn write_global(places: &Places, table: &Table, edits: &[Edit], deadline: Instant) -> Result<Vec<Edit>, KeysError> {
    if edits.is_empty() {
        return Ok(Vec::new());
    }
    FILE.change_global(places, deadline, |current| {
        let current = Lines(current.cloned().unwrap_or_default());
        let (document, were) = edited(table, &current, edits);
        let pairs = document.pairs();
        ((pairs != current.0).then_some(pairs), were)
    })
}

/// The file that the edits leave of `current`, its owned names those of the edits and of the refused lines, and what the
/// undo brings back.
fn edited(table: &Table, current: &Lines, edits: &[Edit]) -> (Document, Vec<Edit>) {
    let faults = table.read(current).err().unwrap_or_default();
    let mut owned: Vec<&str> = faults.iter().map(LineFault::line).collect();
    let names: Vec<String> = edits.iter().map(|edit| format!("{}.{}", table.system().prefix(), edit.row)).collect();
    let mut pairs = Pairs::new();
    let mut were = Vec::new();
    for (edit, name) in edits.iter().zip(&names) {
        let mut keys = edit.keys.clone();
        if !faults.is_empty()
            && let Some(good) = good_line(table, current, name, &edit.row)
        {
            were.push(Edit { row: edit.row.clone(), keys: Some(good.clone()), moved: Vec::new() });
            // The edit of a row that only loses keys was made without its line: the line itself loses them.
            if !edit.moved.is_empty() {
                let mut left = good.clone();
                left.retain(|key| !edit.moved.contains(key));
                if left.len() == good.len() {
                    continue;
                }
                keys = Some(left);
            }
        }
        if let Some(keys) = keys {
            let value: Vec<&str> = keys.iter().map(Key::as_str).collect();
            pairs.push((name.clone(), value.join(", ").into_bytes()));
        }
        owned.push(name);
    }
    let merged = side::merge(&Document::new(HEADER, &owned, pairs), current.0.clone(), None);
    (Document::new(HEADER, &owned, merged), were)
}

fn good_line(table: &Table, current: &Lines, name: &str, row: &str) -> Option<Vec<Key>> {
    let own = current.0.iter().filter(|(line, _)| line == name).cloned().collect();
    table.read(&Lines(own)).ok()?.get(row).map(<[Key]>::to_vec)
}

//! What the shown list holds and how its highlight moves.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::FolderErrorKind;
use crate::recent::{Entry, RecentList};

/// What the check of a row's folder says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowState {
    /// No answer yet: the row looks normal.
    Unchecked,
    Ready,
    Missing(FolderErrorKind),
    /// This window's own project: "This window", never offered to open or remove.
    ThisWindow,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub entry: Entry,
    pub state: RowState,
}

/// Check results by path: `Ok(())` = the folder is there, `Err(kind)` = it cannot be reached; no key = not checked yet.
pub type Checks = HashMap<PathBuf, Result<(), FolderErrorKind>>;

/// The shown rows: the list filtered by `RecentList::filter`, in list order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rows {
    rows: Vec<Row>,
}

impl Rows {
    /// `text` is the field's text, `this_window` the open project (its row is `ThisWindow` whatever its check says).
    pub fn new(
        list: &RecentList,
        text: &str,
        home: Option<&Path>,
        this_window: Option<&Path>,
        checks: &Checks,
    ) -> Rows {
        let rows = list
            .filter(text, home)
            .into_iter()
            .map(|entry| {
                let state = if this_window == Some(entry.path.as_path()) {
                    RowState::ThisWindow
                } else {
                    match checks.get(&entry.path) {
                        None => RowState::Unchecked,
                        Some(Ok(())) => RowState::Ready,
                        Some(Err(kind)) => RowState::Missing(*kind),
                    }
                };
                Row { entry: entry.clone(), state }
            })
            .collect();
        Rows { rows }
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }
}

/// The highlighted row (an index into the shown rows), or none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Highlight(Option<usize>);

impl Highlight {
    pub fn row(self) -> Option<usize> {
        self.0
    }

    /// At show: the first row; in the popup (`popup`) the first row that is not this window's.
    pub fn at_show(states: &[RowState], popup: bool) -> Highlight {
        let row = states.iter().position(|state| !(popup && *state == RowState::ThisWindow));
        Highlight(row)
    }

    /// On `row`: a highlighted project that moved up or down when another row went away.
    pub fn at(row: usize) -> Highlight {
        Highlight(Some(row))
    }

    /// One row up / down of `count` shown rows; stops at both ends (no wrap).
    pub fn up(self, count: usize) -> Highlight {
        Highlight(self.0.filter(|_| count > 0).map(|row| row.saturating_sub(1)))
    }

    pub fn down(self, count: usize) -> Highlight {
        Highlight(self.0.filter(|_| count > 0).map(|row| (row + 1).min(count - 1)))
    }

    /// After the row `removed` is gone and `remaining` rows are shown: the next row, else the previous, else none.
    pub fn after_removal(removed: usize, remaining: usize) -> Highlight {
        if remaining == 0 {
            return Highlight(None);
        }
        Highlight(Some(removed.min(remaining - 1)))
    }

    /// After the filter changed to `count` shown rows: the first shown row, none when no row is shown.
    pub fn after_filter(count: usize) -> Highlight {
        Highlight((count > 0).then_some(0))
    }
}

/// A path shortened to `room` (in the units of `width_of`): the start and the last folders stay, "…" stands between;
/// by characters, never inside one; a name too long ends with "…"; the text itself when it fits.
pub fn cut_middle(text: &str, width_of: impl Fn(&str) -> f32, room: f32) -> String {
    if width_of(text) <= room {
        return text.to_owned();
    }
    let parts: Vec<&str> = text.split('/').collect();
    // A leading "/" makes the first part empty: the first folder is then the second part.
    let head_len = if parts[0].is_empty() { 2 } else { 1 };
    if parts.len() > head_len + 1 {
        let head = parts[..head_len].join("/");
        for tail_len in (1..parts.len() - head_len).rev() {
            let candidate = format!("{head}/…/{}", parts[parts.len() - tail_len..].join("/"));
            if width_of(&candidate) <= room {
                return candidate;
            }
        }
    }
    cut_end(text, width_of, room)
}

/// The longest start of `text` that, with "…", fits `room`; "…" alone when nothing else does.
pub fn cut_end(text: &str, width_of: impl Fn(&str) -> f32, room: f32) -> String {
    let mut best = String::from("…");
    let mut start = String::new();
    for ch in text.chars() {
        start.push(ch);
        let candidate = format!("{start}…");
        if width_of(&candidate) > room {
            break;
        }
        best = candidate;
    }
    best
}

#[cfg(test)]
mod tests;

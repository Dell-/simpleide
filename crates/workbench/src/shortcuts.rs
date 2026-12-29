//! Keyboard shortcuts without GPUI: keys, the rows that have them and the levels that change them.

use std::collections::BTreeMap;

mod files;
mod key;
mod layout;
mod table;

pub use files::{
    KeysError, LineFault, Lines, ProjectKeys, ProjectWrite, global_file, read_global, read_project, write_global,
    write_project,
};
pub use key::Key;
pub use layout::Layout;
pub use table::Table;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Linux,
    Macos,
    Windows,
}

impl System {
    pub fn name(self) -> &'static str {
        match self {
            System::Linux => "Linux",
            System::Macos => "macOS",
            System::Windows => "Windows",
        }
    }

    pub fn prefix(self) -> &'static str {
        match self {
            System::Linux => "linux",
            System::Macos => "macos",
            System::Windows => "windows",
        }
    }
}

/// `Some` when the place leaves the key to what runs in it: the words the page shows, `{key}` in them for the key.
pub type Keeps = fn(key: &str) -> Option<&'static str>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Anywhere,
    Window,
    In(&'static str),
}

#[derive(Clone)]
pub struct PlaceRule {
    pub id: &'static str,
    pub keeps: Option<Keeps>,
    /// Delete, Backspace and Insert alone can be keys here: no text is typed.
    pub bare_delete: bool,
}

/// `Bound`: fixed, bound by us or the kit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Changeable,
    Bound,
    Handler,
    Program,
}

/// `keys`: the defaults, or every key a fixed row shows.
#[derive(Clone)]
pub struct Row {
    pub id: &'static str,
    pub place: Place,
    pub kind: Kind,
    pub keys: Vec<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Default,
    Global,
    Project,
}

/// The changed rows of one level on one system; an empty list is "no key".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes(BTreeMap<String, Vec<Key>>);

impl Changes {
    pub fn get(&self, row: &str) -> Option<&[Key]> {
        self.0.get(row).map(Vec::as_slice)
    }

    pub fn rows(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }

    /// The answer undoes it.
    pub fn apply(&mut self, edits: &[Edit]) -> Vec<Edit> {
        let mut undo: Vec<Edit> = edits
            .iter()
            .map(|edit| {
                let before = match &edit.keys {
                    Some(keys) => self.0.insert(edit.row.clone(), keys.clone()),
                    None => self.0.remove(&edit.row),
                };
                Edit { row: edit.row.clone(), keys: before, moved: Vec::new() }
            })
            .collect();
        undo.reverse();
        undo
    }
}

/// `None`: the row has no value of its own at that level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub row: String,
    pub keys: Option<Vec<Key>>,
    /// For a row that only loses keys by a change of another: the keys that other row is given.
    pub moved: Vec<Key>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Levels {
    pub global: Changes,
    pub project: Changes,
}

/// `free`: (place, key) that a window row has and the place keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InForce {
    pub binds: Vec<(&'static str, Key)>,
    pub free: Vec<(&'static str, Key)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotAKey,
    Alone,
    Fixed { row: &'static str },
}

/// What else a key does that is given to a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clash {
    /// It can be moved here; that row loses it.
    SamePlace {
        row: &'static str,
    },
    /// An inner row has it, and wins there.
    InnerWins {
        row: &'static str,
    },
    /// A window row has it, and loses it in this place.
    WinsOver {
        row: &'static str,
    },
    Kept {
        place: &'static str,
        note: &'static str,
    },
    /// The program in the terminal no longer gets it.
    FromProgram {
        row: &'static str,
    },
}

/// A mistake in what the parts gave; the row is left out or keeps a key less.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    TwoRows { row: &'static str },
    NoPlace { row: &'static str },
    BadKey { row: &'static str, key: &'static str },
    SameKey { row: &'static str, other: &'static str },
}

#[cfg(test)]
mod files_tests;
#[cfg(test)]
mod key_tests;
#[cfg(test)]
mod layout_tests;
#[cfg(test)]
mod table_tests;
#[cfg(test)]
mod write_tests;

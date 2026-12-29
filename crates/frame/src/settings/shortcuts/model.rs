//! What the page shows, read from the shortcuts: its columns, groups, rows, cells and grey lines.

use contract::shortcuts::{Keys, Place, Row, Section, Shown, WINDOW};
use workbench::shortcuts::{Changes, Key, Level, Levels, System};

use super::super::caps;
use super::words::{self, in_force};
use crate::shortcuts::{Shortcuts, of_system};

pub(super) struct Model {
    /// This computer's, the only one whose keys the page shows.
    pub system: System,
    pub groups: Vec<Group>,
}

pub(super) struct Group {
    pub section: &'static Section,
    pub rows: Vec<Entry>,
}

pub(super) struct Entry {
    pub row: &'static Row,
    pub cell: Cell,
    /// The grey lines under the name.
    pub grey: Vec<String>,
    /// A row changed on the shown side: the keys of the level below, which a reset brings back.
    pub below: Option<Vec<Key>>,
    /// The lines under the keys.
    pub states: Vec<String>,
}

pub(super) fn system_name(system: System) -> &'static str {
    match system {
        System::Macos => "macOS",
        System::Windows => "Windows",
        System::Linux => "Linux",
    }
}

pub(super) enum Cell {
    Changeable(Vec<Key>),
    Fixed(&'static [Shown]),
}

impl Cell {
    /// The cell as one text, its keys as `write` gives them: a cap's or in words.
    pub(super) fn written(&self, system: System, write: fn(&str, System) -> String) -> String {
        let written = |key: &str| write(key, system);
        match self {
            Cell::Changeable(keys) if keys.is_empty() => "No key".to_owned(),
            Cell::Changeable(keys) => keys.iter().map(|key| written(key.as_str())).collect::<Vec<_>>().join(", "),
            Cell::Fixed(shown) => shown
                .iter()
                .map(|shown| match shown {
                    Shown::Keys(keys) => keys.iter().map(|key| written(key)).collect::<Vec<_>>().join(" / "),
                    Shown::Words(words) => (*words).to_owned(),
                })
                .collect::<Vec<_>>()
                .join(", "),
        }
    }
}

/// `side`: the level whose keys the page shows.
pub(super) fn read(shortcuts: &Shortcuts, side: Level) -> Model {
    let system = shortcuts.system();
    let groups = shortcuts
        .sections()
        .iter()
        .map(|section| {
            let rows = section.rows.iter().filter(|row| has_keys(row, system));
            Group { section: section.section, rows: rows.map(|row| entry(shortcuts, row, side)).collect() }
        })
        .filter(|group| !group.rows.is_empty())
        .collect();
    Model { system, groups }
}

/// A fixed row without a key on `system` has nothing to show there; a changeable one can be given a key.
fn has_keys(row: &Row, system: System) -> bool {
    match row.keys {
        Keys::Changeable { .. } => true,
        Keys::Fixed { shown, .. } => !of_system(shown, system).is_empty(),
    }
}

fn entry(shortcuts: &Shortcuts, row: &'static Row, side: Level) -> Entry {
    let system = shortcuts.system();
    let keys = in_force(shortcuts, row.id, side);
    let note = of_system(row.note, system);
    let mut grey: Vec<String> = (!note.is_empty()).then(|| note.to_owned()).into_iter().collect();
    if row.place == WINDOW {
        grey.extend(shortcuts.places().iter().filter_map(|place| kept_line(place, &keys, system)));
    }
    let (cell, below, states) = match row.keys {
        Keys::Changeable { .. } => {
            let below = changed_at(shortcuts, row.id, side);
            let states = words::state_lines(shortcuts, row.id, side, below.as_deref());
            (Cell::Changeable(keys), below, states)
        }
        Keys::Fixed { shown, .. } => (Cell::Fixed(of_system(shown, system)), None, Vec::new()),
    };
    Entry { row, cell, grey, below, states }
}

/// The keys of the level below `level`, when `row` is changed at it.
pub(super) fn changed_at(shortcuts: &Shortcuts, row: &str, level: Level) -> Option<Vec<Key>> {
    let below = keys_under(shortcuts, row, level);
    let changed = changes(shortcuts.levels(), level).get(row).is_some() || below != in_force(shortcuts, row, level);
    changed.then_some(below)
}

pub(super) fn changes(levels: &Levels, side: Level) -> &Changes {
    if side == Level::Project { &levels.project } else { &levels.global }
}

/// The keys of the level below `side`, which a reset on it brings back.
pub(super) fn keys_under(shortcuts: &Shortcuts, row: &str, side: Level) -> Vec<Key> {
    let table = shortcuts.table(shortcuts.system());
    match side {
        Level::Project => table.keys(row, shortcuts.levels(), Level::Global).0,
        _ => table.keys(row, &Levels::default(), Level::Global).0,
    }
}

pub(super) fn keys_below(keys: &[Key], system: System) -> String {
    let written: Vec<String> = keys.iter().map(|key| caps::drawn(key.as_str(), system)).collect();
    if written.is_empty() { "no key".to_owned() } else { written.join(", ") }
}

/// What `place` does with the keys of a row of the window that it keeps, and which of the others still act there.
fn kept_line(place: &Place, keys: &[Key], system: System) -> Option<String> {
    let keeps = place.keeps?;
    let mut kept = Vec::new();
    let mut acting = Vec::new();
    for key in keys {
        let written = caps::drawn(key.as_str(), system);
        match keeps(key.as_str()) {
            Some(words) => kept.push(words.replace("{key}", &written)),
            None => acting.push(written),
        }
    }
    if kept.is_empty() {
        return None;
    }
    match acting.split_last() {
        Some((only, [])) => kept.push(format!("{only} works there.")),
        Some((last, others)) => kept.push(format!("{} and {last} work there.", others.join(", "))),
        None => {}
    }
    Some(kept.join(" "))
}

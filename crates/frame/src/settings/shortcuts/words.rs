//! What an open row says about a press and about the keys it would save.

use workbench::shortcuts::{Clash, Edit, Key, Level, Refusal, System};

use super::super::caps;
use super::model;
use crate::shortcuts::Shortcuts;

pub(super) struct Sentence {
    /// Drawn with the warning sign: a refusal, or a key that another row of the same place has.
    pub warning: bool,
    pub text: String,
}

/// The key of a press, when `row` with `boxes` may take it; else why not.
pub(super) fn taken(shortcuts: &Shortcuts, row: &str, boxes: &[Key], press: Option<Key>) -> Result<Key, String> {
    let system = shortcuts.system();
    let not_a_key = || "This key cannot be a shortcut. Press another one.".to_owned();
    let key = press.ok_or_else(not_a_key)?;
    // Asked first: under such a layout the pressed key may not be the one the system tells, so it is not named.
    if !shortcuts.layout().can_record(&key) {
        return Err("A key with a sign cannot be told apart in the Ukrainian layout. Switch to a Latin layout and \
                    press it again."
            .to_owned());
    }
    let written = caps::drawn(key.as_str(), system);
    match shortcuts.table(system).check(row, key.as_str()) {
        Err(Refusal::NotAKey) => Err(not_a_key()),
        Err(Refusal::Alone) => {
            let add = if system == System::Macos { "⌘, ⌃ or ⌥" } else { "Ctrl or Alt" };
            Err(format!("{written} alone cannot be a shortcut. Add {add}."))
        }
        Err(Refusal::Fixed { row }) => {
            let (name, group) = named(shortcuts, row);
            Err(format!("{written} is “{name}” ({group}) and cannot be moved."))
        }
        Ok(key) if boxes.contains(&key) => Err(format!("{written} is already here.")),
        Ok(key) => Ok(key),
    }
}

/// What the keys that `row` would newly have meet, the rows of the same place first.
pub(super) fn clashes(shortcuts: &Shortcuts, row: &str, boxes: &[Key], side: Level) -> Vec<Sentence> {
    let system = shortcuts.system();
    let held = in_force(shortcuts, row, side);
    let mut sentences = Vec::new();
    for key in boxes.iter().filter(|key| !held.contains(key)) {
        let written = caps::drawn(key.as_str(), system);
        for clash in shortcuts.table(system).clashes(row, key, shortcuts.levels(), side) {
            let warning = matches!(clash, Clash::SamePlace { .. });
            let text = match clash {
                Clash::SamePlace { row: other } => {
                    let name = named(shortcuts, other).0;
                    let mut left = in_force(shortcuts, other, side);
                    left.retain(|key| !boxes.contains(key));
                    let after = if left.is_empty() {
                        "has no key".to_owned()
                    } else {
                        format!("keeps {}", model::keys_below(&left, system))
                    };
                    let there = match side {
                        Level::Project => format!(", in {},", shortcuts.project_name()),
                        _ => ",".to_owned(),
                    };
                    format!(
                        "{written} is the key of “{name}”, which works in the same place. If you move it here{there} \
                         “{name}” {after}."
                    )
                }
                Clash::InnerWins { row: other } => {
                    let (name, group) = named(shortcuts, other);
                    format!("{written} is also “{name}” ({group}). There it stays “{name}”.")
                }
                Clash::WinsOver { row: other } => {
                    let (name, group) = named(shortcuts, other);
                    format!("{written} is also “{name}” ({group}). Where this row works, it no longer does that.")
                }
                Clash::Kept { note, .. } => note.replace("{key}", &written),
                Clash::FromProgram { row: other } => {
                    let name = named(shortcuts, other).0;
                    format!("Programs in the terminal no longer get {written}. At the prompt it is “{name}”.")
                }
            };
            sentences.push(Sentence { warning, text });
        }
    }
    sentences.sort_by_key(|sentence| !sentence.warning);
    sentences
}

/// What `row` says under its keys on `side`: what a reset brings back, and what the other side does with it.
pub(super) fn state_lines(shortcuts: &Shortcuts, row: &str, side: Level, below: Option<&[Key]>) -> Vec<String> {
    let system = shortcuts.system();
    let project = shortcuts.project_name();
    let written = |keys: &[Key]| model::keys_below(keys, system);
    let changed_globally = side == Level::Project && model::changed_at(shortcuts, row, Level::Global).is_some();
    let own = in_force(shortcuts, row, Level::Project);
    let mut lines = Vec::new();
    match below {
        Some(keys) => {
            let level = if changed_globally { "Global" } else { "Default" };
            lines.push(format!("{level}: {}", written(keys)));
        }
        None if changed_globally => lines.push("Changed in Global".to_owned()),
        None => {}
    }
    if side != Level::Project && shortcuts.levels().project.get(row).is_some() {
        lines.push(format!("{project} uses {}", written(&own)));
    }
    for key in in_force(shortcuts, row, Level::Global).into_iter().filter(|key| !own.contains(key)) {
        for clash in shortcuts.table(system).clashes(row, &key, shortcuts.levels(), Level::Project) {
            if let Clash::SamePlace { row: other } = clash {
                let key = caps::drawn(key.as_str(), system);
                lines.push(format!("{key} is “{}” in {project}", named(shortcuts, other).0));
            }
        }
    }
    lines
}

/// The bottom line after `row` is given `keys` by `edits`, its own first. Asked before the change is made.
pub(super) fn changed(
    shortcuts: &Shortcuts,
    row: &str,
    keys: &[Key],
    edits: &[Edit],
    reset: bool,
    side: Level,
) -> String {
    let system = shortcuts.system();
    let name = named(shortcuts, row).0;
    let written = |keys: &[Key]| model::keys_below(keys, system);
    let losers = edits.iter().skip(1).filter_map(|edit| {
        let (lost, left): (Vec<Key>, Vec<Key>) =
            in_force(shortcuts, &edit.row, side).into_iter().partition(|key| keys.contains(key));
        (!lost.is_empty()).then(|| (named(shortcuts, &edit.row).0, lost, left))
    });
    let own = match reset {
        _ if keys.is_empty() => format!("“{name}” has no key now."),
        true => format!("“{name}” is {} again.", written(keys)),
        false => format!("“{name}” is now {}.", written(keys)),
    };
    if reset {
        let others = losers.map(|(other, _, left)| match left.as_slice() {
            [] => format!("“{other}” has no key now."),
            _ => format!("“{other}” keeps {}.", written(&left)),
        });
        return std::iter::once(own).chain(others).collect::<Vec<_>>().join(" ");
    }
    let moved: Vec<String> =
        losers.map(|(other, lost, _)| format!("{} moved from “{other}” to “{name}”.", written(&lost))).collect();
    if moved.is_empty() { own } else { moved.join(" ") }
}

/// A message about the project's keys names the project.
pub(super) fn of_side(shortcuts: &Shortcuts, side: Level, text: String) -> String {
    if side != Level::Project {
        return text;
    }
    format!("{} in {}.", text.strip_suffix('.').unwrap_or(&text), shortcuts.project_name())
}

pub(super) fn undone(shortcuts: &Shortcuts, side: Level) -> String {
    match side {
        Level::Project => format!("The last change in {} is undone.", shortcuts.project_name()),
        _ => "The last change is undone.".to_owned(),
    }
}

pub(super) fn all_reset(count: usize) -> String {
    if count == 1 { "1 shortcut is reset.".to_owned() } else { format!("{count} shortcuts are reset.") }
}

/// The first of `boxes` whose key `row` can only have by taking it from another row.
pub(super) fn first_taken(shortcuts: &Shortcuts, row: &str, boxes: &[Key], side: Level) -> Option<usize> {
    boxes.iter().position(|key| is_taken(shortcuts, row, key, side))
}

pub(super) fn taken_count(shortcuts: &Shortcuts, row: &str, boxes: &[Key], side: Level) -> usize {
    boxes.iter().filter(|key| is_taken(shortcuts, row, key, side)).count()
}

fn is_taken(shortcuts: &Shortcuts, row: &str, key: &Key, side: Level) -> bool {
    clashes(shortcuts, row, std::slice::from_ref(key), side).iter().any(|said| said.warning)
}

pub(super) fn in_force(shortcuts: &Shortcuts, row: &str, side: Level) -> Vec<Key> {
    shortcuts.table(shortcuts.system()).keys(row, shortcuts.levels(), side).0
}

pub(super) fn named(shortcuts: &Shortcuts, id: &str) -> (&'static str, &'static str) {
    let mut rows = shortcuts.sections().iter().flat_map(|section| section.rows.iter().map(move |row| (row, section)));
    rows.find(|(row, _)| row.id == id).map_or(("", ""), |(row, section)| (row.name, section.section.name))
}

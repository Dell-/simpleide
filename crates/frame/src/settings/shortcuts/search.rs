//! What the search finds: a row by its name, a grey line, or a key of this computer's system.

use contract::shortcuts::Shown;
use workbench::shortcuts::System;

use super::super::caps;
use super::model::{Cell, Entry, Model};

pub(super) const NOTHING: &str = "No shortcut matches the search.";

/// The groups and rows that hold `typed`, as indexes into `model`; a group without such a row is left out.
pub(super) fn found(model: &Model, typed: &str) -> Vec<(usize, Vec<usize>)> {
    let typed = plain(typed);
    let groups = model.groups.iter().enumerate().map(|(at, group)| {
        let rows = group.rows.iter().enumerate();
        let rows = rows.filter(|(_, entry)| typed.is_empty() || holds(entry, model.system, &typed));
        (at, rows.map(|(row, _)| row).collect::<Vec<_>>())
    });
    groups.filter(|(_, rows)| !rows.is_empty()).collect()
}

fn holds(entry: &Entry, system: System, typed: &str) -> bool {
    let has = |text: &str| plain(text).contains(typed);
    has(entry.row.name)
        || entry.grey.iter().any(|line| has(line))
        || forms(&entry.cell, system).iter().any(|form| has(form))
}

/// A cell's keys in every way they may be typed: as drawn, in words and as a keys file spells them.
fn forms(cell: &Cell, system: System) -> Vec<String> {
    let of_key = |key: &str| [caps::drawn(key, system), caps::words(key, system), key.to_owned()];
    match cell {
        Cell::Changeable(keys) => keys.iter().flat_map(|key| of_key(key.as_str())).collect(),
        Cell::Fixed(shown) => shown
            .iter()
            .flat_map(|shown| match shown {
                Shown::Keys(keys) => keys.iter().flat_map(|key| of_key(key)).collect(),
                Shown::Words(words) => vec![(*words).to_owned()],
            })
            .collect(),
    }
}

/// The modifiers as a macOS cap draws them: nothing stands between such a sign and what follows it.
const SIGNS: [char; 4] = ['⌃', '⌥', '⇧', '⌘'];

/// Without case, and alike however two parts of a key are joined, at the end of a half-typed one too: a space after a
/// word, nothing after a modifier's sign. A `+` or a `-` that is the key itself stays.
fn plain(text: &str) -> String {
    let mut chars = text.chars().flat_map(char::to_lowercase).peekable();
    let mut plain = String::new();
    let mut joined = false;
    while let Some(next) = chars.next() {
        if next == ' ' && joined {
            continue;
        }
        let before = plain.trim_end().chars().last();
        let after_word = before.is_some_and(char::is_alphanumeric);
        // `⌘-` is the minus key; `⌘+` is the start of `⌘+W`.
        let after_sign = before.is_some_and(|last| SIGNS.contains(&last)) && (next == '+' || chars.peek().is_some());
        if matches!(next, '+' | '-') && !joined && (after_word || after_sign) {
            plain.truncate(plain.trim_end().len());
            if after_word {
                plain.push(' ');
            }
            joined = true;
        } else {
            plain.push(next);
            joined = false;
        }
    }
    plain
}

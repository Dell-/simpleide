//! The user's own paths for the agents' programs, kept for this computer in the state folder. A project has no say.

use std::time::{Duration, Instant};

use workbench::level_file::{LevelError, LevelFile};
use workbench::places::Places;

const LOCK_WAIT: Duration = Duration::from_secs(2);

pub(crate) const FILE: LevelFile = LevelFile { name: "agent-paths", header: "# simple-ide: agent paths" };

/// The given text per agent id; a line of an id this build does not know is kept and not used.
pub(crate) fn read(places: &Places) -> Result<Vec<(String, String)>, LevelError> {
    let pairs = FILE.read_global(places)?.unwrap_or_default();
    Ok(pairs.into_iter().map(|(id, value)| (id, text_of(&value))).collect())
}

pub(crate) enum Written {
    /// With what the id's line had.
    Changed(Option<Vec<u8>>),
    Same,
    /// The line was not what `over` names, so nothing is written.
    ChangedSince,
}

/// Puts `value` on the id's line, or takes the line away; with `over`, only while the line is that. Of two lines of one
/// id the first counts, so all of them go.
pub(crate) fn write(
    places: &Places,
    id: &str,
    value: Option<Vec<u8>>,
    over: Option<Option<Vec<u8>>>,
) -> Result<Written, LevelError> {
    FILE.change_global(places, Instant::now() + LOCK_WAIT, |current| {
        let current = current.cloned().unwrap_or_default();
        let at = current.iter().position(|(key, _)| key == id);
        let earlier = at.map(|at| current[at].1.clone());
        if over.is_some_and(|over| over != earlier) {
            return (None, Written::ChangedSince);
        }
        let mut pairs = current.clone();
        pairs.retain(|(key, _)| key != id);
        if let Some(value) = value {
            pairs.insert(at.unwrap_or(pairs.len()), (id.to_owned(), value));
        }
        // No file is made for a reset of nothing.
        if pairs == current {
            return (None, Written::Same);
        }
        (Some(pairs), Written::Changed(earlier))
    })
}

fn text_of(value: &[u8]) -> String {
    let mut text = String::new();
    for chunk in value.utf8_chunks() {
        text.push_str(chunk.valid());
        // A character the check refuses: a stand-in for the bytes would name another file.
        if !chunk.invalid().is_empty() {
            text.push('\0');
        }
    }
    text
}

//! The coding agents that work in a terminal and are installed in the system.

mod holder;
mod known;
mod page;
mod paths;

pub(crate) use holder::{Agents, Done, GiveError, Row, Shell, Undo};
pub(crate) use known::{KNOWN, Known, Whose};
pub(crate) use page::KIND;

pub(crate) struct Agent {
    pub(crate) name: &'static str,
    /// What starts it in a shell; none when the user's path cannot.
    pub(crate) command: Option<String>,
}

pub(crate) fn offered(rows: &[Row]) -> Vec<Agent> {
    let rows = KNOWN.iter().zip(rows);
    rows.filter_map(|(known, row)| {
        let command = match row {
            Row::Found(found) => Some(found.command.clone()),
            Row::Given { command, .. } => Some(command.clone()),
            Row::GivenUnusable { .. } => None,
            Row::NotFound => return None,
        };
        Some(Agent { name: known.name, command })
    })
    .collect()
}

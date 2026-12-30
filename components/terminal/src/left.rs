//! What still runs of a window that is gone, for the question that offers it back.

use std::time::{Duration, Instant};

use contract::{Left, LeftRow, LeftState};
use gpui_kit::{App, AppContext as _, Task};
use terminal::protocol::{PROTOCOL, SessionInfo};
use terminal::{HostLink, Running};
use workbench::record;

use crate::handover::{KeptSession, StateLine};

const LOOK_LIMIT: Duration = Duration::from_secs(1);
const UNNAMED: &str = "unnamed";
const NOT_KNOWN: &str = "program not known";
const NOT_PLACED: &str = "Where they stood is not known";
const OTHER_VERSION: &str = "Another version of simple-ide started them";

pub(crate) fn left(state: LeftState, cx: &App) -> Task<Left> {
    cx.background_spawn(async move { look_at(state) })
}

/// Waits for the host, so never on the UI thread.
fn look_at(LeftState { text, process, launch }: LeftState) -> Left {
    // Else the pid is another process's by now, and nothing may be asked of it.
    if record::process_start(process.pid).ok() != Some(process.start) {
        return Left { count: Some(0), rows: Vec::new(), stays: None };
    }
    let line = StateLine::decode(&text).filter(|line| line.host_pid == process.pid);
    let stays = match &line {
        None => Some(NOT_PLACED),
        Some(line) if line.protocol != PROTOCOL => Some(OTHER_VERSION),
        Some(_) => None,
    };
    let named = line.map(|line| line.sessions).unwrap_or_default();
    let deadline = Instant::now() + LOOK_LIMIT;
    let looked = launch.runtime().ok().and_then(|runtime| HostLink::look(&runtime, process.pid, deadline).ok());
    let (count, rows) = match looked {
        Some(running) => (Some(running.len()), seen(&named, &running)),
        None => (None, unseen(&named)),
    };
    Left { count, rows, stays: stays.map(Into::into) }
}

/// The shells the host has: those the record names, in its order, then the others.
fn seen(named: &[KeptSession], running: &[(SessionInfo, Running)]) -> Vec<LeftRow> {
    let is = |of: &KeptSession, info: &SessionInfo| (of.id, of.shell_pid) == (info.id, info.shell_pid);
    let recorded = named.iter().filter_map(|of| {
        let (_, running) = running.iter().find(|(info, _)| is(of, info))?;
        Some((of.label.as_str(), running))
    });
    let others = running
        .iter()
        .filter(|(info, _)| !named.iter().any(|of| is(of, info)))
        .map(|(_, running)| (UNNAMED, running));
    recorded
        .chain(others)
        .map(|(label, running)| {
            let (detail, note) = program(running.clone());
            row(label, detail, note)
        })
        .collect()
}

/// For a host that did not answer: what the record names, or one row so that the host is not left unsaid.
fn unseen(named: &[KeptSession]) -> Vec<LeftRow> {
    if named.is_empty() {
        return vec![row(UNNAMED, None, Some(NOT_KNOWN))];
    }
    named.iter().map(|of| row(&of.label, None, Some(NOT_KNOWN))).collect()
}

fn row(label: &str, detail: Option<String>, note: Option<&'static str>) -> LeftRow {
    LeftRow { label: label.to_string().into(), detail: detail.map(Into::into), note: note.map(Into::into) }
}

/// A row's program and the muted words after it.
fn program(running: Running) -> (Option<String>, Option<&'static str>) {
    match running {
        Running::Idle => (None, Some("no program")),
        Running::Front(Some(name)) => (Some(name), None),
        Running::Background(Some(name)) => (Some(name), Some(", in the background")),
        Running::Background(None) => (None, Some("a program, in the background")),
        Running::Front(None) | Running::Unknown => (None, Some(NOT_KNOWN)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Breaks (bug): a program in the background without a name told as nothing, or a shell that cannot be read as
    // one with no program.
    #[test]
    fn a_row_says_what_its_shell_runs_as_far_as_it_is_known() {
        let name = || Some("make".to_string());
        let cases = [
            (Running::Idle, (None, Some("no program"))),
            (Running::Front(name()), (name(), None)),
            (Running::Front(None), (None, Some("program not known"))),
            (Running::Background(name()), (name(), Some(", in the background"))),
            (Running::Background(None), (None, Some("a program, in the background"))),
            (Running::Unknown, (None, Some("program not known"))),
        ];
        for (running, words) in cases {
            assert_eq!(program(running.clone()), words, "{running:?}");
        }
    }
}

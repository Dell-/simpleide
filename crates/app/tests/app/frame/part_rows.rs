//! The rows of the build that a launch gives for a set of saved choices.

use std::sync::Arc;

use ::frame::registry::{Added, ExecutableLaunchFacts, Launch, PartRow};
use component_set::{CannotRun, Choices, RowState};
use contract::{Component, Contributes, PointId};
use gpui_kit::component::IconName;

pub(super) const fn part(id: &'static str, name: &'static str) -> Component {
    Component {
        id,
        name,
        icon: IconName::FolderOpen,
        written_for: contract::VERSION,
        can_run: None,
        keeps: None,
        requires: &[],
        replaces: None,
        contributes: &[],
        start: |_| {},
    }
}

pub(super) const fn adds(host: &'static str, what: &'static str) -> Contributes {
    Contributes { point: PointId { host, name: "tag" }, what }
}

pub(super) const TERMINAL: Component = Component { contributes: &[adds("frame", "A terminal tab")], ..part("terminal", "Terminal") };
pub(super) const HOST: Component = Component {
    requires: &["terminal"],
    contributes: &[adds("terminal", "A host beside the window")],
    ..part("terminal-host", "Background terminals")
};
pub(super) const TREE: Component = Component {
    can_run: Some(|_| {
        Err(contract::CannotRun { reason: "no watcher".into(), fix: "Install one.".into(), not_on_this_system: false, said_at_start: true })
    }),
    ..part("tree", "File tree")
};
pub(super) const ICONS: Component = Component { contributes: &[adds("tree", "Tree icons")], ..part("icons", "Icons") };

/// The rows of a launch with `running` off, for a file that has `saved` off.
fn rows(running: &[&str], saved: &[&str]) -> Vec<PartRow> {
    let facts = Arc::new(ExecutableLaunchFacts::new(None));
    let launch = Launch::prepare(&[TREE, HOST, ICONS, TERMINAL], &Choices::off(running), facts).unwrap();
    launch.rows(&Choices::off(saved))
}

/// Per row: its id, state, whether a restart changes it, and the user's own choice.
fn states(rows: &[PartRow]) -> Vec<(&str, RowState, bool, bool)> {
    rows.iter().map(|row| (row.id, row.state.clone(), row.differs, row.switched_on)).collect()
}

fn cannot_run() -> RowState {
    RowState::CannotRun(CannotRun { reason: "no watcher".into(), fix: "Install one.".into() })
}

// Break (bug): a row loses what it needs, who needs it or what it adds; an addition to the frame or to a running host
// reads as idle, or one to a host that does not run reads as live.
#[test]
fn a_row_says_what_the_part_needs_and_adds() {
    let row = |id, name, state, needs: &[&'static str], needed_by: &[&'static str], what, idle_host| PartRow {
        id,
        name,
        state,
        differs: false,
        switched_on: true,
        needs: needs.to_vec(),
        needed_by: needed_by.to_vec(),
        adds: match what {
            Some(what) => vec![Added { what, idle_host }],
            None => Vec::new(),
        },
        not_built: false,
    };
    assert_eq!(
        rows(&[], &[]),
        [
            row("icons", "Icons", RowState::On, &[], &[], Some("Tree icons"), Some("File tree")),
            row("terminal", "Terminal", RowState::On, &[], &["Background terminals"], Some("A terminal tab"), None),
            row(
                "terminal-host",
                "Background terminals",
                RowState::On,
                &["Terminal"],
                &[],
                Some("A host beside the window"),
                None
            ),
            row("tree", "File tree", cannot_run(), &[], &[], None, None),
        ]
    );
}

// Break (bug): the saved choices are taken for what runs (or the reverse), the part that needs a switched-off one is
// shown as switched off by the user, or a row that a restart changes is not marked.
#[test]
fn a_row_compares_what_runs_with_what_a_restart_would_run() {
    let saved_off = rows(&[], &["terminal"]);
    assert_eq!(
        states(&saved_off),
        [
            ("icons", RowState::On, false, true),
            ("terminal", RowState::SwitchedOff, true, false),
            ("terminal-host", RowState::GoesOffWith("terminal".into()), true, true),
            ("tree", cannot_run(), false, true),
        ]
    );

    let running_off = rows(&["terminal"], &["terminal"]);
    assert_eq!(
        states(&running_off)[1..3],
        [
            ("terminal", RowState::OffByUser, false, false),
            ("terminal-host", RowState::OffBecause("terminal".into()), false, true),
        ]
    );

    let saved_on = rows(&["terminal"], &[]);
    assert_eq!(
        states(&saved_on)[1..3],
        [("terminal", RowState::SwitchedOn, true, true), ("terminal-host", RowState::SwitchedOn, true, true)]
    );
}

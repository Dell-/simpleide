//! The Terminal component: the terminal item, its key adapter, the shells' owner and Restart Terminal. Only
//! `COMPONENT` is public, apart from the read-only queries the behaviour tests use.
#![allow(clippy::result_large_err, reason = "a `Notice` is the error of a rare failure path")]

mod held;
mod item;
mod launch_check;
mod names;
mod service;
mod shortcuts;
mod start_failed;
mod tab;
mod view;
mod window_host;
mod window_state;

use std::path::Path;
use std::time::Duration;

use contract::points::{
    Home, ItemKind, NewItem, NoFolderPhrase, PanelSize, RestoreItem, Shortcuts, TerminalService, WindowClose,
};
use contract::{
    Component, Confirm, Contributes, ItemEnded, Notice, PanelAction, Point, Ports, Start, WindowParts, WorkItem,
};
use gpui_kit::App;
use gpui_kit::assets::IconName as Icon;
use gpui_kit::component::IconName;

use item::{RESTART, TerminalItem};
use window_state::TerminalWindow;

/// The read-only queries of the terminal's views and the test's choice of its shell, for the behaviour tests.
#[cfg(feature = "test-support")]
pub mod test_support {
    use std::path::Path;
    use std::sync::Arc;

    use contract::{CannotRun, LaunchFacts, WindowParts};
    use gpui_kit::{App, Global};
    use terminal::ShellPath;

    pub use crate::tab::TerminalTab;
    pub use crate::view::{CursorLook, TerminalView, cursor_look};

    /// The launch's check with the answer of a system the test is not on.
    pub fn launch_check(shell: ShellPath, facts: &dyn LaunchFacts) -> Result<(), CannotRun> {
        crate::launch_check::check(shell, facts)
    }

    /// Runs on the opener's thread before each start, with the folder asked for: a test holds a start there, or
    /// panics in it.
    pub(crate) struct BeforeStart(pub(crate) Arc<dyn Fn(&Path) + Send + Sync>);

    impl Global for BeforeStart {}

    /// Read when a window makes its opener, at its first terminal.
    pub fn before_start(cx: &mut App, hook: impl Fn(&Path) + Send + Sync + 'static) {
        cx.set_global(BeforeStart(Arc::new(hook)));
    }

    pub(crate) struct ChosenShellPath(pub(crate) ShellPath);

    impl Global for ChosenShellPath {}

    /// The terminals asked for from now on in this `App` are started as on a system with this answer.
    pub fn use_shell_path(cx: &mut App, shells: ShellPath) {
        cx.set_global(ChosenShellPath(shells));
    }

    pub fn keeps(key: &str) -> Option<&'static str> {
        crate::shortcuts::keeps(key)
    }

    /// Whether the window still asks if its closed shells are gone.
    pub fn releasing(parts: &WindowParts) -> bool {
        parts.get::<crate::TerminalWindow>().releasing()
    }

    /// Whether a test holds the starts of this `App`, so that nobody may wait for its shells.
    pub fn holds_starts(cx: &App) -> bool {
        cx.has_global::<BeforeStart>()
    }

    /// How many of the window's terminals wait for their shell.
    pub fn starting(parts: &WindowParts, cx: &App) -> usize {
        parts.get::<crate::TerminalWindow>().starting(cx)
    }

    /// The program the terminals of this `App` start instead of the user's shell.
    pub(crate) struct ChosenShell(pub(crate) String);

    impl Global for ChosenShell {}

    pub fn use_shell(cx: &mut App, shell: &str) {
        cx.set_global(ChosenShell(shell.to_string()));
    }

    /// More variables for the shells of this `App`: applied after the terminal's own.
    pub(crate) struct ChosenEnv(pub(crate) Vec<(String, String)>);

    impl Global for ChosenEnv {}

    pub fn use_env(cx: &mut App, env: &[(String, String)]) {
        cx.set_global(ChosenEnv(env.to_vec()));
    }

    /// How many shells the window close ends and waits for: the open terminals' and those closed a moment ago.
    pub fn views_at_close(parts: &WindowParts, cx: &App) -> usize {
        parts.get::<crate::TerminalWindow>().running(cx).len()
    }
}

/// The descriptor the composition list names.
pub const COMPONENT: Component = Component {
    id: "terminal",
    name: "Terminal",
    // A stand-in: the descriptor's icon type is the component set of the kit (the strip's Terminal icon is a kind's).
    icon: IconName::FolderOpen,
    written_for: 8,
    can_run: Some(|facts| launch_check::check(terminal::shell_path(), facts)),
    keeps: Some(terminal::protocol::PROTOCOL),
    requires: &[],
    replaces: None,
    contributes: &[
        Contributes { point: ItemKind::ID, what: "Work area: Terminal panels" },
        Contributes { point: Shortcuts::ID, what: "Keys: the terminal's rows" },
        Contributes { point: WindowClose::ID, what: "Window close: ends the shells" },
        Contributes { point: NoFolderPhrase::ID, what: "No-folder screen: \"a terminal in it\"" },
        Contributes { point: TerminalService::ID, what: "Terminals for other parts: open, read, type, close" },
    ],
    start,
};

/// The restart's question; `{label}` is the tab's title.
const RESTART_ACTIONS: &[PanelAction] = &[PanelAction {
    id: RESTART,
    label: "Restart Terminal",
    confirm: Some(Confirm {
        title: "Restart terminal?",
        detail: "The programs running in {label} will be ended and its screen cleared.",
        accept: "Restart",
    }),
    icon: Icon::RotateCw,
}];

fn start(start: &mut Start) {
    start.contribute::<ItemKind>(ItemKind {
        single_panel: false,
        id: service::KIND,
        name: "Terminal",
        icon: Icon::Terminal,
        least: PanelSize { w: 220., h: 140. },
        opens_with_folder: true,
        home: Home::Below,
        new_item: NewItem::Open(open),
        restore: Some(restore),
        panel_actions: RESTART_ACTIONS,
    });
    start.contribute::<Shortcuts>(shortcuts::SET);
    start.contribute::<WindowClose>(end_shells);
    start.contribute::<NoFolderPhrase>("a terminal in it");
    start.contribute::<TerminalService>(service::ROUTES);
}

fn open(
    folder: &Path,
    parts: &WindowParts,
    ports: Ports,
    ended: ItemEnded,
    cx: &mut App,
) -> Result<Box<dyn WorkItem>, Notice> {
    let window = parts.get::<TerminalWindow>();
    window.hear(parts, &ports);
    let title = window.take_name(&[], cx);
    Ok(Box::new(TerminalItem::new(title, window, ports, ended, None, folder, cx)))
}

/// A new shell under the label the kept tab had, even when the shell program is another one now.
fn restore(
    kept: &RestoreItem,
    folder: &Path,
    parts: &WindowParts,
    ports: Ports,
    ended: ItemEnded,
    cx: &mut App,
) -> Result<Box<dyn WorkItem>, Notice> {
    let window = parts.get::<TerminalWindow>();
    window.hear(parts, &ports);
    let own = window.claim_own_name(&kept.label, cx);
    let title = if own { kept.label.clone() } else { window.take_name(&kept.later_labels, cx) };
    let mut item = TerminalItem::new(title, window, ports, ended, None, folder, cx);
    if !own {
        item.rename(&kept.label);
    }
    Ok(Box::new(item))
}

fn end_shells(wait: Duration, parts: &WindowParts, cx: &mut App) {
    parts.get::<TerminalWindow>().end_all(wait, cx);
}

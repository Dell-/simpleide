//! The Terminal component: the terminal item, its key adapter, the shells' owner and Restart Terminal. Only
//! `COMPONENT` is public, apart from the read-only queries the behaviour tests use.
#![allow(clippy::result_large_err, reason = "a `Notice` is the error of a rare failure path")]

mod handover;
mod held;
mod item;
mod launch_check;
mod left;
mod names;
mod quiet;
mod restore;
mod service;
mod shortcuts;
mod start_failed;
mod tab;
mod view;
mod window_host;
mod window_state;

use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use contract::points::{
    FolderOpened, Home, ItemKind, NewItem, NoFolderPhrase, PanelSize, RestartImpact, RestoreItem, Shortcuts,
    TerminalService, WindowClose, WindowState,
};
use contract::{
    Component, Confirm, Contributes, ItemEnded, Notice, PanelAction, Point, Ports, Start, WindowParts, WorkItem,
};
use gpui_kit::App;
use gpui_kit::assets::IconName as Icon;
use gpui_kit::component::IconName;

use handover::KeptSession;
use item::{RESTART, TerminalItem};
use window_state::{KeptName, TerminalWindow};

/// The read-only queries of the terminal's views and the test's choice of its shell, for the behaviour tests.
#[cfg(feature = "test-support")]
pub mod test_support {
    use std::path::Path;
    use std::sync::Arc;

    use contract::{CannotRun, WindowParts};
    use gpui_kit::{App, Global};

    pub use crate::handover::{Hand, KeptSession, StateLine, WINDOW_STATE};
    pub use crate::tab::TerminalTab;
    pub use crate::view::{CursorLook, TerminalView, cursor_look};

    /// The launch's check with the answer of a system the test is not on.
    pub fn launch_check(starts_shells: bool) -> Result<(), CannotRun> {
        crate::launch_check::check(starts_shells)
    }

    /// Runs on the opener's thread before each start, with the folder asked for: a test holds a start there, or
    /// panics in it.
    pub(crate) struct BeforeStart(pub(crate) Arc<dyn Fn(&Path) + Send + Sync>);

    impl Global for BeforeStart {}

    /// Read when a window makes its opener, at its first terminal.
    pub fn before_start(cx: &mut App, hook: impl Fn(&Path) + Send + Sync + 'static) {
        cx.set_global(BeforeStart(Arc::new(hook)));
    }

    /// Runs on the opener's thread once a start has its shell: a test panics there.
    pub(crate) struct AfterStart(pub(crate) Arc<dyn Fn() + Send + Sync>);

    impl Global for AfterStart {}

    /// Read when a window makes its opener, at its first terminal.
    pub fn after_start(cx: &mut App, hook: impl Fn() + Send + Sync + 'static) {
        cx.set_global(AfterStart(Arc::new(hook)));
    }

    pub fn keeps(key: &str) -> Option<&'static str> {
        crate::shortcuts::keeps(key)
    }

    /// Whether the window still asks if its closed shells are gone.
    pub fn releasing(parts: &WindowParts) -> bool {
        parts.get::<crate::TerminalWindow>().releasing()
    }

    /// Whether the window still looks if the old window's host is there.
    pub fn looking(parts: &WindowParts) -> bool {
        parts.get::<crate::TerminalWindow>().looking()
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
    written_for: 14,
    can_run: Some(|_| launch_check::check(terminal::starts_shells())),
    keeps: Some(terminal::protocol::PROTOCOL),
    requires: &[],
    replaces: None,
    contributes: &[
        Contributes { point: ItemKind::ID, what: "Work area: Terminal panels" },
        Contributes { point: Shortcuts::ID, what: "Settings: the Terminal section of the keyboard shortcuts" },
        Contributes { point: WindowClose::ID, what: "Window close: ends the shells" },
        Contributes { point: FolderOpened::ID, what: "Open folder: terminals kept for another folder do not come back" },
        Contributes { point: NoFolderPhrase::ID, what: "No-folder screen: mentions a terminal in the folder" },
        Contributes { point: TerminalService::ID, what: "Lets other parts open, read, type into and close terminals" },
        Contributes { point: WindowState::ID, what: "Restart: moves your running terminals to the new window when it can" },
        Contributes { point: RestartImpact::ID, what: "Restart: says first whether your terminals keep running" },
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
    start.contribute::<FolderOpened>(Rc::new(|folder, parts, _, _| {
        parts.get::<TerminalWindow>().folder_opened(folder);
    }));
    start.contribute::<NoFolderPhrase>("a terminal in it");
    start.contribute::<TerminalService>(service::ROUTES);
    start.contribute::<WindowState>(handover::WINDOW_STATE);
    start.contribute::<RestartImpact>(handover::RESTART_IMPACT);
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
    // A project nobody changed has no kept layout: the terminal that opens with it is the kept one of its name.
    let session = window.has_had_no_terminal().then(|| window.claim_session(&title)).flatten();
    Ok(Box::new(terminal_item(title, session.as_ref(), folder, window, ports, ended, cx)))
}

/// The shell another window handed over under this label, else a new one; the tab has the label the kept tab had, even
/// when the shell program is another one now.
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
    let session = window.claim_session(&kept.label);
    let (label, later) = (&kept.label, &kept.later_labels);
    Ok(Box::new(kept_item(label, later, session.as_ref(), folder, window, ports, ended, cx)))
}

/// The tab of a terminal that comes back under `label`, with a new shell when there is no `session` to attach to.
#[allow(clippy::too_many_arguments)]
fn kept_item(
    label: &str,
    later_labels: &[String],
    session: Option<&KeptSession>,
    folder: &Path,
    window: Rc<TerminalWindow>,
    ports: Ports,
    ended: ItemEnded,
    cx: &mut App,
) -> TerminalItem {
    let name = window.claim_own_name(label, cx);
    let title = match name {
        KeptName::Claimed => label.to_string(),
        KeptName::Taken | KeptName::UserGiven => window.take_name(later_labels, cx),
    };
    let mut item = terminal_item(title, session, folder, window, ports, ended, cx);
    // With no shell from another window, a second tab of an own name is one the user named so.
    let numbered_anew = matches!(name, KeptName::Taken) && session.is_some();
    if !matches!(name, KeptName::Claimed) && !numbered_anew {
        item.rename(label);
    }
    item
}

/// With `session` the terminal is whose the other window had it; a new shell is the user's.
fn terminal_item(
    title: String,
    session: Option<&KeptSession>,
    folder: &Path,
    window: Rc<TerminalWindow>,
    ports: Ports,
    ended: ItemEnded,
    cx: &mut App,
) -> TerminalItem {
    let asked = match session {
        Some(of) => window.ask_attach(of.id, of.shell_pid, folder, ports.open_file.clone(), cx),
        None => window.ask(folder, ports.open_file.clone(), cx),
    };
    let agents = session.filter(|of| !of.agent.is_empty());
    let by = agents.map(|of| of.agent.clone());
    let item = TerminalItem::new(title, window, ports, ended, by, asked, cx);
    if let Some(of) = agents {
        item.tab_entity().update(cx, |tab, _| tab.is_still_for_agents(of.hand, of.given));
    }
    item
}

fn end_shells(wait: Duration, parts: &WindowParts, cx: &mut App) {
    parts.get::<TerminalWindow>().end_all(wait, cx);
}

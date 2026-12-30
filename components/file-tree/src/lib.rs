//! The File tree component: the side bar's view of the open folder. Only `COMPONENT` is public; the views
//! stay inside (AR-9), apart from the read-only queries the behaviour tests use.

mod file_icon;
mod agents;
mod folder_menu;
mod header;
mod hidden_files;
mod notice;
mod page_look;
mod settings_page;
mod shortcuts;
mod tree_view;

use std::cell::{Cell, OnceCell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use contract::points::{FolderOpened, NoFolderPhrase, RevealFile, SettingsPages, Shortcuts, SideHeaderElement, SideView, SideViewMade};
use contract::{Component, Contributes, Point, Ports, Start, WindowParts};
use editor_points::{Listener, ShownFile, ShownState};
use gpui_kit::component::IconName;
use gpui_kit::{App, AppContext as _, Entity, WeakEntity};
use workbench::places::Places;
use workbench::private_file;

use agents::Agents;
use hidden_files::HiddenFiles;
use tree_view::TreeView;

/// The read-only queries of the tree's view, for the behaviour tests.
#[cfg(feature = "test-support")]
pub mod test_support {
    pub use crate::notice::refused_notice;
    pub use file_tree::ops::{Lack, Refused};
    pub use crate::settings_page::test_support::page_lines;
    pub use crate::tree_view::TreeView;

    /// The places of `system` the open row names, for each agent of the table.
    pub fn shown_places(system: terminal::lookup::System) -> Vec<Vec<String>> {
        let places = crate::agents::KNOWN.iter().map(|known| known.places(system));
        places.map(|places| places.into_iter().map(|(place, _)| place).collect()).collect()
    }

    pub fn known() -> Vec<(&'static str, &'static str, &'static [terminal::lookup::Program])> {
        crate::agents::KNOWN.iter().map(|known| (known.id, known.name, known.programs)).collect()
    }

    /// Asks the shell of `launch` in a holder of its own. What is returned reads where the question stood and which
    /// agents were found, when it was asked and at each change since.
    pub fn asked_shell(
        launch: std::sync::Arc<dyn contract::LaunchFacts>,
        cx: &mut gpui_kit::App,
    ) -> impl Fn() -> Vec<(String, Vec<&'static str>)> + use<> {
        use crate::agents::{Agents, KNOWN, Row};
        use gpui_kit::{AppContext as _, Entity};

        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let note = |agents: &Agents| {
            let rows = KNOWN.iter().zip(agents.rows());
            let found = rows.filter(|(_, row)| **row != Row::NotFound).map(|(known, _)| known.id).collect();
            (format!("{:?}", agents.shell()), found)
        };
        let agents = cx.new(|_| Agents::new(launch));
        let noted = seen.clone();
        cx.observe(&agents, move |agents: Entity<Agents>, cx| noted.borrow_mut().push(note(agents.read(cx)))).detach();
        agents.update(cx, |agents, cx| agents.ask_shell(cx));
        seen.borrow_mut().push(note(agents.read(cx)));
        // The holder lives as long as its reader.
        move || {
            let _ = &agents;
            seen.borrow().clone()
        }
    }
}

/// The descriptor the composition list names.
pub const COMPONENT: Component = Component {
    id: "file-tree",
    name: "File tree",
    icon: IconName::FolderOpen,
    written_for: 13,
    can_run: None,
    keeps: None,
    requires: &[],
    replaces: None,
    contributes: &[
        Contributes { point: SideView::ID, what: "Side bar: the folder's files" },
        Contributes { point: SideHeaderElement::ID, what: "Side bar: buttons that show the hidden files and the open file in the tree" },
        Contributes { point: RevealFile::ID, what: "Reveals a file's row in the tree" },
        Contributes { point: NoFolderPhrase::ID, what: "No-folder screen: mentions the folder's files" },
        Contributes { point: ShownFile::ID, what: "Editor: the file tree marks the shown file" },
        Contributes { point: FolderOpened::ID, what: "Open folder: the folders you had expanded open again" },
        Contributes { point: Shortcuts::ID, what: "Settings: the File tree section of the keyboard shortcuts" },
        Contributes { point: SettingsPages::ID, what: "Settings: what the tree hides" },
        Contributes { point: SettingsPages::ID, what: "Settings: the coding agents and their programs" },
    ],
    start,
};

fn start(start: &mut Start) {
    start.contribute::<Shortcuts>(shortcuts::SET);
    start.contribute::<SettingsPages>(settings_page::KIND);
    start.contribute::<SettingsPages>(agents::KIND);
    start.contribute::<SideView>(side_view);
    start.contribute::<SideHeaderElement>(header::element);
    start.contribute::<RevealFile>(reveal);
    start.contribute::<NoFolderPhrase>("its files");
    start.contribute::<ShownFile>(listen);
    // Where an older build kept them.
    let older = private_file::kind_folder(&|name| start.facts().var(name), "trees");
    let places = start.facts().app_home().ok().map(|home| Places::at(&home));
    // The frame makes the side view before it tells the folder is open, so the tree is there.
    start.contribute::<FolderOpened>(Rc::new(move |folder, parts, ports, cx| {
        let (project, side_files) = (folder.to_path_buf(), ports.side_files.clone());
        hidden_files(parts, ports, cx).update(cx, |hidden, cx| hidden.open_project(project, side_files, cx));
        let Some(places) = places.clone() else { return };
        let Some(tree) = parts.get::<TreeWindow>().tree.borrow().clone() else { return };
        let older = older.as_ref().map(|older| private_file::file_in(older, folder));
        let side_files = ports.side_files.clone();
        let _ = tree.update(cx, |tree, cx| tree.keep_folders_of(places, folder.to_path_buf(), older, side_files, cx));
    }));
}

/// The window's tree, kept in the window's parts for `RevealFile` and `ShownFile`.
#[derive(Default)]
struct TreeWindow {
    tree: RefCell<Option<WeakEntity<TreeView>>>,
    /// The file the Editor shows or showed last, kept here for a tree made after the Editor told it.
    shown: RefCell<Option<PathBuf>>,
    /// Whether that file is on screen now.
    on_screen: Cell<bool>,
    hidden: OnceCell<Entity<HiddenFiles>>,
    agents: OnceCell<Entity<Agents>>,
}

/// The window's hidden lists, one holder for the tree and the page of Settings; made at the first call.
fn hidden_files(parts: &WindowParts, ports: &Ports, cx: &mut App) -> Entity<HiddenFiles> {
    parts.get::<TreeWindow>().hidden.get_or_init(|| cx.new(|cx| HiddenFiles::new(ports, cx))).clone()
}

/// The window's agents, one holder for the tree and the page of Settings; made at the first call.
fn agents(parts: &WindowParts, ports: &Ports, cx: &mut App) -> Entity<Agents> {
    parts.get::<TreeWindow>().agents.get_or_init(|| cx.new(|_| Agents::new(ports.launch.clone()))).clone()
}

fn side_view(folder: &Path, parts: &WindowParts, ports: Ports, cx: &mut App) -> SideViewMade {
    let hidden = hidden_files(parts, &ports, cx);
    hidden.update(cx, |hidden, cx| hidden.leave_project(cx));
    let agents = agents(parts, &ports, cx);
    let tree = cx.new(|cx| TreeView::new(folder.to_path_buf(), hidden, agents, parts.clone(), ports, cx));
    *parts.get::<TreeWindow>().tree.borrow_mut() = Some(tree.downgrade());
    let focus = tree.read(cx).focus();
    SideViewMade { view: tree.into(), focus }
}

fn reveal(path: &Path, parts: &WindowParts, cx: &mut App) {
    let Some(tree) = parts.get::<TreeWindow>().tree.borrow().clone() else { return };
    let _ = tree.update(cx, |tree, cx| tree.reveal(path, cx));
}

fn listen(parts: &WindowParts, _ports: &Ports) -> Listener {
    let window = parts.get::<TreeWindow>();
    Rc::new(move |state: &ShownState, cx: &mut App| {
        let path = match state {
            ShownState::Nothing => None,
            ShownState::OnScreen(shown) => Some(shown.path.clone()),
            ShownState::Hidden(path) => Some(path.clone()),
        };
        let on_screen = state.on_screen().is_some();
        if *window.shown.borrow() == path && window.on_screen.get() == on_screen {
            return;
        }
        window.shown.replace(path);
        window.on_screen.set(on_screen);
        let Some(tree) = window.tree.borrow().clone() else { return };
        let _ = tree.update(cx, |tree, cx| tree.show_marks(cx));
    })
}

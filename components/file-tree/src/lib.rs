//! The File tree component: the side bar's view of the open folder. Only `COMPONENT` is public; the views
//! stay inside (AR-9), apart from the read-only queries the behaviour tests use.

mod file_icon;
mod agents;
mod folder_menu;
mod header;
mod hidden_files;
mod notice;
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

use hidden_files::HiddenFiles;
use tree_view::TreeView;

/// The read-only queries of the tree's view, for the behaviour tests.
#[cfg(feature = "test-support")]
pub mod test_support {
    pub use crate::settings_page::test_support::page_lines;
    pub use crate::tree_view::TreeView;
}

/// The descriptor the composition list names.
pub const COMPONENT: Component = Component {
    id: "file-tree",
    name: "File tree",
    icon: IconName::FolderOpen,
    written_for: 8,
    can_run: None,
    keeps: None,
    requires: &[],
    replaces: None,
    contributes: &[
        Contributes { point: SideView::ID, what: "Side bar: the folder's files" },
        Contributes { point: SideHeaderElement::ID, what: "Side bar: buttons that show the hidden files and the open file in the tree" },
        Contributes { point: RevealFile::ID, what: "Reveals a file's row in the tree" },
        Contributes { point: NoFolderPhrase::ID, what: "No-folder screen: \"its files\"" },
        Contributes { point: ShownFile::ID, what: "Editor: the file tree marks the shown file" },
        Contributes { point: FolderOpened::ID, what: "Open folder: the tree expands what was expanded" },
        Contributes { point: Shortcuts::ID, what: "Settings: the tree's keys" },
        Contributes { point: SettingsPages::ID, what: "Settings: what the tree hides" },
    ],
    start,
};

fn start(start: &mut Start) {
    start.contribute::<Shortcuts>(shortcuts::SET);
    start.contribute::<SettingsPages>(settings_page::KIND);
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
}

/// The window's hidden lists, one holder for the tree and the page of Settings; made at the first call.
fn hidden_files(parts: &WindowParts, ports: &Ports, cx: &mut App) -> Entity<HiddenFiles> {
    parts.get::<TreeWindow>().hidden.get_or_init(|| cx.new(|cx| HiddenFiles::new(ports, cx))).clone()
}

fn side_view(folder: &Path, parts: &WindowParts, ports: Ports, cx: &mut App) -> SideViewMade {
    let hidden = hidden_files(parts, &ports, cx);
    hidden.update(cx, |hidden, cx| hidden.leave_project(cx));
    let tree = cx.new(|cx| TreeView::new(folder.to_path_buf(), hidden, parts.clone(), ports, cx));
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

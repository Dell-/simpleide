//! The File tree component: the side bar's view of the open folder. Only `COMPONENT` is public; the views
//! stay inside (AR-9), apart from the read-only queries the behaviour tests use.

mod file_icon;
mod agents;
mod folder_menu;
mod locate;
mod tree_view;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use contract::points::{FolderOpened, NoFolderPhrase, RevealFile, SideHeaderElement, SideView, SideViewMade};
use contract::{Component, Contributes, Point, Ports, Start, WindowParts};
use editor_points::{Listener, ShownFile, ShownState};
use gpui_kit::component::IconName;
use gpui_kit::{App, AppContext as _, WeakEntity};
use workbench::private_file;

use tree_view::TreeView;

/// The read-only queries of the tree's view, for the behaviour tests.
#[cfg(feature = "test-support")]
pub mod test_support {
    pub use crate::tree_view::TreeView;
}

/// The descriptor the composition list names.
pub const COMPONENT: Component = Component {
    id: "file-tree",
    name: "File tree",
    icon: IconName::FolderOpen,
    written_for: 6,
    can_run: None,
    keeps: None,
    requires: &[],
    replaces: None,
    contributes: &[
        Contributes { point: SideView::ID, what: "Side bar: the folder's files" },
        Contributes { point: SideHeaderElement::ID, what: "Side bar: a button that shows the open file in the tree" },
        Contributes { point: RevealFile::ID, what: "Reveals a file's row in the tree" },
        Contributes { point: NoFolderPhrase::ID, what: "No-folder screen: \"its files\"" },
        Contributes { point: ShownFile::ID, what: "Editor: the file tree marks the shown file" },
        Contributes { point: FolderOpened::ID, what: "Open folder: the tree expands what was expanded" },
    ],
    start,
};

fn start(start: &mut Start) {
    start.contribute::<SideView>(side_view);
    start.contribute::<SideHeaderElement>(locate::element);
    start.contribute::<RevealFile>(reveal);
    start.contribute::<NoFolderPhrase>("its files");
    start.contribute::<ShownFile>(listen);
    // Where an older build kept them.
    let older = private_file::kind_folder(&|name| start.facts().var(name), "trees");
    let keeps = start.facts().app_home().is_ok();
    // The frame makes the side view before it tells the folder is open, so the tree is there.
    start.contribute::<FolderOpened>(Rc::new(move |folder, parts, _, cx| {
        if !keeps {
            return;
        }
        let Some(tree) = parts.get::<TreeWindow>().tree.borrow().clone() else { return };
        let older = older.as_ref().map(|older| private_file::file_in(older, folder));
        let _ = tree.update(cx, |tree, cx| tree.keep_folders_of(folder.to_path_buf(), older, cx));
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
}

fn side_view(folder: &Path, parts: &WindowParts, ports: Ports, cx: &mut App) -> SideViewMade {
    let tree = cx.new(|cx| TreeView::new(folder.to_path_buf(), parts.clone(), ports, cx));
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

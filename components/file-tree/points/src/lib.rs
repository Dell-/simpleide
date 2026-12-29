//! The points the File tree component hosts: the menus of a folder and of a file, the
//! file icon and the state of the rows. A contribution is a plain value; a host reads it through `Ports::contributions`.

mod state;

use std::path::Path;

use contract::{App, Point, PointId, Ports, WindowParts};

pub use state::{FolderState, RowState, RowStates, StateKind};

/// A menu is at most this many levels deep; a deeper entry is dropped with a warning.
pub const MAX_DEPTH: usize = 3;

/// What an act entry gives back to its contribution's `used`: the contribution's own number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuKey(pub u32);

/// Whether an entry can be used; a disabled one shows its reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryState {
    Enabled,
    Disabled(&'static str),
}

/// What an entry is: a row to use, or a group of entries one level down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuContent {
    Act(MenuKey),
    Group(Vec<MenuEntry>),
}

/// One row of the folder menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuEntry {
    pub label: &'static str,
    /// Left of the label; none for most.
    pub icon: Option<contract::Lucide>,
    pub state: EntryState,
    pub content: MenuContent,
}

/// What a part gives a menu: three functions, each given the folder or the file the menu is for.
#[derive(Clone, Copy)]
pub struct FolderMenuPart {
    /// A command, once each time the menu opens; it must not delay the opening.
    pub opened: fn(&Path, &WindowParts, &Ports, &mut App),
    /// A query, read at every draw of the open menu: cheap, no I/O.
    pub entries: fn(&Path, &WindowParts, &Ports, &App) -> Vec<MenuEntry>,
    /// An enabled act entry was used; called after the menu closed (deferred).
    pub used: fn(&Path, MenuKey, &WindowParts, &Ports, &mut App),
}

/// The tree's folder menu: the secondary click or Shift+F10 on a folder row.
pub struct FolderMenu;

impl Point for FolderMenu {
    const ID: PointId = PointId { host: "file-tree", name: "folder-menu" };
    type Contribution = FolderMenuPart;
}

/// The same menu on the row of a file.
pub struct FileMenu;

impl Point for FileMenu {
    const ID: PointId = PointId { host: "file-tree", name: "file-menu" };
    type Contribution = FolderMenuPart;
}

/// The icon a tree row shows for the files a contribution names: an exact file name beats an extension, a longer
/// extension a shorter one, then the lower component id.
#[derive(Clone, Copy, Debug)]
pub struct FileIcon {
    /// Whole file names, matched exactly.
    pub names: &'static [&'static str],
    /// Without the dot, may hold dots; matched at the end of a name after a dot, ignoring case.
    pub extensions: &'static [&'static str],
    pub icon: contract::Lucide,
}

impl Point for FileIcon {
    const ID: PointId = PointId { host: "file-tree", name: "file-icon" };
    type Contribution = FileIcon;
}

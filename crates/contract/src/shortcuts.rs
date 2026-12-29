//! The keys a part gives to the frame: static rows that the frame alone shows and binds.

use gpui_kit::Action;

use crate::{Point, PointId};

pub const GENERAL: &str = "general";
pub const TABS: &str = "tabs";
pub const TEXT: &str = "text";
pub const LISTS: &str = "lists";
pub const WINDOW_KEYS: &str = "window";

pub const ANYWHERE: &str = "anywhere";
pub const WINDOW: &str = "window";
pub const TEXT_PLACE: &str = "text";

/// Rows of the frame that another part adds to.
pub const COPY: &str = "copy";
pub const SELECT_ALL: &str = "select-all";
pub const MOVE_CURSOR: &str = "move-cursor";
pub const MOVE_PAGE: &str = "move-page";
pub const MOVE_WORD: &str = "move-word";
pub const MOVE_LINE_ENDS: &str = "move-line-ends";
pub const MOVE_TEXT_ENDS: &str = "move-text-ends";
pub const SELECT_MOVING: &str = "select-moving";

pub struct Shortcuts;

impl Point for Shortcuts {
    const ID: PointId = PointId { host: "frame", name: "shortcuts" };
    type Contribution = ShortcutSet;
}

#[derive(Clone, Copy)]
pub struct ShortcutSet {
    pub sections: &'static [Section],
    pub places: &'static [Place],
    pub rows: &'static [Row],
    /// What this part adds to rows of another owner.
    pub more: &'static [More],
}

impl ShortcutSet {
    pub const NONE: Self = Self { sections: &[], places: &[], rows: &[], more: &[] };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PerSystem<T> {
    pub macos: T,
    pub windows: T,
    pub linux: T,
}

impl<T: Copy> PerSystem<T> {
    pub const fn same(value: T) -> Self {
        Self { macos: value, windows: value, linux: value }
    }

    pub const fn mac_or_pc(macos: T, pc: T) -> Self {
        Self { macos, windows: pc, linux: pc }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Section {
    pub id: &'static str,
    pub name: &'static str,
    /// The grey line.
    pub line: &'static str,
    pub order: u16,
}

/// `Some` when the place leaves the key to what runs in it: the words the page shows, `{key}` in them for the key.
pub type Keeps = fn(key: &str) -> Option<&'static str>;

#[derive(Clone, Copy)]
pub struct Place {
    pub id: &'static str,
    /// The gpui key context of the place.
    pub context: &'static str,
    pub keeps: Option<Keeps>,
    /// Delete, Backspace and Insert alone can be keys here: no text is typed.
    pub bare_delete: bool,
}

#[derive(Clone, Copy)]
pub struct Row {
    /// Kebab-case, unique in the build, written into users' files: never renamed.
    pub id: &'static str,
    pub section: &'static str,
    pub place: &'static str,
    pub name: &'static str,
    /// The second line; empty for none.
    pub note: PerSystem<&'static str>,
    pub keys: Keys,
}

#[derive(Clone, Copy)]
pub enum Keys {
    /// Each key does every act.
    Changeable {
        defaults: PerSystem<&'static [&'static str]>,
        acts: &'static [Act],
    },
    Fixed {
        shown: PerSystem<&'static [Shown]>,
        by: By,
    },
}

/// One group of the cell; the groups are drawn with ", " between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// Drawn with " / " between them: `&["ctrl-left", "ctrl-right"]`.
    Keys(&'static [&'static str]),
    /// "Shift + move".
    Words(&'static str),
}

/// Who answers a fixed row.
#[derive(Clone, Copy)]
pub enum By {
    /// The frame binds these.
    Binds(&'static [Bind]),
    /// A binding of the kit, left as it is.
    Kit,
    /// A key-down handler of the place.
    Handler,
    /// The program in the terminal. Nothing is refused for it.
    Program,
}

#[derive(Clone, Copy)]
pub struct Bind {
    pub keys: PerSystem<&'static [&'static str]>,
    pub act: Act,
}

#[derive(Clone, Copy)]
pub enum Act {
    /// `context` is a gpui predicate; `None` only in the place `ANYWHERE`. `make` gets the key it is bound to.
    Action { context: Option<&'static str>, make: fn(key: &str) -> Box<dyn Action> },
    /// The window does it, wherever the focus is in it.
    Window(WindowAct),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowAct {
    /// The + of the kind's panel in use, or its first panel; without a panel its icon's new item.
    NewItem(&'static str),
    /// A click on the kind's icon in the strip.
    ClickKind(&'static str),
    /// The side view gets the focus.
    FocusSideView,
}

#[derive(Clone, Copy)]
pub enum More {
    Acts { row: &'static str, acts: &'static [Act] },
    Binds { row: &'static str, binds: &'static [Bind] },
}

//! The point through which a part adds an entry to the menu of a text (secondary click).

use std::path::PathBuf;
use std::rc::Rc;

use contract::{App, Lucide, Point, PointId, WindowParts};

/// What an entry was used on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextPlace {
    pub path: PathBuf,
    /// The first and the last line with a selected character, from 0; none when nothing is selected.
    pub lines: Option<(u32, u32)>,
}

/// The user chose the entry. It must not block.
pub type UseTextEntry = Rc<dyn Fn(&TextPlace, &mut App)>;

#[derive(Clone)]
pub struct TextMenuEntry {
    pub label: &'static str,
    /// Left of the label.
    pub icon: Option<Lucide>,
    /// Why it cannot be used now, in a few words; none when it can. Asked when the menu opens: no I/O.
    pub disabled: Rc<dyn Fn() -> Option<&'static str>>,
    pub used: UseTextEntry,
}

/// More entries for a text's menu, below the Editor's own.
pub struct TextMenu;

impl Point for TextMenu {
    const ID: PointId = PointId { host: "editor", name: "text-menu" };
    /// Makes the window's entry, once, before its first file opens. An entry that holds the `WindowParts` itself keeps
    /// the window's parts alive for ever.
    type Contribution = fn(&WindowParts) -> TextMenuEntry;
}

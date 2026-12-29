//! The points the Editor hosts. A contribution is a plain function; the host reads it through
//! `Ports::contributions`.

mod change;
mod highlighter;
mod history;
mod text_menu;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use contract::{App, Point, PointId, Ports, WindowParts};

pub use change::{Answer, Change, Changes, Withdraw};
pub use highlighter::{FileTypes, Highlighter, LineHighlight, LineState, Span, class};
pub use history::{Attribution, BlameSpan, FileHistory, Version};
pub use text_menu::{TextMenu, TextMenuEntry, TextPlace, UseTextEntry};

/// A longer selection is told without its text, so that a big one costs neither time nor memory.
pub const LONGEST_TEXT: usize = 64 * 1024;

/// A 0-based place in a text; `character` counts UTF-16 units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub line: u32,
    pub character: u32,
}

/// The selected text, as it stands in the tab (saved or not).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub start: Place,
    pub end: Place,
    /// None when it is longer than `LONGEST_TEXT` bytes.
    pub text: Option<Arc<str>>,
}

/// The file on screen that the user works with in the Editor: the tab that has the focus or had it last, or one shown
/// since.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub path: PathBuf,
    /// None when nothing is selected, and for a file with no text to select.
    pub selection: Option<Selection>,
    /// The keyboard is in it: what comes in its place takes the keys of somebody who types.
    pub focused: bool,
}

/// What the Editor tells of the file the user works with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShownState {
    /// No file: none was shown yet, or its tab is closed and no other Editor tab took its place.
    Nothing,
    OnScreen(Shown),
    /// The file shown last, while no Editor view is on screen. What was selected in it is not told.
    Hidden(PathBuf),
}

impl ShownState {
    /// What the user sees; none while the Editor is hidden.
    pub fn on_screen(&self) -> Option<&Shown> {
        match self {
            Self::OnScreen(shown) => Some(shown),
            Self::Nothing | Self::Hidden(_) => None,
        }
    }
}

/// Called on the UI thread, a moment after the state came to rest. It must not block.
pub type Listener = Rc<dyn Fn(&ShownState, &mut App)>;

/// Who wants to know which file and which selection the Editor shows.
pub struct ShownFile;

impl Point for ShownFile {
    const ID: PointId = PointId { host: "editor", name: "shown-file" };
    /// Makes the window's listener, once, before its first file opens. A listener that holds the `WindowParts` itself
    /// keeps the window's parts alive for ever.
    type Contribution = fn(&WindowParts, &Ports) -> Listener;
}

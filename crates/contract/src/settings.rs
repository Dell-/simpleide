//! A page a part gives to the Settings window: the frame draws the window, the page only what is its own.

use std::rc::Rc;

use gpui_kit::{AnyElement, AnyView, App, FocusHandle, Pixels, SharedString, Size, Window};

use crate::{Lucide, Point, PointId, Ports, WindowParts};

/// The pages of the Settings window, all of them shown.
pub struct SettingsPages;

impl Point for SettingsPages {
    const ID: PointId = PointId { host: "frame", name: "settings-pages" };
    type Contribution = SettingsPageKind;
}

#[derive(Clone, Copy)]
pub struct SettingsPageKind {
    /// Unique among the pages, kebab-case.
    pub id: &'static str,
    pub title: &'static str,
    pub icon: Lucide,
    /// The place in the left list, ascending; the frame's Keyboard Shortcuts has 100.
    pub order: u16,
    pub levels: Levels,
    /// Makes the page each time Settings opens, chosen or not: it starts no work (`SettingsPage::shown` does) and calls
    /// no port that answers at once, for the window is being updated.
    pub make: fn(&PageHost, &mut Window, &mut App) -> Rc<dyn SettingsPage>,
}

/// What a page gets from the window that Settings stands over.
pub struct PageHost {
    pub parts: WindowParts,
    pub ports: Ports,
    /// Undo in the bottom line: a page focuses it after an act that takes away what had the focus.
    pub undo: FocusHandle,
}

/// For whom a page's settings can hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Levels {
    /// This computer, in every project: the page has no switch.
    Global,
    /// The frame draws the switch Global / Project above the page. `file` is the project's file in `.side`.
    GlobalAndProject { file: &'static str },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsLevel {
    #[default]
    Global,
    Project,
}

/// What the frame knows while it draws the page.
#[derive(Clone, Debug)]
pub struct PageState {
    pub level: SettingsLevel,
    /// The open project's name; empty without one. The level is `Global` then.
    pub project: SharedString,
    pub refused: Refused,
    /// The size of the whole app window, by which a page chooses its shorter sentences.
    pub size: Size<Pixels>,
}

/// Which of the project's settings arrived from outside and were not accepted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Refused {
    #[default]
    No,
    /// The file of this page.
    Own,
    /// Other files only.
    Others,
}

/// The grey sentence under the head. A window that is too low draws only one of something wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageLine {
    Usual(SharedString),
    /// Something the user or a colleague made is not in use.
    NotUsed(SharedString),
    /// A file cannot be read: with the warning sign.
    CannotRead(SharedString),
}

/// The window's bottom line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BottomLine {
    Hint(Vec<SharedString>),
    /// What the last act did or why it failed, with Undo while something can be taken back.
    Said {
        text: SharedString,
        failed: bool,
        undo: bool,
    },
}

/// An entry under the page's own in the left list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageGroup {
    pub id: &'static str,
    pub name: SharedString,
}

/// A page that is open. Draw rule: the frame reads it at each draw of the window, without I/O; a page whose answer changes
/// notifies the entity of its `view`. The page's Tab stops keep the index 0: the window's Close comes after them.
pub trait SettingsPage {
    /// What stands under the head and its lines, and scrolls by itself.
    fn view(&self) -> AnyView;
    /// The page became the chosen one, the first time or again: the moment to look for what may have changed outside.
    fn shown(&self, _window: &mut Window, _cx: &mut App) {}
    /// Called right after `make` and when the level, the project or the refusal changed, also while another page is
    /// chosen. As in `make`, no port that answers at once.
    fn state_changed(&self, _state: &PageState, _window: &mut Window, _cx: &mut App) {}
    fn line(&self, state: &PageState, cx: &App) -> PageLine;
    fn bottom_line(&self, state: &PageState, cx: &App) -> BottomLine;
    /// The user took Undo of `BottomLine::Said`.
    fn undo(&self, _window: &mut Window, _cx: &mut App) {}
    /// The page's own part of the head: its buttons at the right end, such as Reset All; the whole row with
    /// `Levels::Global`, which has no switch there.
    fn controls(&self, _state: &PageState, _window: &mut Window, _cx: &mut App) -> Option<AnyElement> {
        None
    }
    /// A row under the grey line that stays while the view scrolls, such as the heads of its columns.
    fn heads(&self, _state: &PageState, _window: &mut Window, _cx: &mut App) -> Option<AnyElement> {
        None
    }
    /// The search field's text changed; empty: no search.
    fn search(&self, text: &str, cx: &mut App);
    /// Whether something of the page matches the search. The frame's own page counts what its filter Show Changed leaves
    /// out too: the filter is then what to change, not the page.
    fn matches(&self, cx: &App) -> bool;
    /// Listed under the page's entry while it is the chosen page.
    fn groups(&self, _cx: &App) -> Vec<PageGroup> {
        Vec::new()
    }
    /// The place in `groups` of the one that is in sight; none: the page is at its top.
    fn group_in_sight(&self, _cx: &App) -> Option<usize> {
        None
    }
    /// Scrolls to a group, or to the top.
    fn go_to(&self, _group: Option<usize>, _cx: &mut App) {}
    /// One step of Escape, such as closing a row that is open. False: there was none, and the frame goes on.
    fn escape(&self, _window: &mut Window, _cx: &mut App) -> bool {
        false
    }
    /// The page asks a question of its own over the window, which is dimmed meanwhile.
    fn is_asking(&self, _cx: &App) -> bool {
        false
    }
}

//! The recent list as the start screen shows it: the search field and the box of rows, two parts the screen
//! arranges. The rules (rows, highlight, filter, words) are `workbench`'s.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Escape, Input, InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::*;
use workbench::project_list::{Highlight, RowState, Rows};
use workbench::project_text::{THIS_WINDOW, no_match, opened_when, reason};
use workbench::display_path;

use crate::recent::checks::{CheckEvent, Checker};
use crate::recent::{LocalTime, Recent, RecentEvent};

mod row;

pub use row::{BOX_PADDING, ROW_HEIGHT};

const REMOVE_TOOLTIP: &str = "Remove from Recent Projects";

/// The field's height and the gap to the list under it.
pub const FIELD_HEIGHT: f32 = 32.;

/// A project chosen by a click on its row or Enter: the window checks its folder and opens it.
pub struct Chosen(pub PathBuf);

impl EventEmitter<Chosen> for ProjectList {}

/// The user removed the last row: the window shows its empty screen and moves the focus there.
pub struct Emptied;

impl EventEmitter<Emptied> for ProjectList {}

/// Escape in the popup's field: the popup closes; on the start screen it clears the field instead.
pub struct Dismissed;

impl EventEmitter<Dismissed> for ProjectList {}

/// A removal waiting for its write: the row it was, and whether its button held the focus.
struct Removal {
    index: usize,
    path: PathBuf,
    had_focus: bool,
    /// The project that was highlighted, when it was not the removed one: the highlight stays on it.
    highlighted: Option<PathBuf>,
}

/// A row as it is drawn: its words are made when the list is shown, not while it stays on screen.
struct Item {
    path: PathBuf,
    name: String,
    shown_path: String,
    time: String,
    state: RowState,
}

impl Item {
    fn is_missing(&self) -> bool {
        matches!(self.state, RowState::Missing(_))
    }

    /// The right end of line 1: the time, or the reason a missing folder cannot be opened.
    fn words(&self) -> String {
        match self.state {
            RowState::Missing(kind) => reason(kind).to_string(),
            RowState::ThisWindow => THIS_WINDOW.to_string(),
            _ => self.time.clone(),
        }
    }
}

pub struct ProjectList {
    recent: Entity<Recent>,
    checker: Entity<Checker>,
    input: Entity<InputState>,
    home: Option<PathBuf>,
    /// The open project of the window whose popup shows this list; none on the start screen.
    own: Option<PathBuf>,
    time: Arc<dyn LocalTime>,
    /// The time words of every entry, as worked out at the last showing.
    words: HashMap<PathBuf, String>,
    items: Vec<Item>,
    highlight: Highlight,
    /// The row under the pointer: its fill is drawn only then.
    hovered: Option<usize>,
    scroll: UniformListScrollHandle,
    /// The focus of the highlighted row's remove button, the one Tab stop of the rows.
    remove_focus: FocusHandle,
    removal: Option<Removal>,
    _subscriptions: [Subscription; 3],
}

impl ProjectList {
    pub fn new(
        recent: Entity<Recent>,
        checker: Entity<Checker>,
        home: Option<PathBuf>,
        own: Option<PathBuf>,
        time: Arc<dyn LocalTime>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search recent projects"));
        let typed = cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            match event {
                InputEvent::Change => this.search_changed(cx),
                // Ctrl+Enter is the kit's secondary confirm: it opens nothing.
                InputEvent::PressEnter { secondary: false, .. } => {
                    if let Some(row) = this.highlight.row() {
                        this.choose(row, cx);
                    }
                }
                _ => {}
            }
        });
        let listed = cx.subscribe_in(&recent, window, |this, _, event: &RecentEvent, window, cx| {
            if matches!(event, RecentEvent::Changed | RecentEvent::Removed) {
                this.changed(window, cx);
            }
        });
        // An answer changes only its row: the highlight and the field stay.
        let checked = cx.subscribe(&checker, |this, _, event: &CheckEvent, cx| {
            if matches!(event, CheckEvent::Changed) {
                this.filter(cx);
                cx.notify();
            }
        });
        let mut this = Self {
            recent,
            checker,
            input,
            home,
            own,
            time,
            words: HashMap::new(),
            items: Vec::new(),
            highlight: Highlight::after_filter(0),
            hovered: None,
            scroll: UniformListScrollHandle::new(),
            remove_focus: cx.focus_handle(),
            removal: None,
            _subscriptions: [typed, listed, checked],
        };
        this.show(cx);
        this
    }

    /// Whether the recent list holds a project: the screen then shows this list.
    pub fn has_projects(&self, cx: &App) -> bool {
        !self.recent.read(cx).list().entries().is_empty()
    }

    /// Whether the list is the Open Project popup's, where the own project is a row that opens nothing.
    fn in_popup(&self) -> bool {
        self.own.is_some()
    }

    /// The row a showing or a new filter highlights: the first, in the popup the first that is not the own project.
    fn first_row(&self) -> Highlight {
        let states: Vec<RowState> = self.items.iter().map(|item| item.state).collect();
        Highlight::at_show(&states, self.in_popup())
    }

    /// Whether the focus is in the field or on the highlighted row's own button: the highlight is then the strong one.
    fn focus_in_list(&self, window: &Window, cx: &App) -> bool {
        self.focus_handle(cx).is_focused(window) || self.remove_focus.is_focused(window)
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }

    /// The text of the search changed: the rows that match stay, the first is highlighted.
    fn search_changed(&mut self, cx: &mut Context<Self>) {
        self.filter(cx);
        self.highlight = self.first_row();
        self.hovered = None;
        if self.highlight.row().is_some() {
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        cx.notify();
    }

    /// Up and Down move the highlight and stop at the ends; the field's caret stays.
    fn move_highlight(&mut self, down: bool, cx: &mut Context<Self>) {
        let count = self.items.len();
        self.highlight = if down { self.highlight.down(count) } else { self.highlight.up(count) };
        if let Some(row) = self.highlight.row() {
            self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
        cx.notify();
    }

    /// Escape clears the field and does nothing else; in the popup it closes the popup.
    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_popup() {
            cx.emit(Dismissed);
        } else if !self.input.read(cx).value().is_empty() {
            self.clear_search(window, cx);
        }
    }

    /// The clear button: an empty field with the focus kept; a programmatic change sends no `Change` event.
    fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.focus(window, cx);
        });
        self.search_changed(cx);
    }

    /// The remove button of row `index` was pressed: the list changes when the file is written (not at all when
    /// it cannot be).
    fn remove(&mut self, index: usize, window: &Window, cx: &mut Context<Self>) {
        let Some(item) = self.items.get(index) else { return };
        let path = item.path.clone();
        let highlighted = self.highlight.row().filter(|row| *row != index).map(|row| self.items[row].path.clone());
        self.removal =
            Some(Removal { index, path: path.clone(), had_focus: self.remove_focus.is_focused(window), highlighted });
        self.recent.update(cx, |recent, cx| recent.removed(path, cx));
    }

    /// The list changed: shown again, and after our own removal the highlight and the focus go to the next row,
    /// else the previous.
    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show(cx);
        let Some(removal) = self.removal.take() else { return };
        // A change of another window leaves the removal waiting when its row is still there.
        if self.recent.read(cx).list().entries().iter().any(|entry| entry.path == removal.path) {
            self.removal = Some(removal);
            return;
        }
        let stays = removal.highlighted.and_then(|path| self.items.iter().position(|item| item.path == path));
        self.highlight = match stays {
            Some(row) => Highlight::at(row),
            None => Highlight::after_removal(removal.index, self.items.len()),
        };
        match self.highlight.row() {
            Some(row) => {
                self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
                if removal.had_focus {
                    window.focus(&self.remove_focus, cx);
                }
            }
            None if !self.in_popup() && !self.has_projects(cx) => cx.emit(Emptied),
            // The filter shows no row any more: the button is gone, the field holds the text to change.
            None if removal.had_focus => window.focus(&self.focus_handle(cx), cx),
            None => {}
        }
    }

    /// The list is shown (again): the words of the time are worked out, the first row is highlighted.
    fn show(&mut self, cx: &mut Context<Self>) {
        let recent = self.recent.read(cx);
        let now = self.time.civil(recent.now());
        self.words = recent
            .list()
            .entries()
            .iter()
            .map(|entry| (entry.path.clone(), opened_when(now, self.time.civil(entry.opened))))
            .collect();
        self.filter(cx);
        self.highlight = self.first_row();
        self.hovered = None;
        cx.notify();
    }

    /// The rows for the text in the field; no file work and no clock.
    fn filter(&mut self, cx: &App) {
        let text = self.input.read(cx).value();
        let rows = Rows::new(self.recent.read(cx).list(), &text, self.home.as_deref(), self.own.as_deref(), self.checker.read(cx).states());
        self.items = rows
            .rows()
            .iter()
            .map(|row| {
                let path = &row.entry.path;
                Item {
                    path: path.clone(),
                    name: path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into()),
                    shown_path: display_path(path, self.home.as_deref()),
                    time: self.words.get(path).cloned().unwrap_or_default(),
                    state: row.state,
                }
            })
            .collect();
    }

    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(item) = self.items.get(index) else { return };
        // A missing folder opens nothing; the next check of the list may find it back.
        if !item.is_missing() {
            cx.emit(Chosen(item.path.clone()));
        }
    }

    /// The search field, filling the width it is given.
    pub fn field(entity: &Entity<Self>, window: &Window, cx: &App) -> impl IntoElement {
        let this = entity.read(cx);
        let focused = this.focus_handle(cx).is_focused(window);
        let border = if focused { theme::ACCENT } else { theme::INPUT_BORDER };
        h_flex()
            .id("project-search")
            .test_support()
            .h(px(FIELD_HEIGHT))
            .flex_1()
            .min_w_0()
            .bg(rgb(theme::INPUT_BG))
            .border_1()
            .border_color(rgb(border))
            .rounded(px(4.))
            // The kit binds these keys in its own "Input" context, deeper than any context of ours, so a binding of
            // ours would never win; capturing the kit's actions on the way down takes them first. No
            // binding is registered, so no key of another focus (the terminal) is touched.
            .capture_action({
                let entity = entity.clone();
                move |_: &MoveUp, _, cx| {
                    entity.update(cx, |this, cx| this.move_highlight(false, cx));
                    cx.stop_propagation();
                }
            })
            .capture_action({
                let entity = entity.clone();
                move |_: &MoveDown, _, cx| {
                    entity.update(cx, |this, cx| this.move_highlight(true, cx));
                    cx.stop_propagation();
                }
            })
            .capture_action({
                let entity = entity.clone();
                move |_: &Escape, window, cx| {
                    entity.update(cx, |this, cx| this.escape(window, cx));
                    cx.stop_propagation();
                }
            })
            .child(
                Input::new(&this.input)
                    .appearance(false)
                    .pl(px(7.))
                    .prefix(Icon::new(Lucide::Search).w(px(16.)).h(px(16.)).text_color(rgb(theme::FG_MUTED)))
                    .suffix(div().children(this.clear_tooltip(cx).map(|tooltip| {
                        // The kit's own clear button has no tooltip and shows the hand pointer.
                        let entity = entity.clone();
                        div().pr(px(9.)).child(
                            Button::new("project-clear")
                                .ghost()
                                .icon(Icon::new(Lucide::X).w(px(14.)).h(px(14.)))
                                .tooltip(tooltip)
                                .w(px(20.))
                                .h(px(20.))
                                .tab_stop(false)
                                .on_click(move |_, window, cx| {
                                    entity.update(cx, |this, cx| this.clear_search(window, cx));
                                }),
                        )
                    }))),
            )
    }

    /// The tooltip of the field's clear button; none while the field is empty (no button).
    pub fn clear_tooltip(&self, cx: &App) -> Option<String> {
        (!self.input.read(cx).value().is_empty()).then(|| "Clear".to_string())
    }

    /// Whether row `index` shows its remove button: hovered, highlighted or missing rows only.
    fn remove_shown(&self, index: usize) -> bool {
        let Some(item) = self.items.get(index) else { return false };
        item.state != RowState::ThisWindow && (self.hovered == Some(index) || self.highlight.row() == Some(index) || item.is_missing())
    }

    /// The box's border: the popup's own border encloses the list there.
    fn border(&self) -> f32 {
        if self.in_popup() { 0. } else { 2. }
    }

    /// The height the box wants for the rows shown: `rows x 44 + 10`, 45 for the no-match line; the popup
    /// shows no box at all for a list without a row.
    pub fn wanted_height(&self) -> f32 {
        if self.words.is_empty() && self.in_popup() {
            return 0.;
        }
        if self.items.is_empty() {
            return 43. + self.border();
        }
        self.rows_height(self.items.len())
    }

    fn rows_height(&self, rows: usize) -> f32 {
        rows as f32 * ROW_HEIGHT + 2. * BOX_PADDING + self.border()
    }

    /// The line a search without a match shows in the box.
    fn no_match_text(&self, cx: &App) -> Option<String> {
        let text = self.input.read(cx).value();
        (self.items.is_empty() && !self.words.is_empty()).then(|| no_match(&text))
    }
}

/// What the behaviour tests ask of the list; a normal build has none of it.
#[cfg(feature = "test-support")]
impl ProjectList {
    pub fn shown(&self) -> Vec<crate::window::ShownProject> {
        (0..self.items.len()).map(|index| self.shown_row(index)).collect()
    }

    pub fn highlighted(&self) -> Option<usize> {
        self.highlight.row()
    }

    pub fn highlight_fill(&self, window: &Window, cx: &App) -> Option<u32> {
        self.highlight.row().map(|_| row::selection_fill(self.focus_in_list(window, cx)))
    }

    pub fn search_text(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }

    pub fn no_match_line(&self, cx: &App) -> Option<String> {
        self.no_match_text(cx)
    }

    /// The rows' texts as drawn in this window's width.
    pub fn drawn(&self, window: &Window, _cx: &App) -> Vec<crate::window::DrawnProject> {
        let fit = row::Fit::new(self, window);
        self.items
            .iter()
            .map(|item| {
                let cut = fit.cut(item, window);
                crate::window::DrawnProject {
                    name: cut.name,
                    path: cut.path,
                    time: item.words(),
                    tooltip: cut.path_cut.then(|| item.shown_path.clone()),
                }
            })
            .collect()
    }

    /// The row whose remove button has the focus (none while the focus is elsewhere).
    pub fn remove_focus(&self, window: &Window, _cx: &App) -> Option<usize> {
        self.remove_focus.is_focused(window).then(|| self.highlight.row()).flatten()
    }

    /// The tooltip of row `index`'s remove button; none while the row shows no button.
    pub fn remove_tooltip(&self, index: usize, _cx: &App) -> Option<String> {
        self.remove_shown(index).then(|| REMOVE_TOOLTIP.to_string())
    }
}

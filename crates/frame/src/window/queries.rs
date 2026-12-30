//! What the behaviour tests ask of the window; a normal build has none of it.

use std::path::Path;

use contract::{Ports, WindowParts, WindowRestart};

use crate::notices_view::{icon_of, marks_of};
use super::{AppWindow, OPEN_PROJECT, SETTINGS};
use super::close_guard::Leave;
use crate::recent::Origin;
use crate::work_area::{DrawnStrip, ListRow, PanelSummary};
use gpui_kit::*;

impl AppWindow {
    /// False when a part moved the focus during the last draw and no draw followed: what was drawn before the move still
    /// shows the old focus.
    pub fn drawn_with_focus(&self, window: &Window, cx: &App) -> bool {
        window.focused(cx) == self.focus_at_draw
    }

    /// The titles of the preview tabs of every panel (italics), in panel order.
    pub fn preview_tabs(&self, cx: &App) -> Vec<String> {
        self.work.read(cx).preview_titles(cx)
    }

    /// The text of the Editor-kind hint popover while it is open.
    pub fn hint_text(&self, cx: &App) -> Option<String> {
        self.work.read(cx).hint_text().map(str::to_string)
    }

    pub fn has_terminal(&self, cx: &App) -> bool {
        self.work.read(cx).has_panel()
    }

    /// The view of the active tab, as its component made it.
    pub fn active_view(&self, cx: &App) -> Option<AnyView> {
        self.work.read(cx).active_view()
    }

    /// The view of the active tab of the panel with this number (see `terminal_panels`).
    pub fn panel_view(&self, panel: u32, cx: &App) -> Option<AnyView> {
        self.work.read(cx).active_view_of(panel)
    }

    /// The strip of the panel with this number (see `terminal_panels`) as the last draw handed it to paint.
    pub fn drawn_strip(&self, panel: u32, cx: &App) -> Option<DrawnStrip> {
        self.work.read(cx).drawn_strip(panel)
    }

    /// The numbers of the items of the panel with this number, in tab order (`DrawnTab::item`).
    pub fn item_numbers(&self, panel: u32, cx: &App) -> Vec<u32> {
        self.work.read(cx).item_numbers(panel)
    }

    /// Makes the item (`DrawnTab::item`) its panel's preview tab; see `WorkArea::make_preview`.
    pub fn make_preview(&mut self, item: u32, cx: &mut Context<Self>) -> bool {
        self.work.update(cx, |work, cx| work.make_preview(item, cx))
    }

    /// Pins the item (`DrawnTab::item`); see `WorkArea::make_pinned`.
    pub fn make_pinned(&mut self, item: u32, cx: &mut Context<Self>) -> bool {
        self.work.update(cx, |work, cx| work.make_pinned(item, cx))
    }

    /// Adds an item made by the test to the kind `key`'s panel; returns its number (`DrawnTab::item`).
    pub fn add_made(&mut self, key: &str, item: Box<dyn contract::WorkItem>, cx: &mut Context<Self>) -> u32 {
        let kind = self.kind_of(key);
        self.work.update(cx, |work, cx| work.add_made(kind, item, cx))
    }

    /// The names of the tabs, in order.
    pub fn tab_names(&self, cx: &App) -> Vec<String> {
        self.work.read(cx).names(cx)
    }

    pub fn active_tab(&self, cx: &App) -> Option<String> {
        self.work.read(cx).active_name(cx)
    }

    /// The open folder has no terminal in the field: the work area shows the empty state.
    pub fn shows_empty_state(&self, cx: &App) -> bool {
        self.folder.path().is_some() && !self.work.read(cx).is_shown()
    }

    /// The place of the kind with this id in the strip.
    fn kind_of(&self, key: &str) -> layout::KindId {
        self.kinds.all().iter().find(|kind| kind.key == key).expect("the window has the kind").id
    }

    /// The icon state of the kind `key`: the layout's, but focused only while the terminal really has the focus.
    pub fn kind_icon(&self, key: &str, window: &Window, cx: &App) -> layout::KindState {
        self.work.read(cx).icon_state(self.kind_of(key), window, cx)
    }

    /// The count on the kind's icon.
    pub fn kind_badge(&self, key: &str, cx: &App) -> usize {
        self.work.read(cx).count(self.kind_of(key))
    }

    /// The text on the kind icon's badge; none at 0.
    pub fn kind_badge_label(&self, key: &str, cx: &App) -> Option<String> {
        self.work.read(cx).badge(self.kind_of(key))
    }

    pub fn kind_tooltip(&self, key: &str, window: &Window, cx: &App) -> String {
        self.work.read(cx).tooltip(self.kind_of(key), window, cx)
    }

    /// A panel is in the field (not hidden, not absent).
    pub fn terminal_shown(&self, cx: &App) -> bool {
        self.work.read(cx).is_shown()
    }

    /// An item of the work area holds the keyboard focus.
    pub fn terminal_focused(&self, window: &Window, cx: &App) -> bool {
        self.work.read(cx).has_focus(window, cx)
    }

    /// The texts of the empty state, top to bottom.
    pub fn empty_state_lines(&self, cx: &App) -> Vec<String> {
        self.work.read(cx).empty_lines()
    }

    /// The Terminal panels: shown ones in reading order, then hidden ones in hide order.
    pub fn terminal_panels(&self, cx: &App) -> Vec<PanelSummary> {
        self.work.read(cx).summaries(cx)
    }

    pub fn focused_panel(&self, cx: &App) -> Option<u32> {
        self.work.read(cx).focused_panel()
    }

    /// The tab strip's menu while it is open.
    pub fn split_menu(&self, cx: &App) -> Option<Vec<ListRow>> {
        self.work.read(cx).split_menu(cx)
    }

    /// The restart confirmation's title and detail while it is open.
    pub fn restart_confirm(&self, cx: &App) -> Option<Vec<String>> {
        self.work.read(cx).restart_confirm()
    }

    /// The label of the confirmation's button that holds the keyboard focus.
    pub fn restart_confirm_focus(&self, window: &Window, cx: &App) -> Option<String> {
        self.work.read(cx).restart_confirm_focus(window)
    }

    /// The panel list's rows while it is open.
    pub fn panel_list(&self, cx: &App) -> Option<Vec<ListRow>> {
        self.work.read(cx).panel_list(cx)
    }

    /// The divider (its index in the field) lit by 300 ms of hover.
    pub fn lit_divider(&self, cx: &App) -> Option<usize> {
        self.work.read(cx).lit_divider()
    }

    /// The Terminal icon in the strip holds the keyboard focus.
    pub fn terminal_icon_has_focus(&self, window: &Window, cx: &App) -> bool {
        self.work.read(cx).icon_has_focus(window)
    }

    /// The tab with this title holds the keyboard focus.
    pub fn tab_has_focus(&self, title: &str, window: &Window, cx: &App) -> bool {
        self.work.read(cx).tab_has_focus(title, window, cx)
    }

    /// The + of a tab strip holds the keyboard focus.
    pub fn plus_has_focus(&self, window: &Window, cx: &App) -> bool {
        self.work.read(cx).plus_has_focus(window)
    }

    /// The empty state's button holds the keyboard focus.
    pub fn empty_button_has_focus(&self, window: &Window, cx: &App) -> bool {
        self.work.read(cx).empty_button_has_focus(window)
    }

    /// One of the Open Folder buttons holds the keyboard focus.
    pub fn open_folder_button_has_focus(&self, window: &Window) -> bool {
        let focus = &self.open_focus;
        [&focus.project, &focus.gone, &focus.primary].iter().any(|handle| handle.is_focused(window))
    }

    /// The tooltip of the empty state's button, if it has one.
    pub fn empty_tooltip(&self, cx: &App) -> Option<String> {
        self.work.read(cx).empty_tooltip()
    }

    /// Whether the empty state's button is enabled.
    pub fn empty_state_enabled(&self, cx: &App) -> bool {
        self.work.read(cx).empty_state_enabled()
    }
}

/// One line of a toast as drawn: its text and the range set in the mono font, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawnLine {
    pub text: String,
    pub mono: Option<std::ops::Range<usize>>,
}

/// One project row of the start screen's list as the window shows it: its words and the colours (0xRRGGBB) of
/// its name and path in the row's present state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownProject {
    pub name: String,
    /// The path as shown, the home folder written `~`.
    pub path: String,
    /// The time words, as worked out when the list was shown; in a muted row the reason.
    pub time: String,
    pub name_color: u32,
    pub path_color: u32,
    /// The `triangle-alert` icon stands where the time was (a muted row).
    pub warning: bool,
}

/// One project row's texts as the row draws them: the name cut with "…" when it does not fit, the
/// path cut in the middle when it does not fit, the time never cut, and the row's tooltip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawnProject {
    pub name: String,
    pub path: String,
    pub time: String,
    /// The full path, only on a row whose path is cut; none on every other row.
    pub tooltip: Option<String>,
}

/// A notice as the model holds it: its title, its tone and the labels of its buttons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownNotice {
    pub id: u64,
    pub title: String,
    pub tone: contract::Tone,
    pub actions: Vec<String>,
}

/// A toast's two lines as drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawnNotice {
    /// The colour of the toast's icon.
    pub icon: u32,
    pub title: DrawnLine,
    pub detail: DrawnLine,
}

impl AppWindow {
    /// The user's home as the window knows it, for a test of the paths it shows.
    pub fn set_home(&mut self, home: std::path::PathBuf, cx: &mut Context<Self>) {
        self.home = Some(home.clone());
        if let Some(folder) = self.folder.path() {
            self.work.update(cx, |work, _| work.set_roots(folder, Some(home)));
        }
    }

    /// The second line of each notice.
    pub fn notice_details(&self) -> Vec<String> {
        self.notices.shown().iter().map(|n| n.detail.clone()).collect()
    }

    /// Each notice's lines with the range drawn in the mono font, as `notices_view` draws them.
    pub fn notice_drawn(&self, _window: &Window) -> Vec<DrawnNotice> {
        let line = |(text, mono): (&str, Option<std::ops::Range<usize>>)| DrawnLine { text: text.into(), mono };
        let shown = self.notices.shown();
        shown
            .iter()
            .map(|n| {
                let [title, detail] = crate::notices_view::lines(n);
                let (_, icon) = icon_of(marks_of(&self.marks, n.id));
                DrawnNotice { icon, title: line(title), detail: line(detail) }
            })
            .collect()
    }

    /// The rows of the window's copy of the recent list.
    pub fn recent_row_count(&self, cx: &App) -> usize {
        self.recent.read(cx).rows()
    }

    /// How many times the window's copy of the list told it changed.
    pub fn recent_changed_count(&self, cx: &App) -> usize {
        self.recent.read(cx).changes()
    }

    /// What `decided` and the command line do once the folder is checked: the window takes `path` here and records
    /// the opening with `origin`, all in this call (the file work follows on the background executor).
    pub fn open_checked(&mut self, path: std::path::PathBuf, origin: crate::recent::Origin, cx: &mut Context<Self>) {
        self.open_here(path, origin, cx);
    }

    /// The user's act of opening `path` in this window: the window's question comes first when it has one.
    pub fn open_requested(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        self.leave_after_question(Leave::Open(path, Origin::ByUser), cx);
    }
}

impl AppWindow {
    /// Whether the start screen shows the list: no folder, and the recent list holds a project.
    fn list_shown(&self, cx: &App) -> bool {
        self.side.is_none() && !self.folder.is_gone() && self.projects.read(cx).has_projects(cx)
    }

    /// The rows the start screen's list shows (after the search), top to bottom.
    pub fn shown_projects(&self, cx: &App) -> Vec<ShownProject> {
        self.projects.read(cx).shown()
    }

    /// The index (in `shown_projects`) of the highlighted row.
    pub fn highlighted_project(&self, cx: &App) -> Option<usize> {
        self.projects.read(cx).highlighted()
    }

    /// The fill colour (0xRRGGBB) the highlighted row is drawn with: `list.sel` while the search field holds the
    /// focus, `list.sel.inactive` while the focus is elsewhere; none without a highlight.
    pub fn highlight_fill(&self, window: &Window, cx: &App) -> Option<u32> {
        self.projects.read(cx).highlight_fill(window, cx).filter(|_| self.list_shown(cx))
    }

    /// The text in the search field.
    pub fn project_search_text(&self, cx: &App) -> String {
        self.projects.read(cx).search_text(cx)
    }

    /// The one muted line of a search without a match; none while a row stays or the list is not shown.
    pub fn no_match_line(&self, cx: &App) -> Option<String> {
        self.projects.read(cx).no_match_line(cx).filter(|_| self.list_shown(cx))
    }

    /// The search field has the keyboard focus.
    pub fn project_search_focused(&self, window: &Window, cx: &App) -> bool {
        self.projects.read(cx).focus_handle(cx).is_focused(window)
    }

    /// The tooltip of the search field's clear button, if the button is there.
    pub fn clear_tooltip(&self, cx: &App) -> Option<String> {
        self.projects.read(cx).clear_tooltip(cx).filter(|_| self.list_shown(cx))
    }

    /// The rows' texts as drawn in this window's width, top to bottom.
    pub fn drawn_projects(&self, window: &Window, cx: &App) -> Vec<DrawnProject> {
        self.projects.read(cx).drawn(window, cx)
    }

    /// The index (in `shown_projects`) of the row whose remove button holds the keyboard focus.
    pub fn project_remove_focus(&self, window: &Window, cx: &App) -> Option<usize> {
        self.projects.read(cx).remove_focus(window, cx)
    }

    /// The tooltip of row `index`'s remove button; none while that row shows no button.
    pub fn remove_tooltip(&self, index: usize, cx: &App) -> Option<String> {
        self.projects.read(cx).remove_tooltip(index, cx)
    }
}

/// What the Open Project popup shows: its rows as the list shows them (the own project's time is
/// "This window"), the highlight, the field and where the focus is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownPopup {
    pub rows: Vec<ShownProject>,
    /// The index (in `rows`) of the highlighted row.
    pub highlighted: Option<usize>,
    /// The text in the popup's search field.
    pub search: String,
    /// The muted line under the field ("A project opens in this window.") while this window's folder is gone.
    pub note: Option<String>,
    pub field_focused: bool,
    /// The Open Folder… item holds the keyboard focus.
    pub item_focused: bool,
    /// The remove button of the highlighted row holds the keyboard focus.
    pub remove_focused: bool,
}

/// The button that opens the popup, in the header or the strip: the text of its tooltip, whether
/// the popup is open (the button is then drawn pressed, toolbar.active: the model's state,
/// not the look) and whether it holds the keyboard focus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenProjectButton {
    pub tooltip: String,
    pub pressed: bool,
    pub focused: bool,
}

impl AppWindow {
    /// The Open Project popup; none while it is closed.
    pub fn project_popup(&self, window: &Window, cx: &App) -> Option<ShownPopup> {
        self.shown_popup(window, cx)
    }

    /// The popup box's rectangle in window coordinates, border included; empty while it is closed.
    pub fn project_popup_bounds(&self, window: &Window, cx: &App) -> Bounds<Pixels> {
        self.popup_rectangle(window, cx)
    }

    pub fn settings_gear(&self, window: &Window, cx: &App) -> OpenProjectButton {
        OpenProjectButton {
            tooltip: SETTINGS.into(),
            pressed: crate::settings::is_open(window, cx),
            focused: self.open_focus.settings.is_focused(window),
        }
    }

    /// The Open Project button.
    pub fn open_project_button(&self, window: &Window, _cx: &App) -> OpenProjectButton {
        OpenProjectButton {
            tooltip: OPEN_PROJECT.into(),
            pressed: self.popup.is_some(),
            focused: self.open_focus.project.is_focused(window),
        }
    }
}

impl super::AppWindow {
    /// The notices shown, oldest first, with what a poster set on them.
    pub fn shown_notices(&self) -> Vec<ShownNotice> {
        self.notices
            .shown()
            .iter()
            .map(|n| {
                let mark = marks_of(&self.marks, n.id);
                ShownNotice {
                    id: n.id,
                    title: n.title.clone(),
                    tone: mark.map_or(contract::Tone::Error, |mark| mark.tone),
                    actions: mark.map_or_else(Vec::new, |mark| mark.actions.iter().map(|a| a.label.clone()).collect()),
                }
            })
            .collect()
    }
}

/// What the behaviour tests ask of the window; a normal build has none of it.
#[cfg(feature = "test-support")]
impl AppWindow {
    pub fn folder_path(&self) -> Option<&Path> {
        self.folder.path()
    }

    /// The side bar's view of the open folder, as the component made it.
    pub fn side_view(&self) -> Option<AnyView> {
        self.side.clone()
    }

    /// The handle that focuses the side view, as its maker gave it.
    pub fn side_focus(&self) -> Option<FocusHandle> {
        self.side_focus.clone()
    }

    /// The tooltip of the folder name in the side bar's header (the path with `~`).
    pub fn header_tooltip(&self) -> String {
        self.folder_path_text()
    }

    /// From now on a layout write is under way that never ends, as on a disk that hangs.
    pub fn hang_layout_writes(&mut self) {
        self.layout_writing = true;
    }

    pub fn is_gone(&self) -> bool {
        self.folder.is_gone()
    }

    pub fn window_title(&self) -> String {
        self.folder.window_title()
    }

    /// The two runs the title bar draws, as text.
    pub fn title_bar_text(&self) -> String {
        let text = self.folder.title_bar(&self.version);
        format!("{}{}", text.folder.unwrap_or_default(), text.app)
    }

    /// What the parts keep for this window, for the components' own queries.
    pub fn parts(&self) -> &WindowParts {
        &self.parts
    }

    /// The window's restart port, as the frame hands it to the title-bar elements.
    pub fn restart_port(&self, cx: &Context<Self>) -> WindowRestart {
        Self::restart_port_of(cx.weak_entity(), self.handle)
    }

    /// The window's own ports, as the frame hands them to every maker.
    pub fn ports(&self) -> Ports {
        self.ports.clone()
    }

    pub fn notice_titles(&self) -> Vec<String> {
        self.notices.shown().iter().map(|n| n.title.clone()).collect()
    }
}

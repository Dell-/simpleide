//! The page of the keyboard shortcuts: its groups and their rows.

mod model;
mod open_row;
mod page;
mod reset_all;
mod search;
mod side;
mod view;
mod walk;
mod words;

use gpui_kit::component::dialog::DialogId;
use gpui_kit::*;
use workbench::shortcuts::{Level, System};

use super::controls::Control;
#[cfg(feature = "test-support")]
use super::controls::written;
use crate::shortcuts::{ProjectSide, Shortcuts};
use model::{Entry, Model};
use open_row::OpenRow;
pub(super) use page::ShortcutsPage;

struct Said {
    failed: bool,
    text: String,
    /// Only after a change of this page; a failed write has none.
    undo: Option<Undo>,
}

#[derive(Clone, Copy)]
struct Undo {
    /// `Shortcuts::made` right after the change.
    made: u64,
    /// The row it was made on, the first one of Reset All.
    row: &'static str,
    level: Level,
}

pub(super) struct Page {
    /// Of the window's Undo and of its search field.
    undo_focus: FocusHandle,
    search_focus: FocusHandle,
    /// Global or Project: whose keys the page shows and changes.
    side: Level,
    /// The project as last seen.
    project: ProjectSide,
    model: Model,
    /// The groups the search and Show Changed leave, each with the rows they leave.
    shown: Vec<(usize, Vec<usize>)>,
    /// The text of the search field.
    typed: String,
    /// The headings and rows are the direct children of this scroll.
    scroll: ScrollHandle,
    rows_focus: FocusHandle,
    /// The focused row, counted over the shown rows.
    row: usize,
    /// The shown group last gone to and where that left the scroll: the end of the page can keep it from the top.
    picked: Option<(usize, Pixels)>,
    open: Option<OpenRow>,
    changed_only: bool,
    show_changed: FocusHandle,
    reset_all: FocusHandle,
    question: WeakEntity<super::question::Question>,
    question_dialog: Option<DialogId>,
    said: Option<Said>,
    _keys_changed: Subscription,
    _rows_focused: Subscription,
}

impl Page {
    pub(super) fn new(
        undo_focus: FocusHandle,
        search_focus: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let model = model::read(Shortcuts::of(cx).read(cx), Level::Global);
        let _keys_changed = cx.observe(&Shortcuts::of(cx), |this, _, cx| this.keys_changed(cx));
        let rows_focus = cx.focus_handle().tab_stop(true);
        let _rows_focused = cx.on_focus(&rows_focus, window, Self::rows_focused);
        Self {
            undo_focus,
            search_focus,
            side: Level::Global,
            project: Shortcuts::of(cx).read(cx).project().clone(),
            shown: search::found(&model, ""),
            model,
            typed: String::new(),
            scroll: ScrollHandle::new(),
            rows_focus,
            row: 0,
            picked: None,
            open: None,
            changed_only: false,
            show_changed: cx.focus_handle().tab_stop(true),
            reset_all: cx.focus_handle().tab_stop(true),
            question: WeakEntity::new_invalid(),
            question_dialog: None,
            said: None,
            _keys_changed,
            _rows_focused,
        }
    }

    pub(super) fn say_failed(&mut self, text: String, cx: &mut Context<Self>) {
        self.said = Some(Said { failed: true, text, undo: None });
        cx.notify();
    }

    /// A look changed nothing, so the change before it can still be undone.
    pub(super) fn say_not_looked(&mut self, text: String, cx: &mut Context<Self>) {
        let undo = self.said.as_ref().and_then(|said| said.undo);
        self.say_failed(text, cx);
        if let Some(said) = &mut self.said {
            said.undo = undo;
        }
    }

    fn say_changed(&mut self, text: String, row: &'static str, cx: &App) {
        let undo = Some(Undo { made: Shortcuts::of(cx).read(cx).made(), row, level: self.side });
        self.said = Some(Said { failed: false, text, undo });
    }

    fn offered_undo(&self, cx: &App) -> Option<Undo> {
        let made = Shortcuts::of(cx).read(cx).made();
        self.said.as_ref().and_then(|said| said.undo).filter(|undo| undo.made == made)
    }

    pub(super) fn offers_undo(&self, cx: &App) -> bool {
        self.offered_undo(cx).is_some()
    }

    pub(super) fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(undo) = self.offered_undo(cx) else { return };
        let text = Shortcuts::of(cx).update(cx, |shortcuts, cx| {
            let edits = shortcuts.undo().to_vec();
            shortcuts.change(undo.level, edits, cx);
            words::undone(shortcuts, undo.level)
        });
        self.said = Some(Said { failed: false, text, undo: None });
        self.focus_near(undo.row, window, cx);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let focused = self.shown_rows().nth(self.row).map(|entry| entry.row.id);
        self.model = model::read(Shortcuts::of(cx).read(cx), self.side);
        self.find();
        let kept = self.shown_rows().position(|entry| Some(entry.row.id) == focused);
        if let Some(at) = kept {
            self.row = at;
        }
        cx.notify();
    }

    /// Gives the focus to `row`; where it is not shown, to the next one shown, else the one before, else the search
    /// field.
    fn focus_near(&mut self, row: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh(cx);
        let wanted = self
            .model
            .groups
            .iter()
            .enumerate()
            .find_map(|(group, rows)| rows.rows.iter().position(|entry| entry.row.id == row).map(|at| (group, at)));
        let shown = self.shown.iter().flat_map(|(group, rows)| rows.iter().map(|&at| (*group, at)));
        let near = shown.clone().position(|place| Some(place) >= wanted).or_else(|| shown.count().checked_sub(1));
        let Some(near) = near else { return window.focus(&self.search_focus, cx) };
        self.row = near;
        window.focus(&self.rows_focus, cx);
        self.scroll.scroll_to_item(self.row_child(near));
    }

    pub(super) fn system(&self) -> System {
        self.model.system
    }

    pub(super) fn is_waiting(&self) -> bool {
        self.open.as_ref().is_some_and(OpenRow::is_waiting)
    }

    fn searching(&self) -> bool {
        !self.typed.is_empty()
    }

    fn changed_count(&self) -> usize {
        self.model.groups.iter().flat_map(|group| &group.rows).filter(|entry| entry.below.is_some()).count()
    }

    fn show_changed_control(&self) -> Control {
        let count = self.changed_count();
        let off = (count == 0).then_some("Show Changed: nothing is changed");
        Control { label: format!("Show Changed ({count})"), off }
    }

    fn reset_all_control(&self) -> Control {
        let (label, off) = match self.side {
            Level::Project => ("Reset All to Global…", "Reset All to Global: nothing is changed"),
            _ => ("Reset All to Defaults…", "Reset All to Defaults: nothing is changed"),
        };
        Control { label: label.to_owned(), off: (self.changed_count() == 0).then_some(off) }
    }

    fn toggle_changed(&mut self, cx: &mut Context<Self>) {
        self.changed_only = !self.changed_only;
        self.search_changed(cx);
    }

    /// Show Changed goes off with the last changed row. An open row that is no longer shown is closed unchanged.
    fn find(&mut self) {
        self.shown = search::found(&self.model, &self.typed);
        self.changed_only &= self.changed_count() > 0;
        if self.changed_only {
            for (group, rows) in &mut self.shown {
                rows.retain(|&row| self.model.groups[*group].rows[row].below.is_some());
            }
            self.shown.retain(|(_, rows)| !rows.is_empty());
        }
        self.row = self.row.min(self.row_count().saturating_sub(1));
        if let Some(open) = &self.open
            && !self.shown_rows().any(|entry| entry.row.id == open.row)
        {
            self.open = None;
        }
    }

    fn row_count(&self) -> usize {
        self.shown.iter().map(|(_, rows)| rows.len()).sum()
    }

    fn search_changed(&mut self, cx: &mut Context<Self>) {
        self.find();
        self.show_top(cx);
    }

    fn shown_rows(&self) -> impl Iterator<Item = &Entry> {
        self.shown.iter().flat_map(|(group, rows)| rows.iter().map(|&row| &self.model.groups[*group].rows[row]))
    }

    /// The lines of `test_support::settings_controls`.
    #[cfg(feature = "test-support")]
    pub(super) fn controls(&self, cx: &App) -> Vec<String> {
        let undo = self.offers_undo(cx).then(|| "Undo".to_owned());
        let buttons =
            [written(self.show_changed_control(), self.changed_only), written(self.reset_all_control(), false)];
        buttons.into_iter().chain(undo).collect()
    }

    /// The name of `test_support::settings_focus`.
    #[cfg(feature = "test-support")]
    pub(super) fn focus_name(&self, window: &Window, cx: &App) -> Option<String> {
        if let Some(name) = self.question_focus(window, cx) {
            return Some(name);
        }
        if self.rows_focus.is_focused(window) {
            return self.shown_rows().nth(self.row).map(|entry| entry.row.name.to_owned());
        }
        let stops = [(&self.show_changed, "Show Changed"), (&self.reset_all, "Reset All")];
        stops.into_iter().find_map(|(stop, name)| stop.is_focused(window).then(|| name.to_owned()))
    }

    /// The lines of `test_support::settings_lines`.
    #[cfg(feature = "test-support")]
    pub(super) fn lines(&self, _cx: &App) -> Vec<String> {
        let system = self.model.system;
        let mut lines = vec![format!("{} | {}", view::ACTION, view::KEYS)];
        if self.shown.is_empty() {
            lines.push(search::NOTHING.to_owned());
        }
        for (group, rows) in &self.shown {
            let group = &self.model.groups[*group];
            lines.extend([group.section.name.to_owned(), group.section.line.to_owned()]);
            for entry in rows.iter().map(|&row| &group.rows[row]) {
                let cell = entry.cell.written(system, super::caps::drawn);
                let under = entry.grey.iter().chain(&entry.states).cloned();
                let fields: Vec<String> = [entry.row.name.to_owned(), cell].into_iter().chain(under).collect();
                lines.push(fields.join(" | "));
            }
        }
        lines
    }
}

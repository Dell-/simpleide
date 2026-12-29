//! What the tests read from the tree.

use super::row::label;
use super::*;
use crate::agents::{KNOWN, Row};
use crate::file_icon::Choice;

impl TreeView {
    /// The id, the step and the typed word of each agent found.
    pub fn agent_rows(&self, cx: &App) -> Vec<(&'static str, terminal::lookup::Step, String)> {
        let rows = KNOWN.iter().zip(self.agents.read(cx).rows());
        rows.filter_map(|(known, row)| match row {
            Row::Found(found) => Some((known.id, found.step, found.command.clone())),
            Row::NotFound | Row::Given { .. } | Row::GivenUnusable { .. } => None,
        })
        .collect()
    }

    pub fn agent_shell(&self, cx: &App) -> String {
        format!("{:?}", self.agents.read(cx).shell())
    }

    pub fn names(&self) -> Vec<String> {
        self.rows.iter().filter(|row| row.message.is_none()).map(|row| row.name.clone()).collect()
    }

    /// The label of every visible row, message rows included.
    pub fn lines(&self) -> Vec<String> {
        self.rows.iter().map(label).collect()
    }

    /// The name of the first row in view.
    pub fn top_row(&self) -> Option<String> {
        self.rows.get(self.top_index()).map(label)
    }

    pub fn selected(&self) -> Option<String> {
        self.rows.iter().find(|row| row.selected).map(label)
    }

    /// The two texts shown when the open folder is empty, else none.
    pub fn empty_lines(&self) -> Vec<String> {
        if self.tree.root_is_empty() { EMPTY_FOLDER.iter().map(ToString::to_string).collect() } else { Vec::new() }
    }

    /// The rows of each level of the open folder menu, level 1 first; empty while no menu is open.
    pub fn menu_shown(&self, cx: &App) -> Vec<Vec<theme::menu::ShownRow>> {
        self.menu.as_ref().map_or_else(Vec::new, |open| open.menu.read(cx).shown(cx))
    }

    /// The label of the row the open folder menu is for (the row that keeps the hover fill), none with no menu.
    pub fn menu_row(&self) -> Option<String> {
        self.menu.as_ref().map(|open| open.row.clone())
    }

    /// The window point the tree asked the menu to open at (before the menu keeps it 8 px inside the window).
    pub fn menu_at(&self) -> Option<(f32, f32)> {
        self.menu.as_ref().map(|open| open.at)
    }

    /// What the line about the last Hide says.
    pub fn hidden_line_text(&self, cx: &App) -> Option<String> {
        self.hidden.read(cx).said_in(crate::hidden_files::MadeIn::Tree).map(|said| said.text.to_string())
    }

    /// What a paste does when `path` (relative to the open folder) stands on the disk.
    pub fn say_made(&mut self, path: &str, cx: &mut Context<Self>) {
        let path = self.root.join(path);
        let dir = path.parent().expect("a folder").to_path_buf();
        self.tell_if_hidden(&path, &mut super::hidden::Made::new(&dir, "made"), cx);
    }

    /// The tooltip of the row with this name.
    pub fn tooltip_of(&self, name: &str, window: &Window) -> Option<String> {
        self.rows.iter().find(|row| row.name == name).and_then(|row| self.row_tooltip(row, self.has_tab(row), window))
    }

    /// The icon a contribution gives for the row.
    pub fn file_icon_of(&self, name: &str) -> Option<contract::Lucide> {
        match self.icon_of(name)? {
            Choice::Contributed(icon) => Some(icon),
            Choice::Known(_) => None,
        }
    }

    /// The name of the known file type's icon the row has.
    pub fn known_icon_of(&self, name: &str) -> Option<&'static str> {
        match self.icon_of(name)? {
            Choice::Contributed(_) => None,
            Choice::Known(place) => Some(file_tree::FILE_TYPES[place].icon),
        }
    }

    fn icon_of(&self, name: &str) -> Option<Choice> {
        self.rows.iter().find(|row| row.name == name).and_then(|row| crate::file_icon::choose(row, &self.ports))
    }

    /// The list is longer than the view, so the slider shows.
    pub fn overflows(&self) -> bool {
        self.scroll.is_scrollable()
    }

    pub fn has_focus(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    /// The listings started so far, without the watch's.
    pub fn loads(&self) -> usize {
        self.loads
    }

    pub fn row_builds(&self) -> usize {
        self.row_builds
    }

    /// How many folders were listed again because they changed during their first listing.
    pub fn repeats(&self) -> usize {
        self.repeats
    }

    /// What the watch says when the folder at `path` (relative to the open one) changed.
    pub fn say_changed(&mut self, path: &str, cx: &mut Context<Self>) {
        self.refresh_from_watch(&[DiskChange::Dir(path.into())], cx);
    }

    /// The list is scrolled down from its top (a reveal scrolls the row in).
    pub fn is_scrolled(&self) -> bool {
        self.scroll.0.borrow().base_handle.offset().y < px(0.)
    }

    /// "Reading folder… N entries" while the bar shows.
    pub fn reading_text(&self) -> Option<String> {
        self.reading.count().map(reading_folder)
    }

    /// The looks of the draws so far at whether a row's file is open.
    pub fn mark_lookups(&self) -> usize {
        self.mark_lookups.get()
    }

    /// The open paths given a row so far.
    pub fn marks_placed(&self) -> usize {
        self.marks_placed
    }
}

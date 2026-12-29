//! The read-only queries of the text view, for the behaviour tests.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use contract::Saved;
use editor::save::SaveMode;
use gpui_kit::component::input::{EditorState, GutterStyle};
use gpui_kit::*;

use super::find::Ask;
use super::{Content, TextView, line_numbers};
use crate::find_bar::{FindStatus, StatusWords, status_words};
use crate::large_item::LargeView;
use crate::watch::Watches;

/// The most text undo keeps for reloads in the editors made after it is set, in the place of the app's.
pub struct UndoLimit(pub usize);

impl Global for UndoLimit {}

/// The ranges of the current match's collection and of the others'.
type Marks = (Vec<Range<usize>>, Vec<Range<usize>>);

impl TextView {
    /// Saves as any part's request does, whatever the tab's state, for the behaviour tests.
    pub fn ask_save(&mut self, cx: &mut Context<Self>) -> Task<Saved> {
        self.save(SaveMode::Checked, cx)
    }

    /// How many times the whole text was put into an editor, for the behaviour tests.
    pub fn texts_set(&self) -> usize {
        self.texts_set
    }

    /// The line and column of the cursor, 0-based, for the behaviour tests.
    pub fn cursor(&self, cx: &App) -> Option<(u32, u32)> {
        let position = self.editor.as_ref()?.read(cx).cursor_position();
        Some((position.line, position.character))
    }

    /// The cursor's row, as last laid out, for the behaviour tests.
    pub fn cursor_bounds(&self, cx: &App) -> Option<Bounds<Pixels>> {
        let state = self.editor.as_ref()?.read(cx);
        state.range_to_bounds(&state.selected_range())
    }

    /// The text area, as last laid out, for the behaviour tests.
    pub fn text_bounds(&self, cx: &App) -> Option<Bounds<Pixels>> {
        Some(self.editor.as_ref()?.read(cx).input_bounds())
    }

    /// The kit's editor state, for the behaviour tests to watch.
    pub fn editor_state(&self) -> Option<Entity<EditorState>> {
        self.editor.clone()
    }

    /// The look of the line numbers handed to the kit, for the behaviour tests.
    pub fn gutter_style(&self) -> GutterStyle {
        line_numbers()
    }

    /// Presence and checked state of the blame entry in the most recent editor context menu.
    pub fn blame_menu_offer(&self) -> Option<bool> {
        self.blame.menu_offer.get()
    }

    /// How far the text is scrolled down, in pixels (zero or less), for the behaviour tests.
    pub fn scroll_top(&self, cx: &App) -> Option<f64> {
        Some(self.editor.as_ref()?.read(cx).scroll_y_f64())
    }

    /// Types `text` at the cursor, also in a tab that is not shown, for the behaviour tests.
    pub fn insert(&self, text: &str, window: &mut Window, cx: &mut App) {
        if let Some(editor) = &self.editor {
            let text = text.to_string();
            editor.update(cx, |state, cx| state.insert(text, window, cx));
        }
    }

    /// Whether the find bar is open, and in replace mode, for the behaviour tests.
    pub fn find_bar(&self, cx: &App) -> Option<(bool, bool)> {
        self.editor.as_ref()?;
        let open = self.find.as_ref().filter(|find| find.open);
        Some((open.is_some(), open.is_some_and(|find| find.bar.read(cx).shows_replace())))
    }

    /// Puts `status` into the open bar, the forms of the large view among them, for the behaviour tests.
    pub fn show_find_status(&self, status: FindStatus, cx: &mut App) {
        if let Some(find) = &self.find {
            find.bar.update(cx, |bar, cx| bar.set_status(status, cx));
        }
    }

    /// The flag that ends the search now running, for the behaviour tests.
    pub fn find_search_flag(&self) -> Option<Arc<AtomicBool>> {
        Some(self.find.as_ref()?.running.as_ref()?.cancel.clone())
    }

    /// What the find bar's status shows; `None` without a bar, for the behaviour tests.
    pub fn find_status(&self, cx: &App) -> Option<StatusWords> {
        if let Content::Large(large) = &self.content {
            return large.view.read(cx).find_status(cx);
        }
        let find = self.find.as_ref().filter(|find| find.open)?;
        Some(status_words(find.bar.read(cx).status()))
    }

    /// The ranges of the two decoration collections of the find marks, the current match's and the others', for the
    /// behaviour tests.
    pub fn find_marks(&self, cx: &App) -> Option<Marks> {
        let find = self.find.as_ref()?;
        Some((find.current_mark.get_ranges(cx), find.other_marks.get_ranges(cx)))
    }

    /// Replaces the current match as the bar's "Replace" does, whatever the tab's state, for the behaviour tests.
    pub fn ask_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask(Ask::Replace, window, cx);
    }

    /// Replaces every match as the bar's "Replace All" does, whatever the tab's state, for the behaviour tests.
    pub fn ask_replace_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask(Ask::ReplaceAll, window, cx);
    }

    /// Puts `text` at the cursor as an input method's unfinished composition, for the behaviour tests.
    pub fn compose(&self, text: &str, window: &mut Window, cx: &mut App) {
        if let Some(editor) = &self.editor {
            editor.update(cx, |state, cx| state.replace_and_mark_text_in_range(None, text, None, window, cx));
        }
    }

    /// The window's watched folders, for the behaviour tests.
    pub fn watches(&self) -> Rc<Watches> {
        self.watches.clone()
    }

    /// The coloured pieces of each of the first `count` lines of the text, as the editor paints them, for the
    /// behaviour tests.
    pub fn line_colors(&self, count: usize, cx: &App) -> Vec<Vec<(String, Hsla)>> {
        let Some(editor) = &self.editor else { return Vec::new() };
        let text = editor.read(cx).text().clone();
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        let picked = crate::highlighter::pick(&name, &self.ports.contributions);
        crate::highlighter::line_colors(picked, &text, count)
    }

    /// The large view of this tab, for the behaviour tests.
    pub fn large_view(&self) -> Option<Entity<LargeView>> {
        match &self.content {
            Content::Large(large) => Some(large.view.clone()),
            _ => None,
        }
    }

    /// The lead and the rest of the bar drawn, for the behaviour tests.
    pub fn bar_words(&self) -> Option<(String, String)> {
        self.notice_words().map(|(_, lead, rest)| (lead, rest))
    }

    /// The lead and the rest of the lock's bar, for the behaviour tests.
    pub fn locked_words(&self) -> Option<(String, String)> {
        self.locked().map(|locked| (locked.lead, locked.rest))
    }

    /// The text shown, for the behaviour tests.
    pub fn text(&self, cx: &App) -> Option<String> {
        self.editor.as_ref().map(|editor| editor.read(cx).value().to_string())
    }
}

//! "Pick in Tree" of Settings: the tree shows every entry, and a click on a row hides or shows it.

use contract::settings::SettingsLevel;
use file_tree::{Hidden, HideRules, Rule};

use super::hidden::slashed;
use super::row::icon_x;
use super::*;
use crate::hidden_files::MadeIn;
use crate::settings_page;

pub(super) struct Picking {
    level: SettingsLevel,
    /// The eye of the header and "Show everything" as they were before.
    eye: bool,
    everything: bool,
}

impl TreeView {
    pub(crate) fn picks(&self) -> Option<SettingsLevel> {
        self.picking.as_ref().map(|picking| picking.level)
    }

    /// The tree becomes the picker of `level` until `end_pick`.
    pub(crate) fn start_pick(&mut self, level: SettingsLevel, window: &mut Window, cx: &mut Context<Self>) {
        if self.creating.is_some() {
            self.cancel_create(window, cx);
        }
        self.menu = None;
        self.revealing = None;
        self.marked.clear();
        self.hidden.update(cx, |hidden, cx| hidden.dismiss(cx));
        let everything = self.hidden.read(cx).rules().show_everything();
        // Asked for again from a Settings opened meanwhile: only the side may be another one.
        let (eye, everything) =
            self.picking.as_ref().map_or((self.tree.shows_hidden(), everything), |now| (now.eye, now.everything));
        self.picking = Some(Picking { level, eye, everything });
        self.follow_hidden(cx);
        if !self.tree.shows_hidden() {
            self.toggle_hidden(cx);
        }
        window.focus(&self.focus, cx);
    }

    /// Done: the tree is as it was, and Settings comes back to its page and side.
    pub(crate) fn end_pick(&mut self, cx: &mut Context<Self>) {
        let Some(Picking { level, eye, everything }) = self.picking.take() else { return };
        self.tree.set_hide_rules(self.acting_rules(cx));
        let now = self.tree.hide_rules().show_everything();
        let eye = if now == everything { eye } else { now };
        if eye == self.tree.shows_hidden() {
            self.build_rows(cx);
        } else {
            self.toggle_hidden(cx);
        }
        self.ports.settings.open(settings_page::KIND.id, level, cx);
        cx.notify();
    }

    /// What hides the rows now: a pick for every project shows the global list alone, for a click changes that one.
    pub(super) fn acting_rules(&self, cx: &App) -> HideRules {
        let rules = self.hidden.read(cx).rules();
        if self.picks() == Some(SettingsLevel::Global) { rules.global_alone() } else { rules.clone() }
    }

    /// Why a click cannot hide or show the row.
    pub(super) fn pick_off(&self, row: &Row) -> Option<&'static str> {
        let level = self.picks()?;
        let rule = || match level {
            SettingsLevel::Global => row.path.file_name().and_then(|name| name.to_str()).and_then(Rule::of_name),
            SettingsLevel::Project => Rule::of_path(&row.path),
        };
        match () {
            () if row.hidden == Hidden::Inside => Some("Inside a hidden folder."),
            () if rule().is_none() => Some("Its name cannot be in a list."),
            () => None,
        }
    }

    pub(super) fn pick_off_words(&self, row: &Row) -> Option<String> {
        self.pick_off(row).map(str::to_owned)
    }

    /// Left of its icon a folder opens and closes. Of a double click the first alone acts, or the second would undo it.
    pub(super) fn pick_click(&mut self, index: usize, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(index) else { return };
        let (path, is_folder) = (row.path.clone(), row.kind.is_folder() && row.message.is_none());
        let left = self.scroll.0.borrow().base_handle.bounds().left() + px(theme::SIDEBAR_CONTENT_INSET);
        let opens = is_folder && event.position().x < left + px(icon_x(row.depth));
        window.focus(&self.focus, cx);
        self.tree.select(&path);
        let request = if opens { self.tree.toggle(&path) } else { None };
        self.changed(request, cx);
        if !opens && event.click_count() == 1 {
            self.pick(cx);
        }
    }

    /// The keys that a picker has for itself.
    pub(super) fn pick_key(&mut self, key: &str, window: &Window, cx: &mut Context<Self>) -> bool {
        match key {
            "escape" => self.end_pick(cx),
            "enter" | "space" if self.focus.is_focused(window) => self.pick(cx),
            // Of a button in the line with Undo, which acts when the key goes up.
            "enter" | "space" => return true,
            _ => return false,
        }
        cx.stop_propagation();
        true
    }

    /// Hides the selected row, or shows it again.
    fn pick(&mut self, cx: &mut Context<Self>) {
        let Some(level) = self.picks() else { return };
        let Some(row) = self.rows.iter().find(|row| row.selected && row.message.is_none()) else { return };
        if self.pick_off(row).is_some() {
            return;
        }
        let path = row.path.clone();
        let shows = self.tree.hides(&path);
        if level == SettingsLevel::Project {
            if self.hidden.read(cx).project_off().is_none() {
                self.put_on_list(&[path], shows, cx);
            }
            return;
        }
        let Some(list) = self.tree.hide_rules().everywhere(&path, self.is_system_hidden(&path), shows) else { return };
        let done = if shows { "shown" } else { "hidden" };
        let name = path.file_name().map(|name| slashed(Path::new(name))).unwrap_or_default();
        let text = format!("“{name}” is {done} in every project.");
        self.hidden.update(cx, |hidden, cx| hidden.change(MadeIn::Tree, level, list, text, cx));
    }
}

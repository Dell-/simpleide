//! The page as the Settings window knows it.

use contract::settings::{BottomLine, PageGroup, PageLine, PageState, SettingsLevel, SettingsPage};
use gpui_kit::*;
use workbench::shortcuts::{Level, System};

use super::super::{is_compact_size, is_narrow_size};
use super::{Page, search, side, view};
use crate::shortcuts::Shortcuts;

const BOXES: &str = "Keys in a box can be changed.";
const RECORDING: &str = "Esc stops the recording.";

/// What macOS's signs mean.
const SIGNS: [&str; 7] = ["⌘ Command", "⌥ Option", "⌃ Control", "⇧ Shift", "⌫ Delete", "⌦ Forward Delete", "⏎ Return"];

pub(in super::super) struct ShortcutsPage(pub(in super::super) Entity<Page>);

impl SettingsPage for ShortcutsPage {
    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn state_changed(&self, state: &PageState, window: &mut Window, cx: &mut App) {
        let level = level(state.level);
        self.0.update(cx, |page, cx| page.show_side(level, window, cx));
    }

    fn line(&self, state: &PageState, cx: &App) -> PageLine {
        side::grey_line(Shortcuts::of(cx).read(cx), level(state.level), state.refused, is_compact_size(state.size))
    }

    fn bottom_line(&self, state: &PageState, cx: &App) -> BottomLine {
        let page = self.0.read(cx);
        if let Some(said) = &page.said {
            return BottomLine::Said {
                text: said.text.clone().into(),
                failed: said.failed,
                undo: page.offers_undo(cx),
            };
        }
        if page.is_waiting() && is_narrow_size(state.size) {
            return BottomLine::Hint(vec![RECORDING.into()]);
        }
        let signs = if page.system() == System::Macos && !is_compact_size(state.size) { &SIGNS[..] } else { &[] };
        BottomLine::Hint(std::iter::once(BOXES).chain(signs.iter().copied()).map(Into::into).collect())
    }

    fn undo(&self, window: &mut Window, cx: &mut App) {
        self.0.update(cx, |page, cx| page.undo(window, cx));
    }

    fn controls(&self, _state: &PageState, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        Some(self.0.update(cx, |page, cx| view::controls(page, window, cx).into_any_element()))
    }

    fn heads(&self, _state: &PageState, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        Some(self.0.update(cx, |page, cx| view::heads(page, window, cx).into_any_element()))
    }

    fn search(&self, text: &str, cx: &mut App) {
        self.0.update(cx, |page, cx| {
            page.typed = text.to_owned();
            page.search_changed(cx);
        });
    }

    fn matches(&self, cx: &App) -> bool {
        let page = self.0.read(cx);
        !page.searching() || !search::found(&page.model, &page.typed).is_empty()
    }

    fn groups(&self, cx: &App) -> Vec<PageGroup> {
        let page = self.0.read(cx);
        let sections = page.shown.iter().map(|(group, _)| page.model.groups[*group].section);
        sections.map(|section| PageGroup { id: section.id, name: section.name.into() }).collect()
    }

    fn group_in_sight(&self, cx: &App) -> Option<usize> {
        self.0.read(cx).chosen()
    }

    fn go_to(&self, group: Option<usize>, cx: &mut App) {
        self.0.update(cx, |page, cx| match group {
            Some(group) => page.go_to(group, cx),
            None => page.show_top(cx),
        });
    }

    fn escape(&self, window: &mut Window, cx: &mut App) -> bool {
        self.0.update(cx, |page, cx| page.close_row(window, cx))
    }

    fn is_asking(&self, cx: &App) -> bool {
        self.0.read(cx).is_asking()
    }
}

fn level(level: SettingsLevel) -> Level {
    match level {
        SettingsLevel::Global => Level::Global,
        SettingsLevel::Project => Level::Project,
    }
}

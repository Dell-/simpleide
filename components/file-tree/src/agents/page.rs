//! The page "Agents" of Settings: each agent of the table with the program that starts it.

mod open_row;
mod places;
mod view;
mod words;

use std::path::Path;
use std::rc::Rc;

use contract::settings::{BottomLine, Levels, PageHost, PageLine, PageState, SettingsPage, SettingsPageKind};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::*;
use terminal::lookup::is_typable;
use workbench::display_path;

use super::{Agents, KNOWN, Known, Row, Shell};
use crate::page_look::NARROW;
use view::NARROW_PROGRAM_BELOW;

pub(crate) const KIND: SettingsPageKind = SettingsPageKind {
    id: "agents",
    title: "Agents",
    icon: Lucide::Bot,
    order: 50,
    levels: Levels::Global,
    make,
};

fn make(host: &PageHost, window: &mut Window, cx: &mut App) -> Rc<dyn SettingsPage> {
    let agents = crate::agents(&host.parts, &host.ports, cx);
    Rc::new(AgentsPage(cx.new(|cx| Page::new(agents, window, cx))))
}

struct Page {
    agents: Entity<Agents>,
    /// The text of the search in lower case.
    typed: String,
    /// The one Tab stop of the rows.
    rows_focus: FocusHandle,
    /// The keyboard's row, by id: a search moves the places. While it is not shown, the first one stands for it.
    at: &'static str,
    hovered: Option<&'static str>,
    open: Option<open_row::Open>,
    /// How many texts the open rows' fields have had.
    versions: u64,
    /// Of the arrows of all rows; no Tab stop, the rows are one.
    arrow_focus: FocusHandle,
    said: Option<open_row::Said>,
    scroll: ScrollHandle,
}

impl Page {
    fn new(agents: Entity<Agents>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();
        let rows_focus = cx.focus_handle().tab_stop(true);
        // A click leaves the page where it is; the keyboard's arrival brings its row into sight.
        cx.on_focus(&rows_focus, window, |_, window, cx| {
            if theme::keyboard_input(cx) {
                // Heard while the window is drawn, where GPUI asks for no new frame.
                cx.defer_in(window, |page, _, cx| {
                    page.reveal_row(cx);
                    cx.notify();
                });
            }
        })
        .detach();
        Self {
            agents,
            typed: String::new(),
            rows_focus,
            at: KNOWN[0].id,
            hovered: None,
            open: None,
            versions: 0,
            arrow_focus: cx.focus_handle(),
            said: None,
            scroll: ScrollHandle::new(),
        }
    }

    fn found<'a>(&self, cx: &'a App) -> Vec<(&'static Known, &'a Row)> {
        let agents = self.agents.read(cx);
        let home = agents.home();
        let rows = KNOWN.iter().zip(agents.rows());
        // The open row stays when a look changes what the search matched.
        let is_open = |id| self.open.as_ref().is_some_and(|open| open.id() == id);
        rows.filter(|(known, row)| is_open(known.id) || is_searched_for(&self.typed, known, row, home.as_deref())).collect()
    }

    fn search(&mut self, text: &str, cx: &mut Context<Self>) {
        let typed = text.trim().to_lowercase();
        if typed == self.typed {
            return;
        }
        self.typed = typed;
        // A search that hides the open row closes it, as on Keyboard Shortcuts.
        if let Some(id) = self.open.as_ref().map(open_row::Open::id) {
            let home = self.agents.read(cx).home();
            if !is_searched_for(&self.typed, open_row::known(id), self.row(id, cx), home.as_deref()) {
                self.open = None;
            }
        }
        cx.notify();
    }

    /// The keyboard's place among the shown rows.
    fn place(&self, found: &[(&'static Known, &Row)]) -> usize {
        found.iter().position(|(known, _)| known.id == self.at).unwrap_or(0)
    }

    fn reveal_row(&self, cx: &App) {
        self.scroll.scroll_to_item(self.place(&self.found(cx)));
    }

    fn rows_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The open row's field and buttons have their own keys.
        if !self.rows_focus.is_focused(window) || event.keystroke.modifiers.modified() {
            return;
        }
        let found = self.found(cx);
        let Some(last) = found.len().checked_sub(1) else { return };
        let ids: Vec<_> = found.iter().map(|(known, _)| known.id).collect();
        let at = self.place(&found);
        let in_a_view = || {
            let row = self.scroll.bounds_for_item(at)?.size.height;
            Some((self.scroll.bounds().size.height / row) as usize)
        };
        let page = || in_a_view().unwrap_or(1).max(1);
        let to = match event.keystroke.key.as_str() {
            "up" => at.saturating_sub(1),
            "down" => (at + 1).min(last),
            "home" => 0,
            "end" => last,
            "pageup" => at.saturating_sub(page()),
            "pagedown" => (at + page()).min(last),
            "enter" | "space" => at,
            _ => return,
        };
        window.prevent_default();
        cx.stop_propagation();
        // A key taken here reaches no observer of keystrokes: without this the outline stays off after a click.
        theme::note_input(true, window, cx);
        self.at = ids[to];
        self.scroll.scroll_to_item(to);
        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
            self.open(ids[to], window, cx);
        }
        cx.notify();
    }
}

fn programs(known: &Known) -> Vec<&'static str> {
    known.programs.iter().map(|program| program.name).collect()
}

fn is_searched_for(typed: &str, known: &Known, row: &Row, home: Option<&Path>) -> bool {
    let path = drawn_path(row, home).unwrap_or_default();
    // A pasted path has the home folder written out.
    let whole = match row {
        Row::NotFound => Default::default(),
        Row::Found(found) => found.file.to_string_lossy(),
        Row::Given { file, .. } => file.to_string_lossy(),
        Row::GivenUnusable { text, .. } => text.into(),
    };
    // The page's name is among them, so that "agent" shows all.
    let mut shown = [KIND.title, known.name, &path, &whole].into_iter().chain(programs(known));
    shown.any(|text| text.to_lowercase().contains(typed))
}

/// What the row's box shows of a path; the search looks in the same text.
fn drawn_path(row: &Row, home: Option<&Path>) -> Option<String> {
    match row {
        Row::NotFound => None,
        Row::Found(found) => Some(display_path(&found.file, home)),
        Row::Given { file, .. } => Some(display_path(file, home)),
        // As the user wrote it, but a character no terminal takes is not drawn either.
        Row::GivenUnusable { text, .. } => {
            let drawable = |c: char| if is_typable(c.encode_utf8(&mut [0; 4])) { c } else { char::REPLACEMENT_CHARACTER };
            let text: String = text.chars().map(drawable).collect();
            Some(display_path(Path::new(&text), home))
        }
    }
}

struct AgentsPage(Entity<Page>);

impl SettingsPage for AgentsPage {
    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn shown(&self, window: &mut Window, cx: &mut App) {
        let agents = self.0.read(cx).agents.clone();
        agents.update(cx, |agents, cx| {
            agents.look(cx);
            agents.ask_shell(cx);
            agents.look_when_active(window, cx);
        });
    }

    fn line(&self, state: &PageState, cx: &App) -> PageLine {
        let agents = self.0.read(cx).agents.read(cx);
        if let Some((file, reason)) = agents.cannot_read() {
            let file = display_path(&file, agents.home().as_deref());
            return PageLine::CannotRead(words::cannot_read(&file, &reason).into());
        }
        let narrow = state.size.width < NARROW_PROGRAM_BELOW;
        PageLine::Usual(if narrow { words::SHORT_LINE } else { words::LINE }.into())
    }

    fn bottom_line(&self, state: &PageState, cx: &App) -> BottomLine {
        let page = self.0.read(cx);
        if let Some(said) = &page.said {
            return BottomLine::Said { text: said.text.clone(), failed: said.failed, undo: said.undo.is_some() };
        }
        let agents = page.agents.read(cx);
        if agents.shell() == Shell::NoAnswer {
            let said = if agents.has_earlier_answer() { words::NO_ANSWER_KEPT } else { words::NO_ANSWER };
            return BottomLine::Said { text: said.into(), failed: true, undo: false };
        }
        let sentences: &[&str] =
            if state.size.width < NARROW { &[words::HINT] } else { &[words::CHANGEABLE, words::LOOKED_AGAIN] };
        BottomLine::Hint(sentences.iter().map(|sentence| (*sentence).into()).collect())
    }

    fn undo(&self, window: &mut Window, cx: &mut App) {
        self.0.update(cx, |page, cx| page.undo(window, cx));
    }

    fn escape(&self, window: &mut Window, cx: &mut App) -> bool {
        self.0.update(cx, |page, cx| page.close(window, cx))
    }

    fn controls(&self, _state: &PageState, window: &mut Window, _cx: &mut App) -> Option<AnyElement> {
        Some(view::heads(window))
    }

    fn search(&self, text: &str, cx: &mut App) {
        self.0.update(cx, |page, cx| page.search(text, cx));
    }

    fn matches(&self, cx: &App) -> bool {
        !self.0.read(cx).found(cx).is_empty()
    }

    fn go_to(&self, _group: Option<usize>, cx: &mut App) {
        self.0.read(cx).scroll.set_offset(Point::default());
    }
}

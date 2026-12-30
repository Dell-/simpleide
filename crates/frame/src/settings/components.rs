//! The page Components: a row per part of the build with its name and what it says, the details of the open one and
//! the search.

mod details;
mod question;

use component_set::RowState;
use contract::settings::{BottomLine, PageLine, PageState, SettingsPage};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use update::Version;
use workbench::display_path;

use super::controls::{consume_key, unmodified};
use super::{a_page_from, changed_bar, is_low, page_pad, scrolled};
use crate::saved_choices::{SavedChoices, Trouble};
use crate::window::own_restart::{Asks, OwnRestart};
use crate::registry::{Launch, PartRow};

pub(super) const ID: &str = "components";
pub(super) const TITLE: &str = "Components";

const NOTHING: &str = "No setting matches the search.";

const ALWAYS_ON: &str = "The window itself and Settings are always on.";

const GREY_LINE: &str = "A switch is saved at once and acts after a restart. The window itself and Settings are always on.";

const AT_REST: &str = "A switch acts after a restart.";

struct Page {
    /// In name order.
    rows: Vec<PartRow>,
    /// The text of the search in lower case.
    typed: String,
    /// The id of the row whose details are shown.
    open: Option<&'static str>,
    /// The keyboard's row, by id: a search moves the places. While it is not shown, the first one stands for it.
    at: &'static str,
    /// The one Tab stop of the rows.
    rows_focus: FocusHandle,
    scroll: ScrollHandle,
    saved: Entity<SavedChoices>,
    _saved: Subscription,
    own_restart: Entity<OwnRestart>,
    _own_restart: [Subscription; 2],
    question: Option<(WeakEntity<super::question::Question>, question::Asked)>,
}

fn rows_of(saved: &Entity<SavedChoices>, cx: &App) -> Vec<PartRow> {
    let mut rows = cx.global::<Launch>().rows(&saved.read(cx).asked());
    rows.sort_by_key(|row| row.name);
    rows
}

pub(super) fn page(own_restart: Entity<OwnRestart>, window: &mut Window, cx: &mut App) -> ComponentsPage {
    let saved = SavedChoices::shared(cx);
    ComponentsPage(cx.new(|cx| Page {
        rows: rows_of(&saved, cx),
        typed: String::new(),
        open: None,
        at: "",
        rows_focus: cx.focus_handle().tab_stop(true),
        scroll: ScrollHandle::new(),
        _saved: cx.observe(&saved, |page: &mut Page, saved, cx| {
            page.rows = rows_of(&saved, cx);
            cx.notify();
        }),
        saved,
        _own_restart: [
            cx.observe(&own_restart, |_, _, cx| cx.notify()),
            cx.subscribe_in(&own_restart, window, |page: &mut Page, _, _: &Asks, window, cx| {
                page.ask_restart(window, cx);
            }),
        ],
        own_restart,
        question: None,
    }))
}

/// Whether the row's switch can be turned: a part that cannot run stays as the user has it.
fn can_turn(row: &PartRow) -> bool {
    !matches!(row.state, RowState::CannotRun(_))
}

/// "A", "A and B", "A, B and C".
fn listed(names: &[&str]) -> String {
    match names {
        [first @ .., last] if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        _ => names.concat(),
    }
}

fn also_starts(newer: Version) -> String {
    format!("Restart also starts {newer}, which is installed.")
}

impl Page {
    fn name_of<'a>(&'a self, id: &'a str) -> &'a str {
        self.rows.iter().find(|row| row.id == id).map_or(id, |row| row.name)
    }

    /// The words of a row's state; none for a plain "On".
    fn status(&self, row: &PartRow) -> Option<String> {
        Some(match &row.state {
            RowState::On => return None,
            RowState::OffByUser => "Off".to_owned(),
            RowState::CannotRun(_) if row.not_built => "Cannot run on this system".to_owned(),
            RowState::CannotRun(cannot) => format!("Cannot run: {}", cannot.reason),
            RowState::OffBecause(cause) => format!("Off because {} is off", self.name_of(cause)),
            RowState::OffConflict(member) => format!("Off because it conflicts with {}", self.name_of(member)),
            RowState::SwitchedOff | RowState::GoesOffWith(_) | RowState::GoesOffForMember(_) => {
                "On now, off after restart".to_owned()
            }
            RowState::SwitchedOn => "Off now, on after restart".to_owned(),
        })
    }

    fn is_open(&self, row: &PartRow) -> bool {
        self.open == Some(row.id)
    }

    /// The line under the name: the first that applies. An open row's details list what it adds and needs.
    fn line(&self, row: &PartRow) -> String {
        if let Some(status) = self.status(row) {
            return status;
        }
        if self.is_open(row) {
            return "On".to_owned();
        }
        match (row.needed_by.as_slice(), row.needs.as_slice()) {
            ([one], _) => format!("{one} needs it"),
            ([_, ..], _) => format!("{} need it", listed(&row.needed_by)),
            ([], [_, ..]) => format!("Needs {}", listed(&row.needs)),
            ([], []) => row.adds.first().map_or("On", |added| added.what).to_owned(),
        }
    }

    /// Whatever is open: the name, the status or the details hold the text.
    fn holds_the_text(&self, row: &PartRow) -> bool {
        let status = self.status(row);
        let details = details::blocks(row).into_iter().flat_map(|block| block.lines);
        let mut texts = [row.name.to_owned()].into_iter().chain(status).chain(details);
        texts.any(|text| text.to_lowercase().contains(&self.typed))
    }

    fn found(&self) -> impl Iterator<Item = &PartRow> {
        self.rows.iter().filter(|row| self.holds_the_text(row))
    }

    fn search(&mut self, text: &str, cx: &mut Context<Self>) {
        let typed = text.trim().to_lowercase();
        if typed == self.typed {
            return;
        }
        self.typed = typed;
        // A search that hides the open row closes it, as on Keyboard Shortcuts.
        if let Some(id) = self.open
            && !self.found().any(|row| row.id == id)
        {
            self.open = None;
        }
        cx.notify();
    }

    /// The keyboard's place among the shown rows.
    fn place(&self) -> usize {
        self.found().position(|row| row.id == self.at).unwrap_or(0)
    }

    fn toggle(&mut self, id: &'static str, cx: &mut Context<Self>) {
        self.at = id;
        self.open = (self.open != Some(id)).then_some(id);
        self.scroll.scroll_to_item(self.place());
        cx.notify();
    }

    /// How many rows wait for a restart, while one is offered or under way.
    fn waiting(&self, cx: &App) -> Option<usize> {
        // What the next launch does with a file it cannot read, the rows do not say.
        if matches!(self.saved.read(cx).trouble, Some(Trouble::NotRead(_))) {
            return None;
        }
        let waiting = self.rows.iter().filter(|row| row.differs).count();
        (waiting > 0 || self.own_restart.read(cx).is_restarting()).then_some(waiting)
    }

    fn offer_line(&self, waiting: usize, cx: &App) -> String {
        let mut line = match waiting {
            1 => "1 change waits for a restart.".to_owned(),
            _ => format!("{waiting} changes wait for a restart."),
        };
        if let Some(newer) = self.own_restart.read(cx).newer() {
            line = format!("{line} {}", also_starts(newer));
        }
        line
    }

    fn turn(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.own_restart.read(cx).is_restarting() {
            return;
        }
        let Some(id) = self.rows.iter().find(|row| row.id == id && can_turn(row)).map(|row| row.id) else { return };
        self.own_restart.update(cx, |own, cx| own.dismiss(cx));
        let on = self.saved.read(cx).asked().is_off(id);
        if on || !self.ask_switch_off(id, window, cx) {
            self.saved.update(cx, |saved, cx| saved.set(id, on, cx));
        }
    }

    /// What the bottom line says instead of its usual sentence.
    fn trouble(&self, cx: &App) -> Option<String> {
        let home = cx.global::<Launch>().user_home();
        let shown = |path| display_path(path, home.as_deref());
        Some(match self.saved.read(cx).trouble.as_ref()? {
            Trouble::NotSaved(error) => format!("Cannot save {}: {}.", shown(&error.path), error.reason),
            Trouble::NoFolder(reason) => format!("Cannot save the component settings: {reason}."),
            Trouble::NotRead(error) => format!("Cannot read {}: {}.", shown(&error.path), error.reason),
            Trouble::SetAside { kept } => {
                let kept = kept.file_name().unwrap_or_default().to_string_lossy();
                format!("All other switches are on again. The old file is kept as {kept}.")
            }
        })
    }

    fn close(&mut self, cx: &mut Context<Self>) -> bool {
        let was = self.open.take().is_some();
        if was {
            cx.notify();
        }
        was
    }

    fn rows_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<_> = self.found().map(|row| row.id).collect();
        let Some(last) = ids.len().checked_sub(1) else { return };
        let at = self.place();
        let to = match unmodified(event) {
            Some("up") => at.saturating_sub(1),
            Some("down") => (at + 1).min(last),
            Some("home") => 0,
            Some("end") => last,
            Some("pageup") => a_page_from(&self.scroll, |row| row, at, (0..at).rev()),
            Some("pagedown") => a_page_from(&self.scroll, |row| row, at, at + 1..ids.len()),
            Some("enter" | "space") if event.is_held => return consume_key(window, cx),
            Some("enter") => return {
                consume_key(window, cx);
                self.toggle(ids[at], cx);
            },
            Some("space") => return {
                consume_key(window, cx);
                self.turn(ids[at], window, cx);
            },
            _ => return,
        };
        consume_key(window, cx);
        self.at = ids[to];
        // The sentence under the last row of a low window comes with that row.
        self.scroll.scroll_to_item(if to == last && is_low(window) { ids.len() } else { to });
        cx.notify();
    }

    /// The lines of `test_support::component_lines`.
    #[cfg(feature = "test-support")]
    fn lines(&self, window: &Window) -> Vec<String> {
        let mut lines = Vec::new();
        for row in self.found() {
            lines.push(format!("{} | {}", row.name, self.line(row)));
            if !self.is_open(row) {
                continue;
            }
            for block in details::blocks(row) {
                lines.extend(block.heading.map(|heading| format!("  {heading}")));
                lines.extend(block.lines.into_iter().map(|line| format!("  {line}")));
            }
        }
        if lines.is_empty() {
            lines.push(NOTHING.to_owned());
        }
        if is_low(window) {
            lines.push(ALWAYS_ON.to_owned());
        }
        lines
    }

    /// The lines of `test_support::component_switches`.
    #[cfg(feature = "test-support")]
    fn switches(&self) -> Vec<String> {
        let drawn = |row: &PartRow| {
            let switch = match () {
                () if !can_turn(row) => "disabled",
                () if row.switched_on => "on",
                () => "off",
            };
            let changed = if row.differs { " changed" } else { "" };
            format!("{} {switch}{changed}", row.name)
        };
        self.found().map(drawn).collect()
    }

    /// The name of `test_support::settings_focus`.
    #[cfg(feature = "test-support")]
    fn focus_name(&self, window: &Window, cx: &App) -> Option<String> {
        if let Some(name) = self.question_focus(window, cx) {
            return Some(name);
        }
        let row = self.rows_focus.is_focused(window).then(|| self.found().nth(self.place()))?;
        row.map(|row| row.name.to_owned())
    }

    fn row(&self, row: &PartRow, is_first: bool, is_outlined: bool, cx: &mut Context<Self>) -> AnyElement {
        let id = row.id;
        let line = self.line(row);
        let is_open = self.is_open(row);
        let is_off = row.state != RowState::On;
        let name = div().truncate().when(is_off, |name| name.text_color(rgb(theme::FG_MUTED))).child(row.name);
        let chevron = if is_open { Lucide::ChevronDown } else { Lucide::ChevronRight };
        let said_colour = if row.differs { theme::FG } else { theme::FG_MUTED };
        let said = div().text_color(rgb(said_colour)).when(!is_open, |said| said.truncate()).child(line.clone());
        let text = v_flex().flex_1().min_w_0().child(name).child(said);
        h_flex()
            .id(SharedString::from(format!("components-row-{id}")))
            .role(Role::ListItem)
            .aria_label(format!("{}, {line}", row.name))
            .aria_expanded(is_open)
            .relative()
            .min_h(px(49.))
            .flex_none()
            .items_start()
            .gap(px(8.))
            .py(px(5.))
            .border_t_1()
            // The page's own line stands there, and stays when the rows scroll.
            .border_color(if is_first { transparent_black() } else { rgb(theme::BORDER).into() })
            .when(is_open, |row| {
                let framed = row.mx(px(-10.)).px(px(9.)).rounded(px(5.)).border_1();
                framed.border_color(rgb(theme::ACCENT)).bg(rgb(theme::LIST_HOVER))
            })
            .when(!is_open, |row| row.hover(|style| style.bg(rgb(theme::LIST_HOVER))))
            .child(div().flex_none().pt(px(3.)).child(Icon::new(chevron).size(px(14.))))
            .child(text.when(is_open, |text| text.child(details::draw(row))))
            .child(self.switch(row, cx))
            .when(row.differs, |drawn| drawn.child(changed_bar()))
            .when(is_outlined, |row| {
                let outline = theme::focus_outline("components-row-focus");
                row.child(div().absolute().top_0().bottom_0().left(px(-6.)).right(px(-6.)).child(outline))
            })
            .on_click(cx.listener(move |page, _, _, cx| page.toggle(id, cx)))
            .test_support()
            .into_any_element()
    }
}

impl Page {
    /// The kit's switch in its target of 44 x 28; a click on either stays off the row.
    fn switch(&self, row: &PartRow, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = row.id;
        let turn = cx.listener(move |page: &mut Page, _: &ClickEvent, window, cx| {
            cx.stop_propagation();
            page.turn(id, window, cx);
        });
        let page = cx.weak_entity();
        let switch = Switch::new(SharedString::from(format!("components-switch-{id}")))
            .checked(row.switched_on)
            .disabled(!can_turn(row) || self.own_restart.read(cx).is_restarting())
            // The rows are one Tab stop: Space turns the switch.
            .tab_stop(false)
            .accessibility_label(row.name)
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                _ = page.update(cx, |page, cx| page.turn(id, window, cx));
            });
        div()
            .id(SharedString::from(format!("components-target-{id}")))
            .w(px(44.))
            .h(px(28.))
            .flex_none()
            .flex()
            .items_center()
            .justify_end()
            // The keyboard's place stays where it was.
            .capture_any_mouse_down(|_, window, _| window.prevent_default())
            .on_click(turn)
            .child(switch)
    }
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let outlined = theme::focus_visible(&self.rows_focus, window, cx).then(|| self.place());
        let mut rows: Vec<_> =
            self.found().enumerate().map(|(at, row)| self.row(row, at == 0, outlined == Some(at), cx)).collect();
        let muted = || div().text_color(rgb(theme::FG_MUTED));
        if rows.is_empty() {
            rows.push(muted().pt(px(60.)).flex().justify_center().child(NOTHING).into_any_element());
        }
        if is_low(window) {
            let always = muted().flex_none().pt(px(7.)).border_t_1().border_color(rgb(theme::BORDER));
            rows.push(always.id("components-always-on").child(ALWAYS_ON).test_support().into_any_element());
        }
        let rows = div()
            .id("components-rows")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(page_pad(window))
            .pb(px(16.))
            .children(rows)
            .test_support();
        div()
            .size_full()
            .border_t_1()
            .border_color(rgb(theme::BORDER))
            .track_focus(&self.rows_focus)
            .on_key_down(cx.listener(Self::rows_key))
            .child(scrolled(&self.scroll, rows))
    }
}

#[derive(Clone)]
pub(super) struct ComponentsPage(Entity<Page>);

impl ComponentsPage {
    /// `None`: the bottom line has no restart button. `Some(true)`: the restart is under way.
    pub(super) fn offer(&self, cx: &App) -> Option<bool> {
        let page = self.0.read(cx);
        page.waiting(cx).map(|_| page.own_restart.read(cx).is_restarting())
    }

    pub(super) fn restart(&self, window: &mut Window, cx: &mut App) {
        let own_restart = self.0.read(cx).own_restart.clone();
        own_restart.update(cx, |own, cx| own.restart(None, false, window, cx));
    }
}

#[cfg(feature = "test-support")]
impl ComponentsPage {
    /// The lines of `test_support::component_lines`.
    pub(super) fn lines(&self, window: &Window, cx: &App) -> Vec<String> {
        self.0.read(cx).lines(window)
    }

    pub(super) fn question_lines(&self, cx: &App) -> Option<Vec<String>> {
        self.0.read(cx).question_lines(cx)
    }

    pub(super) fn switches(&self, cx: &App) -> Vec<String> {
        self.0.read(cx).switches()
    }

    pub(super) fn focus_name(&self, window: &Window, cx: &App) -> Option<String> {
        self.0.read(cx).focus_name(window, cx)
    }
}

impl SettingsPage for ComponentsPage {
    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn shown(&self, _window: &mut Window, cx: &mut App) {
        let saved = self.0.read(cx).saved.clone();
        saved.update(cx, |saved, cx| saved.read_again(cx));
        let own_restart = self.0.read(cx).own_restart.clone();
        own_restart.update(cx, |own, cx| own.look_for_newer(cx));
    }

    fn line(&self, _state: &PageState, _cx: &App) -> PageLine {
        PageLine::Usual(GREY_LINE.into())
    }

    fn bottom_line(&self, _state: &PageState, cx: &App) -> BottomLine {
        let page = self.0.read(cx);
        let failure = page.own_restart.read(cx).failure().map(str::to_owned);
        if let Some(text) = failure.or_else(|| page.trouble(cx)) {
            return BottomLine::Said { text: text.into(), failed: true, undo: false };
        }
        let text = page.waiting(cx).map_or_else(|| AT_REST.to_owned(), |waiting| page.offer_line(waiting, cx));
        BottomLine::Hint(vec![text.into()])
    }

    fn escape(&self, _window: &mut Window, cx: &mut App) -> bool {
        self.0.update(cx, |page, cx| page.close(cx))
    }

    fn is_asking(&self, cx: &App) -> bool {
        self.0.read(cx).open_question().is_some()
    }

    fn controls(&self, _state: &PageState, _window: &mut Window, _cx: &mut App) -> Option<AnyElement> {
        Some(div().font_weight(FontWeight::SEMIBOLD).child(TITLE).into_any_element())
    }

    fn search(&self, text: &str, cx: &mut App) {
        self.0.update(cx, |page, cx| page.search(text, cx));
    }

    fn matches(&self, cx: &App) -> bool {
        self.0.read(cx).found().next().is_some()
    }

    fn go_to(&self, _group: Option<usize>, cx: &mut App) {
        self.0.read(cx).scroll.set_offset(Point::default());
    }
}

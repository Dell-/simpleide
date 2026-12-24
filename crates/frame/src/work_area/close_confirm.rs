//! The tab's close question: every close of a tab the user makes goes to `ask_close`; a tab
//! with unsaved changes and a terminal that runs something (or cannot say) get the popover, any other tab closes.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, mpsc};
use std::task::{Context as TaskContext, Poll, Waker};
use std::time::{Duration, Instant};

use contract::{Saved, Unsaved};
use contract::points::Running;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::{Disableable as _, Icon, IconName, h_flex, v_flex};
use gpui_kit::*;
use layout::{ItemId, Panel};
use workbench::close_text::{self, Row};

use super::restart_confirm::{Ids, question_button, question_buttons, question_frame};
use super::saving::{SAVING_LIMIT, within};
use super::tab_strip::STRIP_HEIGHT;
use super::{WorkArea, WorkAreaEvent};

/// How long a check waits for the items' answers; no answer = `Unknown`.
const CLOSING_CHECK_LIMIT: Duration = Duration::from_millis(500);

/// A longer limit, for a test that acts while the check runs: that must not depend on the machine's speed.
#[cfg(feature = "test-support")]
pub struct ClosingCheckLimit(pub Duration);

#[cfg(feature = "test-support")]
impl Global for ClosingCheckLimit {}

fn closing_check_limit(_cx: &App) -> Duration {
    #[cfg(feature = "test-support")]
    if let Some(limit) = _cx.try_global::<ClosingCheckLimit>() {
        return limit.0;
    }
    CLOSING_CHECK_LIMIT
}

/// How often an open question reads again.
const RECHECK: Duration = Duration::from_secs(1);
const WIDTH: f32 = 340.;
/// Room kept below the popover's top edge: where it moves up to stay inside the window.
const HEIGHT: f32 = 140.;
/// The close slot's size and the gap under it.
const SLOT: f32 = 20.;
const GAP: f32 = 4.;
/// The popover stays this far inside the window's right edge.
const INSET: f32 = 8.;

/// One terminal of a check: its tab's label and what its probe answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosingRow {
    pub label: String,
    pub running: Running,
}

/// The tabs an item of a tab's menu closes, fixed when it was used, and the tab the menu was opened on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Closing {
    pub items: Vec<ItemId>,
    pub anchor: ItemId,
}

/// The rows as the words need them (the words know no contract).
pub(crate) fn words_of(rows: Vec<ClosingRow>) -> Vec<Row> {
    let words = |running: Running| match running {
        Running::Idle => close_text::Running::Idle,
        Running::Front(name) => close_text::Running::Front(name),
        Running::Background(name) => close_text::Running::Background(name),
        Running::Unknown => close_text::Running::Unknown,
    };
    rows.into_iter().map(|row| Row { label: row.label, running: words(row.running) }).collect()
}

/// The rows a thread hands to a task, a one-shot channel for the executor: the one place where an answer from a
/// thread wakes the executor (the only lock a thread shares is this slot's, held for one move).
#[derive(Clone, Default)]
struct Handoff(Arc<Mutex<Slot>>);

#[derive(Default)]
struct Slot {
    rows: Option<Vec<ClosingRow>>,
    waker: Option<Waker>,
}

impl Handoff {
    fn fill(&self, rows: Vec<ClosingRow>) {
        let mut state = self.0.lock().unwrap();
        state.rows = Some(rows);
        if let Some(waker) = state.waker.take() {
            waker.wake();
        }
    }
}

impl Future for Handoff {
    type Output = Vec<ClosingRow>;

    fn poll(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<Self::Output> {
        let mut state = self.0.lock().unwrap();
        match state.rows.take() {
            Some(rows) => Poll::Ready(rows),
            None => {
                state.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

/// A row's line with the program's name in the mono face; the line as is when no name was read.
pub(crate) fn row_text(line: &str, running: &close_text::Running, window: &Window) -> StyledText {
    let (close_text::Running::Front(Some(name)) | close_text::Running::Background(Some(name))) = running else {
        return StyledText::new(line.to_string());
    };
    let Some(rest) = line.strip_prefix(name.as_str()) else { return StyledText::new(line.to_string()) };
    let run = |len, font| TextRun { font, color: rgb(theme::FG).into(), ..window.text_style().to_run(len) };
    let runs = vec![run(name.len(), theme::mono_font(window)), run(rest.len(), window.text_style().font())];
    StyledText::new(line.to_string()).with_runs(runs)
}

pub(crate) fn icon_row(icon: IconName, tint: u32, lines: impl IntoElement) -> impl IntoElement {
    h_flex()
        .gap(px(8.))
        .items_start()
        .child(Icon::new(icon).w(px(16.)).h(px(16.)).mt(px(1.5)).flex_none().text_color(rgb(tint)))
        .child(div().flex_1().child(lines))
}

fn unsaved_content(
    question: &Question,
    words: close_text::UnsavedTab,
    settled: bool,
    saving: bool,
    ids: Ids,
    cx: &mut Context<WorkArea>,
) -> impl IntoElement + use<> {
    let detail = div().line_height(px(19.)).text_color(rgb(theme::FG_MUTED));
    let detail = if settled {
        detail.child(icon_row(IconName::CircleCheck, theme::FG_MUTED, words.detail))
    } else {
        detail.child(words.detail)
    };
    let buttons = h_flex()
        .justify_end()
        .gap(px(8.))
        .children(words.save.map(|save| {
            question_button(ids.accept, save.into(), &question.accept)
                .primary()
                .disabled(saving)
                .on_click(cx.listener(|this, _, _, cx| this.accept_close_question(cx)))
        }))
        .child(
            question_button("close-confirm-discard", words.discard.into(), &question.discard)
                .secondary()
                .disabled(saving)
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(item) = this.close_question.as_ref().map(|question| question.item) {
                        this.give_up(&[item], cx);
                    }
                    this.close_asked(cx);
                })),
        )
        .child(
            question_button(ids.cancel, words.cancel.into(), &question.cancel)
                .secondary()
                .disabled(saving)
                .on_click(cx.listener(|this, _, _, cx| this.cancel_close_question(cx))),
        );
    v_flex().gap(px(8.)).child(div().font_weight(FontWeight::SEMIBOLD).child(words.title)).child(detail).child(buttons)
}

/// Reads the rows again once a second for a question that stays open, and hands each answer to `reread`; the task ends
/// with the entity. Both close questions use it.
pub(crate) fn recheck<T: 'static>(
    cx: &mut Context<T>,
    check: impl Fn(&mut T, &mut Context<T>) -> Task<Vec<ClosingRow>> + 'static,
    reread: impl Fn(&mut T, Vec<ClosingRow>, &mut Context<T>) + 'static,
) -> Task<()> {
    cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor().timer(RECHECK).await;
            let Ok(rows) = this.update(cx, |this, cx| check(this, cx)) else { return };
            let rows = rows.await;
            let Ok(()) = this.update(cx, |this, cx| reread(this, rows, cx)) else { return };
        }
    })
}

/// What a tab's question is about.
enum About {
    Terminal(Row),
    /// `settled`: unsaved no more, the question stays.
    Unsaved { name: String, can_save: bool, deleted: bool, settled: bool, saving: bool },
}

/// The open question about one tab.
pub(super) struct Question {
    pub(super) item: ItemId,
    about: About,
    container: FocusHandle,
    accept: FocusHandle,
    discard: FocusHandle,
    cancel: FocusHandle,
    /// Losing the window's focus cancels.
    _deactivated: Subscription,
    /// Reads the row again once a second while the question is open.
    _recheck: Task<()>,
}

impl WorkArea {
    /// A close the user made (the x, the middle click): the tab's question when something would be lost, else the close.
    pub(crate) fn ask_close(&mut self, item: ItemId, window: &mut Window, cx: &mut Context<Self>) {
        if self.asks_close(item) {
            // A second click on the x of the asked tab is a cancel.
            return self.cancel_close_question(cx);
        }
        if self.close_question.is_some() || self.asking.is_some() {
            return;
        }
        if self.saves_itself(item, cx) {
            let save = within(SAVING_LIMIT, self.save(vec![item], cx), cx);
            self.asking = Some((item, cx.spawn_in(window, async move |this, cx| {
                let saved = save.await;
                let _ = this.update_in(cx, |this, window, cx| {
                    this.asking = None;
                    match saved {
                        Some(Saved::Done) => this.ask_close(item, window, cx),
                        // The tab stays; the item has said why, but not of a file that is gone.
                        Some(Saved::Refused) if !this.is_deleted(item, cx) => {}
                        _ => _ = this.ask_unsaved(item, window, cx),
                    }
                });
            })));
            return;
        }
        if self.ask_unsaved(item, window, cx) {
            return;
        }
        let check = self.check_closing(vec![item], cx);
        self.asking = Some((item, cx.spawn_in(window, async move |this, cx| {
            let rows = check.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.asking = None;
                match rows.into_iter().next() {
                    Some(row) if row.running != Running::Idle => {
                        this.open_question(item, About::Terminal(words_of(vec![row]).remove(0)), window, cx)
                    }
                    _ => cx.emit(WorkAreaEvent::Close(item)),
                }
            });
        })));
    }

    /// The question about the item's unsaved changes; false when it has none.
    fn ask_unsaved(&mut self, item: ItemId, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(file) = self.unsaved_among(&[item], cx).pop() else { return false };
        let Unsaved { name, deleted, can_save, .. } = file;
        self.open_question(item, About::Unsaved { name, can_save, deleted, settled: false, saving: false }, window, cx);
        true
    }

    /// One bounded check off the UI thread for these items, in the order given: an item without a probe makes no row,
    /// an answer later than `CLOSING_CHECK_LIMIT` is `Unknown`. Each probe runs on a thread of its own and one more
    /// thread waits for them against the wall clock, so a read that hangs costs the answer, never the window.
    pub(crate) fn check_closing(&self, items: Vec<ItemId>, cx: &mut Context<Self>) -> Task<Vec<ClosingRow>> {
        let asked: Vec<_> = items
            .iter()
            .filter_map(|item| {
                let tab = self.tabs.get(item)?;
                let probe = tab.item.busy_probe(cx)?;
                let (send, answer) = mpsc::channel();
                std::thread::spawn(move || {
                    let _ = send.send(probe());
                });
                Some((tab.item.tab(cx).label, answer))
            })
            .collect();
        if asked.is_empty() {
            return Task::ready(Vec::new());
        }
        let handoff = Handoff::default();
        let rows = handoff.clone();
        let limit = closing_check_limit(cx);
        std::thread::spawn(move || {
            let deadline = Instant::now() + limit;
            let rows = asked
                .into_iter()
                .map(|(label, answer)| {
                    let left = deadline.saturating_duration_since(Instant::now());
                    ClosingRow { label, running: answer.recv_timeout(left).unwrap_or(Running::Unknown) }
                })
                .collect();
            handoff.fill(rows);
        });
        cx.background_spawn(rows)
    }

    /// The items a window question reads, in tab order of the panels, hidden panels too.
    pub(crate) fn closing_items(&self) -> Vec<ItemId> {
        let panels = self.panels().into_iter().filter_map(|panel| self.layout.panel(panel));
        panels.flat_map(|panel| panel.items().iter().copied()).collect()
    }

    /// Those of `items` that are still tabs: one may have gone by itself.
    pub(crate) fn still_open(&self, items: &[ItemId]) -> Vec<ItemId> {
        items.iter().copied().filter(|item| self.tabs.contains_key(item)).collect()
    }

    /// Has `items` keep their unsaved changes for the next window of the folder.
    pub(crate) fn keep(&mut self, items: &[ItemId], cx: &mut App) -> Task<()> {
        let keeps: Vec<_> =
            items.iter().filter_map(|item| Some(self.tabs.get_mut(item)?.item.keep(cx))).collect();
        cx.spawn(async move |_| {
            for keep in keeps {
                keep.await;
            }
        })
    }

    /// Those of `items` whose unsaved changes, if any, nothing brings back.
    pub(crate) fn not_kept(&self, mut items: Vec<ItemId>, cx: &App) -> Vec<ItemId> {
        items.retain(|item| self.tabs.get(item).is_some_and(|tab| !tab.item.is_kept(cx)));
        items
    }

    /// The user leaves the unsaved changes of `items` behind.
    pub(crate) fn give_up(&mut self, items: &[ItemId], cx: &mut App) {
        for item in items {
            if let Some(tab) = self.tabs.get_mut(item) {
                tab.item.give_up(cx);
            }
        }
    }

    pub(crate) fn unsaved_among(&self, items: &[ItemId], cx: &App) -> Vec<Unsaved> {
        items.iter().filter_map(|item| self.tabs.get(item)?.item.unsaved(cx)).collect()
    }

    /// Saves those of `items` that have unsaved changes: the one save routine of every closing path. All of
    /// them are asked, so a refusal leaves the others saved.
    pub(crate) fn save(&mut self, items: Vec<ItemId>, cx: &mut App) -> Task<Saved> {
        let mut saves = Vec::new();
        for item in items {
            let Some(tab) = self.tabs.get_mut(&item) else { continue };
            match tab.item.unsaved(cx) {
                Some(unsaved) if unsaved.can_save => saves.push(tab.item.save(cx)),
                Some(_) => saves.push(Task::ready(Saved::Refused)),
                None => {}
            }
        }
        cx.spawn(async move |_| {
            let mut all = Saved::Done;
            for save in saves {
                if save.await == Saved::Refused {
                    all = Saved::Refused;
                }
            }
            all
        })
    }

    /// Closes these tabs; when the panel's active one was among them, the menu's tab is active.
    pub(crate) fn close_tabs(&mut self, closing: &Closing, cx: &mut Context<Self>) {
        let panel = self.panel_of(closing.anchor);
        let active = panel.and_then(|panel| self.layout.panel(panel)).map(Panel::active_item);
        for item in &closing.items {
            self.close(*item, cx);
        }
        if let Some(panel) = panel.filter(|_| active.is_some_and(|active| closing.items.contains(&active))) {
            self.layout.set_active(panel, closing.anchor);
            self.reveal_active(panel);
        }
    }

    fn open_question(&mut self, item: ItemId, about: About, window: &mut Window, cx: &mut Context<Self>) {
        let (accept, cancel) = (cx.focus_handle(), cx.focus_handle());
        // Ending a program or losing a text is never the default; saving is.
        window.focus(if matches!(about, About::Unsaved { can_save: true, .. }) { &accept } else { &cancel }, cx);
        self.refocus = false;
        let deactivated = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.cancel_close_question(cx);
            }
        });
        let recheck = recheck(
            cx,
            move |this, cx| this.check_closing(vec![item], cx),
            |this, rows, cx| this.reread(rows, cx),
        );
        self.close_question = Some(Question {
            item,
            about,
            container: cx.focus_handle(),
            accept,
            discard: cx.focus_handle(),
            cancel,
            _deactivated: deactivated,
            _recheck: recheck,
        });
        cx.notify();
    }

    /// The row of the open question changes in place; nothing closes by itself.
    fn reread(&mut self, rows: Vec<ClosingRow>, cx: &mut Context<Self>) {
        let Some(question) = self.close_question.as_mut() else { return };
        match &mut question.about {
            About::Terminal(row) => {
                let Some(read) = words_of(rows).pop() else { return };
                *row = read;
            }
            About::Unsaved { deleted, settled, .. } => {
                let file = self.tabs.get(&question.item).and_then(|tab| tab.item.unsaved(cx));
                *settled = file.is_none();
                if let Some(file) = file {
                    *deleted = file.deleted;
                }
            }
        }
        cx.notify();
    }

    /// The open question waits for its save: nothing cancels or answers it meanwhile.
    pub(crate) fn tab_saving(&self) -> bool {
        matches!(self.close_question, Some(Question { about: About::Unsaved { saving: true, .. }, .. }))
    }

    pub(crate) fn cancel_close_question(&mut self, cx: &mut Context<Self>) {
        if self.tab_saving() {
            return;
        }
        self.asking = None;
        self.drop_close_question(cx);
    }

    /// Also for a tab that is gone, whatever its question is doing.
    pub(super) fn drop_close_question(&mut self, cx: &mut Context<Self>) {
        if self.close_question.take().is_some() {
            self.refocus = true;
            cx.notify();
        }
    }

    fn accept_close_question(&mut self, cx: &mut Context<Self>) {
        let Some(question) = self.close_question.as_mut() else { return };
        let item = question.item;
        let About::Unsaved { saving, deleted, .. } = &mut question.about else { return self.close_asked(cx) };
        if *saving {
            return;
        }
        *saving = true;
        let was_deleted = *deleted;
        let save = self.save(vec![item], cx);
        // Detached: dropping a save half way would leave the item saving for good.
        cx.spawn(async move |this, cx| {
            let saved = save.await;
            let _ = this.update(cx, |this, cx| this.tab_saved(item, was_deleted, saved, cx));
        })
        .detach();
        cx.notify();
    }

    /// A refused save keeps the tab; the item has posted why, but not of a file that went meanwhile: that is asked.
    fn tab_saved(&mut self, item: ItemId, was_deleted: bool, saved: Saved, cx: &mut Context<Self>) {
        if !self.asks_close(item) {
            return;
        }
        match saved {
            Saved::Done => self.close_asked(cx),
            Saved::Refused => {
                let gone = !was_deleted && self.is_deleted(item, cx);
                match self.close_question.as_mut().map(|question| &mut question.about) {
                    Some(About::Unsaved { deleted, saving, .. }) if gone => {
                        (*deleted, *saving) = (true, false);
                        cx.notify();
                    }
                    _ => self.drop_close_question(cx),
                }
            }
        }
    }

    fn close_asked(&mut self, cx: &mut Context<Self>) {
        let Some(question) = self.close_question.take() else { return };
        self.refocus = true;
        cx.emit(WorkAreaEvent::Close(question.item));
        cx.notify();
    }

    /// The tab the question is about is drawn hovered and its close slot pressed while it is open.
    pub(super) fn asks_close(&self, item: ItemId) -> bool {
        self.close_question.as_ref().is_some_and(|question| question.item == item)
    }

    fn terminal_content(
        &self,
        question: &Question,
        row: &Row,
        ids: Ids,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let words = close_text::tab_question(row);
        let (icon, tint) = match row.running {
            close_text::Running::Idle => (IconName::CircleCheck, theme::FG_MUTED),
            _ => (IconName::TriangleAlert, theme::WARNING),
        };
        let buttons = question_buttons(
            ids,
            words.accept.clone().into(),
            words.cancel.clone().into(),
            &question.accept,
            &question.cancel,
            Self::accept_close_question,
            Self::cancel_close_question,
            cx,
        );
        v_flex()
            .gap(px(8.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(words.title))
            // The row and its detail are one block, as the window's `Dialog` body.
            .child(
                v_flex()
                    .gap(px(4.))
                    .line_height(px(19.))
                    .child(icon_row(icon, tint, row_text(&words.row, &row.running, window)))
                    .child(div().pl(px(24.)).text_color(rgb(theme::FG_MUTED)).child(words.detail)),
            )
            .child(buttons)
    }

    pub(super) fn close_confirm_view(
        &self,
        painted: &[(FocusHandle, Bounds<Pixels>)],
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let question = self.close_question.as_ref()?;
        let tab = self.tabs.get(&question.item)?;
        let bounds = painted.iter().find(|(focus, _)| *focus == tab.focus).map(|(_, bounds)| *bounds);
        let (tab_left, tab_top) = bounds.map_or((0., 0.), |bounds| (f32::from(bounds.origin.x), f32::from(bounds.origin.y)));
        let window_size = window.viewport_size();
        let left = tab_left.min(f32::from(window_size.width) - INSET - WIDTH).max(0.) - f32::from(self.field.origin.x);
        let below_slot = tab_top + (STRIP_HEIGHT - SLOT) / 2. + SLOT + GAP;
        let top = below_slot.min(f32::from(window_size.height) - HEIGHT).max(0.) - f32::from(self.field.origin.y);
        let ids = Ids { popover: "close-confirm", accept: "close-confirm-accept", cancel: "close-confirm-cancel" };
        let content = match &question.about {
            About::Terminal(row) => self.terminal_content(question, row, ids, window, cx).into_any_element(),
            About::Unsaved { name, can_save, deleted, settled, saving } => {
                let words = close_text::unsaved_tab_question(name, *can_save, *deleted, *settled);
                unsaved_content(question, words, *settled, *saving, ids, cx).into_any_element()
            }
        };
        Some(question_frame(ids, left, top, WIDTH, &question.container, Self::cancel_close_question, content, cx))
    }
}

/// What the behaviour tests ask of the tab's question; a normal build has none of it.
#[cfg(feature = "test-support")]
impl WorkArea {
    /// The popover's lines (title, row and detail, the button labels) while the tab's question is open.
    pub fn tab_question_lines(&self) -> Option<Vec<String>> {
        Some(match &self.close_question.as_ref()?.about {
            About::Terminal(row) => {
                let words = close_text::tab_question(row);
                vec![words.title, words.row, words.detail, words.accept, words.cancel]
            }
            About::Unsaved { name, can_save, deleted, settled, .. } => {
                let words = close_text::unsaved_tab_question(name, *can_save, *deleted, *settled);
                let buttons = words.save.into_iter().chain([words.discard, words.cancel]);
                [words.title, words.detail].into_iter().chain(buttons).collect()
            }
        })
    }

    /// The label of the button that has the focus ("Cancel", "Close Terminal") while the tab's question is open.
    pub fn tab_question_focus(&self, window: &Window) -> Option<String> {
        let question = self.close_question.as_ref()?;
        let lines = self.tab_question_lines()?;
        let focused = |handle: &FocusHandle| handle.is_focused(window);
        // The buttons' labels are the last lines, in the buttons' order.
        let buttons: &[&FocusHandle] = match question.about {
            About::Terminal(_) => &[&question.accept, &question.cancel],
            About::Unsaved { can_save: false, .. } => &[&question.discard, &question.cancel],
            About::Unsaved { .. } => &[&question.accept, &question.discard, &question.cancel],
        };
        let at = buttons.iter().position(|handle| focused(handle))?;
        lines.into_iter().rev().nth(buttons.len() - 1 - at)
    }
}

//! The popover under the pill: what is offered, the busy marks of the terminals and the keys. The
//! element draws it as one popup over everything; the state is the update view's.

use std::time::Duration;

use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::base::async_util::unbounded;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Icon, IconName, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use contract::{RestartFacts, Saved, points};
use update::text;
use workbench::close_text::{self, RestartLine as Line, RestartRows as Rows, Row, Running};
use update::{Build, Release, UpdateState, Version};

use super::{Step, UpdateView};

const WIDTH: f32 = 360.;
/// What the box's border and padding leave of `WIDTH` to the sentences.
const TEXT_WIDTH: f32 = WIDTH - 26.;
/// The pill ends 4 px above the title bar's 30 px, and the popover starts 4 px under it.
const BELOW_PILL: f32 = 8.;
/// The notes show at most 8 lines of 19 px, then they scroll.
const NOTES_HEIGHT: f32 = 8. * 19.;
/// How often the terminals are asked again while the popover is open (never while it is closed).
const REFRESH: Duration = Duration::from_secs(1);

/// What the popover offers: the build to install, the installed version to restart into or the release to download.
#[derive(Clone)]
pub(super) enum Offer {
    Install(Build),
    Restart(Version),
    Page(Release),
}

pub(super) struct Popover {
    pub(super) offer: Offer,
    /// The facts drawn now; empty for an offer that restarts nothing.
    shown: RestartFacts,
    /// The terminals' marks; none until the first read is back.
    rows: Option<Rows>,
    /// The unsaved files' names, once there was one: empty = unsaved no more, the row stays.
    unsaved: Option<Vec<String>>,
    /// Every unsaved text can be saved.
    can_save: bool,
    /// Save and Restart was chosen and its saves run: the popover takes no other act.
    saving: bool,
    container: FocusHandle,
    primary: FocusHandle,
    discard: FocusHandle,
    cancel: FocusHandle,
    /// The focus before it opened, given back when it closes.
    restore: Option<FocusHandle>,
    _deactivated: Subscription,
    _resized: Subscription,
    _refresh: Task<()>,
}

impl UpdateView {
    /// The pill's click: open the popover for the state shown. A restart asks the window first (off the UI thread)
    /// and shows nothing until the answer is here, so its first frame has its rows and the buttons do not move under
    /// the pointer; the pill is drawn pressed meanwhile, and a second click starts no second ask.
    pub(super) fn open_popover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.popover.is_some() || self.asking || self.step != Step::Idle {
            return;
        }
        let Some(updates) = &self.updates else { return };
        let offer = match updates.state() {
            UpdateState::Current => return,
            UpdateState::Waiting(build) => Offer::Install(build.clone()),
            UpdateState::RestartWaiting(version) => Offer::Restart(*version),
            UpdateState::Released(release) => Offer::Page(release.clone()),
        };
        if !matches!(offer, Offer::Restart(_)) {
            self.show_popover(offer, None, window, cx);
            return;
        }
        self.asking = true;
        let facts = self.ask_facts(cx);
        cx.spawn_in(window, async move |this, cx| {
            let facts = facts.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.asking = false;
                if this.step == Step::Idle {
                    this.show_popover(offer, Some(facts), window, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn show_popover(&mut self, offer: Offer, facts: Option<RestartFacts>, window: &mut Window, cx: &mut Context<Self>) {
        let restart = matches!(offer, Offer::Restart(_));
        let primary_is_safe = facts.as_ref().is_none_or(|facts| keeps_all(facts) && all_can_save(facts));
        theme::menu::closes_with_the_menus(cx.weak_entity(), Self::close_for_a_window_key, window, cx);
        let restore = window.focused(cx);
        let (primary, cancel) = (cx.focus_handle(), cx.focus_handle());
        // Enter right after the click does what ends nothing: Install Update, Open Release Page and a restart that
        // keeps every program.
        window.focus(if primary_is_safe && self.has_primary(&offer) { &primary } else { &cancel }, cx);
        let deactivated = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.close_popover(cx);
            }
        });
        let resized = cx.observe_window_bounds(window, |this, _, cx| this.close_popover(cx));
        self.popover = Some(Popover {
            offer,
            shown: facts.clone().unwrap_or_default(),
            rows: facts.as_ref().map(rows_of),
            unsaved: facts.as_ref().map(unsaved_names).filter(|names| !names.is_empty()),
            can_save: facts.as_ref().is_none_or(all_can_save),
            saving: false,
            container: cx.focus_handle(),
            primary,
            discard: cx.focus_handle(),
            cancel,
            restore,
            _deactivated: deactivated,
            _resized: resized,
            _refresh: Task::ready(()),
        });
        if restart {
            self.start_refresh(window, cx);
        }
        cx.notify();
    }

    /// Closes it with no change; the focus goes back where it was on the next frame. While a step or a save runs it
    /// cannot be closed.
    pub(super) fn close_popover(&mut self, cx: &mut Context<Self>) {
        if self.step != Step::Idle || self.popover.as_ref().is_some_and(|popover| popover.saving) {
            return;
        }
        self.drop_popover(cx);
    }

    fn close_for_a_window_key(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.close_popover(cx);
        if self.popover.as_ref().is_some_and(|popover| popover.saving) {
            return false;
        }
        // At once, also from a popover that a step keeps open: the key's act moves the focus next, which a later
        // restore would take back.
        let back = self.refocus.take().or_else(|| self.popover.as_mut().and_then(|popover| popover.restore.take()));
        if let Some(handle) = back {
            window.focus(&handle, cx);
        }
        true
    }

    pub(super) fn drop_popover(&mut self, cx: &mut Context<Self>) {
        let Some(popover) = self.popover.take() else { return };
        self.refocus = popover.restore;
        cx.notify();
    }

    /// Asks the terminals again once a second: a thread keeps time (a timer of the test executor does not run in
    /// real time) and the answers are read off the UI thread. It ends when the popover goes.
    fn start_refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (ticks, incoming) = unbounded();
        std::thread::spawn(move || {
            while ticks.try_send(()).is_ok() {
                std::thread::sleep(REFRESH);
            }
        });
        let task = cx.spawn_in(window, async move |this, cx| {
            // The first tick is the answer `open_popover` already waited for.
            let _ = incoming.recv().await;
            while incoming.recv().await.is_ok() {
                if this.update_in(cx, |this, window, cx| this.read_marks(window, cx)).is_err() {
                    break;
                }
            }
        });
        if let Some(popover) = &mut self.popover {
            popover._refresh = task;
        }
    }

    /// The same ask for the refresh while the popover stays open: never two in flight, the rows change in place.
    fn read_marks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.asking {
            return;
        }
        self.asking = true;
        let facts = self.ask_facts(cx);
        cx.spawn_in(window, async move |this, cx| {
            let facts = facts.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.asking = false;
                let kept_all = this.popover.as_ref().is_some_and(|popover| keeps_all(&popover.shown));
                this.set_facts(&facts, cx);
                // Enter must not end what the popover has only now begun to name.
                if kept_all
                    && !keeps_all(&facts)
                    && let Some(popover) = &this.popover
                    && popover.primary.is_focused(window)
                {
                    window.focus(&popover.cancel, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn set_facts(&mut self, facts: &RestartFacts, cx: &mut Context<Self>) {
        let Some(popover) = &mut self.popover else { return };
        let (rows, names) = (rows_of(facts), unsaved_names(facts));
        let unsaved = (!names.is_empty() || popover.unsaved.is_some()).then_some(names);
        let can_save = all_can_save(facts);
        popover.shown = facts.clone();
        if popover.rows.as_ref() != Some(&rows) || popover.unsaved != unsaved || popover.can_save != can_save {
            popover.can_save = can_save;
            popover.rows = Some(rows);
            popover.unsaved = unsaved;
            cx.notify();
        }
    }

    pub(super) fn restart(&mut self, new: Version, window: &mut Window, cx: &mut Context<Self>) {
        let Some(popover) = &self.popover else { return };
        self.restart_unless_worse(new, popover.shown.clone(), window, cx);
    }

    /// The restart did not go on: the popover shows why, and Enter cancels.
    pub(super) fn stop_restart(&mut self, now: &RestartFacts, window: &mut Window, cx: &mut Context<Self>) {
        self.step = Step::Idle;
        self.set_facts(now, cx);
        if let Some(popover) = &self.popover {
            window.focus(&popover.cancel, cx);
        }
        cx.notify();
    }

    /// Restart once every unsaved file is saved; a refused save keeps the window, and its item has posted why.
    pub(super) fn save_and_restart(&mut self, new: Version, window: &mut Window, cx: &mut Context<Self>) {
        let Some(popover) = &mut self.popover else { return };
        if popover.saving || !popover.can_save || self.step != Step::Idle {
            return;
        }
        popover.saving = true;
        // What was shown at the press: the refresh goes on while the files are saved.
        let shown = popover.shown.clone();
        let save = self.restart.save_all(cx);
        // Detached: dropping a save half way would leave the item saving for good.
        cx.spawn_in(window, async move |this, cx| {
            let saved = save.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(popover) = &mut this.popover else { return };
                popover.saving = false;
                match saved {
                    Saved::Done => this.restart_unless_worse(new, shown, window, cx),
                    Saved::Refused => this.drop_popover(cx),
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn offers_save(&self) -> bool {
        self.popover.as_ref().is_some_and(|popover| popover.unsaved.is_some())
    }

    fn enabled(&self) -> bool {
        self.step == Step::Idle && !self.popover.as_ref().is_some_and(|popover| popover.saving)
    }

    /// The popover's sentences in order; what the window draws and what the tests read.
    #[cfg(feature = "test-support")]
    pub fn popover_lines(&self) -> Option<Vec<String>> {
        let popover = self.popover.as_ref()?;
        let mut lines = vec![self.title(&popover.offer), self.facts(&popover.offer)];
        match &popover.offer {
            Offer::Install(Build { version, notes, .. }) | Offer::Page(Release { version, notes, .. }) => {
                if !notes.is_empty() {
                    lines.push("What changed".into());
                    lines.extend(notes.iter().cloned());
                }
                lines.push(self.what_follows(&popover.offer, version));
            }
            Offer::Restart(_) => {
                lines.extend(popover.unsaved.iter().map(|names| unsaved_row_line(names).text));
                lines.extend(popover.rows.iter().flat_map(|rows| rows.lines.iter().map(|line| line.text.clone())));
            }
        }
        Some(lines)
    }

    #[cfg(feature = "test-support")]
    pub fn popover_buttons(&self) -> Vec<(String, bool)> {
        let Some(popover) = &self.popover else { return Vec::new() };
        let enabled = self.enabled();
        let discard = popover.unsaved.as_ref().map(|_| (close_text::RESTART_WITHOUT_SAVING.to_string(), enabled));
        let mut buttons = Vec::new();
        if self.has_primary(&popover.offer) {
            buttons.push((self.primary_label(&popover.offer), enabled && popover.can_save));
        }
        buttons.extend(discard);
        buttons.push(("Cancel".into(), enabled));
        buttons
    }

    #[cfg(feature = "test-support")]
    pub fn popover_focus(&self, window: &Window) -> Option<String> {
        let popover = self.popover.as_ref()?;
        let focused = |handle: &FocusHandle| handle.is_focused(window);
        match (focused(&popover.primary), focused(&popover.cancel)) {
            (true, _) => Some(self.primary_label(&popover.offer)),
            (_, true) => Some("Cancel".into()),
            _ => None,
        }
    }

    #[cfg(feature = "test-support")]
    pub fn popover_warning(&self) -> bool {
        self.popover.as_ref().and_then(|popover| popover.rows.as_ref()).is_some_and(|rows| rows.warning)
    }

    #[cfg(feature = "test-support")]
    pub fn pill_focused(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    #[cfg(feature = "test-support")]
    pub fn probe_reads(&self) -> usize {
        self.probe_reads
    }

    fn title(&self, offer: &Offer) -> String {
        match offer {
            Offer::Install(Build { version, .. }) | Offer::Page(Release { version, .. }) => {
                text::install_title(&version.to_string())
            }
            Offer::Restart(_) => text::restart_title(),
        }
    }

    fn facts(&self, offer: &Offer) -> String {
        let current = self.own_version.to_string();
        match offer {
            Offer::Install(Build { published, commit, .. }) | Offer::Page(Release { published, commit, .. }) => {
                text::install_facts(&current, published.as_deref(), commit.as_deref())
            }
            Offer::Restart(new) => text::restart_facts(&new.to_string(), &current),
        }
    }

    /// The line under the notes: what the primary button leaves to the user.
    fn what_follows(&self, offer: &Offer, new: &Version) -> String {
        let new = new.to_string();
        match offer {
            Offer::Page(_) if self.homebrew => text::install_by_homebrew(&new),
            Offer::Page(_) => text::install_by_hand(&new),
            _ => text::install_keeps_running(&new),
        }
    }

    /// Where Homebrew installed the app there is nothing for the window to do.
    fn has_primary(&self, offer: &Offer) -> bool {
        !(self.homebrew && matches!(offer, Offer::Page(_)))
    }

    fn primary_label(&self, offer: &Offer) -> String {
        match (self.step, offer) {
            (Step::Installing, _) => "Installing…".into(),
            (Step::Restarting, _) => "Restarting…".into(),
            (Step::Idle, Offer::Install(_)) => "Install Update".into(),
            (Step::Idle, Offer::Page(_)) => "Open Release Page".into(),
            (Step::Idle, Offer::Restart(_)) if self.offers_save() => close_text::SAVE_AND_RESTART.into(),
            (Step::Idle, Offer::Restart(_)) => "Restart".into(),
        }
    }

    /// The popover and the backdrop that takes the clicks the window would act on; `this` is the update view, which
    /// the window draws it for.
    pub(super) fn popover_overlay(&self, this: &Entity<Self>, window: &Window) -> Option<impl IntoElement> {
        let popover = self.popover.as_ref()?;
        let offer = &popover.offer;
        let idle = self.step == Step::Idle;
        let enabled = self.enabled();
        let pill = self.pill_bounds.get();
        let act = {
            let this = this.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| this.update(cx, |this, cx| this.act(window, cx))
        };
        let cancel = {
            let this = this.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| this.update(cx, |this, cx| this.close_popover(cx))
        };
        let discard = match offer {
            Offer::Restart(new) if popover.unsaved.is_some() => {
                let (this, new) = (this.clone(), *new);
                Some(
                    Button::new("update-discard")
                        .secondary()
                        .label(close_text::RESTART_WITHOUT_SAVING)
                        .track_focus(&popover.discard)
                        .disabled(!enabled)
                        .h(px(28.))
                        .min_w(px(72.))
                        .on_click(move |_, window, cx| this.update(cx, |this, cx| this.restart(new, window, cx))),
                )
            }
            _ => None,
        };
        let buttons = h_flex()
            .justify_end()
            .gap(px(8.))
            .children(self.has_primary(offer).then(|| {
                Button::new(match offer {
                    Offer::Install(_) => "update-install",
                    Offer::Restart(_) => "update-restart",
                    Offer::Page(_) => "update-page",
                })
                .primary()
                .label(self.primary_label(offer))
                .track_focus(&popover.primary)
                .disabled(!enabled || !popover.can_save)
                .when(!popover.can_save, |button| button.tooltip(close_text::CANNOT_SAVE))
                .h(px(28.))
                .min_w(px(72.))
                .on_click(act)
            }))
            .children(discard)
            .child(
                Button::new("update-cancel")
                    .secondary()
                    .label("Cancel")
                    .track_focus(&popover.cancel)
                    .disabled(!enabled)
                    .h(px(28.))
                    .min_w(px(72.))
                    .on_click(cancel),
            );
        let on_escape = {
            let this = this.clone();
            move |event: &KeyDownEvent, _: &mut Window, cx: &mut App| {
                if event.keystroke.key == "escape" {
                    this.update(cx, |this, cx| this.close_popover(cx));
                }
            }
        };
        let on_outside = {
            let this = this.clone();
            move |_: &MouseDownEvent, _: &mut Window, cx: &mut App| this.update(cx, |this, cx| this.close_popover(cx))
        };
        let body = v_flex()
            .track_focus(&popover.container)
            .tab_stop(false)
            .w_full()
            .p(px(12.))
            .gap(px(8.))
            .bg(rgb(theme::WIDGET_BG))
            .border_1()
            .border_color(rgb(theme::WIDGET_BORDER))
            .rounded(px(4.))
            .shadow_lg()
            .text_size(px(13.))
            .line_height(px(19.))
            .text_color(rgb(theme::FG))
            .on_key_down(on_escape)
            .on_mouse_down_out(on_outside)
            // The sentences keep their width and the buttons' row widens the box: three of them do not fit 360 px,
            // and by how much depends on the font.
            .child(
                v_flex()
                    .w(px(TEXT_WIDTH))
                    .gap(px(8.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(self.title(offer)))
                    .child(div().text_color(rgb(theme::FG_MUTED)).child(self.facts(offer)))
                    .children(match offer {
                        Offer::Install(Build { version, notes, .. }) | Offer::Page(Release { version, notes, .. }) => {
                            notes_rows(notes, self.what_follows(offer, version))
                        }
                        Offer::Restart(_) => {
                            let unsaved = popover.unsaved.as_ref().map(|names| unsaved_row(names, window));
                            let terminals = popover.rows.as_ref().map(|rows| terminal_rows(rows, window));
                            unsaved.into_iter().chain(terminals).collect()
                        }
                    }),
            )
            .child(buttons)
            .focus_trap("update-popover-trap", &popover.container);
        // The trap takes the body's id, so the box has its own. The anchor is in window coordinates, which the client
        // decoration's inset does not shift, and keeps the box 8 px inside the window.
        let placed = div().id("update-popover").test_support().min_w(px(WIDTH)).child(body);
        let popup = anchored()
            .position(point(pill.right(), pill.bottom() + px(BELOW_PILL)))
            .anchor(Anchor::TopRight)
            .snap_to_window_with_margin(px(8.))
            .child(placed);
        // The backdrop takes the clicks the window would act on only while the popover can still be closed: during a
        // step the rest of the window keeps working.
        // The element sits in the title bar, so the backdrop is sized to the window and placed at its corner.
        let viewport = window.viewport_size();
        let backdrop = anchored()
            .position(point(px(0.), px(0.)))
            .anchor(Anchor::TopLeft)
            .child(div().w(viewport.width).h(viewport.height).when(idle, |backdrop| backdrop.occlude()));
        // GPUI rounds an anchored box's offset from its own layout origin, so that origin must be a whole pixel: the
        // corner of the title row.
        Some(div().absolute().top_0().left_0().child(deferred(backdrop)).child(deferred(popup)))
    }
}

fn rows_of(state: &RestartFacts) -> Rows {
    let folder = state.folder.as_deref().and_then(|path| path.file_name()).map(|name| name.to_string_lossy());
    let terminals: Vec<Row> =
        state.rows.iter().map(|row| Row { label: row.label.clone(), running: running(&row.running) }).collect();
    close_text::restart_block(folder.as_deref(), &terminals, state.kept, &state.because, state.off.as_deref())
}

/// The restart keeps every program there is, and there is one.
fn keeps_all(facts: &RestartFacts) -> bool {
    facts.kept > 0 && facts.rows.is_empty() && facts.because.is_empty()
}

fn unsaved_names(state: &RestartFacts) -> Vec<String> {
    state.unsaved.iter().map(|file| file.name.clone()).collect()
}

/// The unsaved files' row, or the settled one once nothing is unsaved.
fn unsaved_row_line(names: &[String]) -> Line {
    if names.is_empty() {
        return Line { text: close_text::NO_UNSAVED.into(), mono: None };
    }
    close_text::unsaved_line(names)
}

fn unsaved_row(names: &[String], window: &Window) -> AnyElement {
    let (icon, tint) = if names.is_empty() {
        (Icon::new(IconName::CircleCheck), theme::FG_MUTED)
    } else {
        (Icon::new(gpui_kit::assets::IconName::Save), theme::WARNING)
    };
    let icon = div().flex_none().h(px(19.)).flex().items_center().text_color(rgb(tint)).child(icon);
    let line = div().flex_1().min_w_0().child(line_text(&unsaved_row_line(names), window));
    h_flex().items_start().gap(px(8.)).child(icon).child(line).into_any_element()
}

fn running(running: &points::Running) -> Running {
    match running {
        points::Running::Idle => Running::Idle,
        points::Running::Front(name) => Running::Front(name.clone()),
        points::Running::Background(name) => Running::Background(name.clone()),
        points::Running::Unknown => Running::Unknown,
    }
}

/// "What changed", the notes as a list that scrolls past 8 lines, and the line on what follows.
fn notes_rows(notes: &[String], follows: String) -> Vec<AnyElement> {
    let mut parts = Vec::new();
    if !notes.is_empty() {
        let list = v_flex().id("update-notes").w_full().max_h(px(NOTES_HEIGHT)).overflow_y_scroll().children(
            notes.iter().map(|note| {
                h_flex().gap(px(8.)).items_start().child("•").child(div().flex_1().min_w_0().child(note.clone()))
            }),
        );
        parts.push(div().text_color(rgb(theme::FG_MUTED)).child("What changed").into_any_element());
        parts.push(list.into_any_element());
    }
    parts.push(div().text_color(rgb(theme::FG_MUTED)).child(follows).into_any_element());
    parts
}

fn all_can_save(facts: &RestartFacts) -> bool {
    facts.unsaved.iter().all(|file| file.can_save)
}

/// The warning icon and fg lines when a program ends, else one muted line; the program's name in mono.
fn terminal_rows(rows: &Rows, window: &Window) -> AnyElement {
    let lines = v_flex().flex_1().min_w_0().children(rows.lines.iter().map(|line| line_text(line, window)));
    if !rows.warning {
        return div().text_color(rgb(theme::FG_MUTED)).child(lines).into_any_element();
    }
    let icon = div()
        .flex_none()
        .h(px(19.))
        .flex()
        .items_center()
        .text_color(rgb(theme::WARNING))
        .child(IconName::TriangleAlert);
    h_flex().items_start().gap(px(8.)).child(icon).child(lines).into_any_element()
}

fn line_text(line: &Line, window: &Window) -> impl IntoElement {
    theme::mono_line(line.text.clone(), line.mono.clone(), window)
}

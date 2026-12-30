//! The one way out of a window: the should-close hook, the title bar's close, and opening a
//! project here all go through `AppWindow::request_close`; the window's question is the kit's `Dialog`, about what runs
//! and about the unsaved files. An item of a tab's menu that closes several tabs asks the same way about those.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::Duration;

use contract::Saved;
use contract::points::WindowClose;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::{DialogEntrance, DialogFooter};
use gpui_kit::component::{Disableable as _, IconName, TitleBar, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use layout::ItemId;
use workbench::close_text::{self, Act, Row, Running, UnsavedFile, WindowQuestion};
use workbench::path_in;

use super::AppWindow;
use crate::recent::Origin;
use crate::saved_choices::SavedChoices;
use crate::work_area::{ClosingRow, Closing, WorkArea, icon_row, recheck, row_text, words_of};

/// How long the window close waits for what the parts hold to end.
const WINDOW_CLOSE_WAIT: Duration = Duration::from_secs(2);
const WIDTH: f32 = 440.;

/// What the user's act does once the question is answered (or at once when nothing runs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Leave {
    /// The window closes (`remove_window`; the `WindowClose` contributions and their 2 s wait).
    Window,
    /// The project opens in this window.
    Open(PathBuf, Origin),
    /// Only these tabs close; the window stays.
    Tabs(Closing),
}

impl Leave {
    /// The items the act ends, as they are now.
    fn items(&self, work: &WorkArea) -> Vec<ItemId> {
        match self {
            Leave::Tabs(closing) => work.still_open(&closing.items),
            Leave::Window | Leave::Open(..) => work.closing_items(),
        }
    }

    /// Those of them whose unsaved changes it loses: a tab that closes does not come back, a window does.
    fn risked(&self, work: &WorkArea, cx: &App) -> Vec<ItemId> {
        match self {
            Leave::Tabs(_) => self.items(work),
            Leave::Window | Leave::Open(..) => work.not_kept(self.items(work), cx),
        }
    }

    fn act(&self, items: usize) -> Act {
        match self {
            Leave::Window => Act::CloseWindow,
            Leave::Open(path, _) => Act::OpenHere(project_name(path)),
            Leave::Tabs(_) => Act::CloseTabs(items),
        }
    }
}

/// Where the window's question is: nothing asked, reading what runs, or open.
#[derive(Default)]
pub(super) enum Guard {
    #[default]
    Closed,
    Checking { _check: Task<()> },
    Open(Box<Question>),
}

pub(super) struct Question {
    leave: Leave,
    body: Entity<Body>,
    /// The buttons' focus: only the test queries read these two (the `Dialog`'s buttons hold their own clones).
    #[cfg(feature = "test-support")]
    accept: FocusHandle,
    #[cfg(feature = "test-support")]
    discard: FocusHandle,
    cancel: FocusHandle,
    /// Reads the rows again once a second while the question is open.
    _recheck: Task<()>,
}

/// The `Dialog`'s content: a view of its own, so that a re-read changes the lines in place. The `Dialog`'s title and
/// buttons are built from it too.
struct Body {
    words: WindowQuestion,
    /// What runs in each listed row: its program is set in the mono face.
    listed: Vec<Running>,
    /// Save was chosen and its saves run.
    saving: bool,
}

impl Render for Body {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let words = &self.words;
        let muted = |line: &String| div().text_color(rgb(theme::FG_MUTED)).child(line.clone());
        let settled = words.files_settled.as_ref().map(|line| {
            icon_row(IconName::CircleCheck, theme::FG_MUTED, muted(line))
        });
        let files = (!words.files.is_empty()).then(|| {
            let mono = theme::mono_font(window);
            v_flex()
                .children(words.files.iter().map(|path| div().font(mono.clone()).child(path.clone())))
                .children(words.files_more.clone().map(|more| div().child(more)))
        });
        let terminals = (!words.ends.is_empty()).then(|| {
            let (icon, tint) = if words.rows.is_empty() {
                (IconName::CircleCheck, theme::FG_MUTED)
            } else {
                (IconName::TriangleAlert, theme::WARNING)
            };
            // One icon for the block of rows; the lines keep a 19 px pitch.
            let rows =
                words.rows.iter().zip(&self.listed).map(|(line, running)| div().child(row_text(line, running, window)));
            let rest = words.more.iter().chain(&words.settled).map(|line| div().child(line.clone()));
            v_flex()
                .gap(px(4.))
                .child(icon_row(icon, tint, v_flex().children(rows).children(rest)))
                .child(muted(&words.ends).pl(px(24.)))
        });
        // A line between the files' part and the terminals'.
        let joined = words.discard.is_some() && terminals.is_some();
        v_flex()
            .gap(px(4.))
            // The heights are to be 151 and 227: the kit's gaps leave 3 px short.
            .py(px(1.5))
            .text_size(px(13.))
            .line_height(px(19.))
            .children(files)
            .children(settled)
            .children(words.note.as_ref().map(muted))
            .when(joined, |body| body.child(div().my(px(8.)).h(px(1.)).bg(rgb(theme::WIDGET_BORDER))))
            .children(terminals)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Answer {
    Accept,
    Discard,
    Cancel,
}

/// Saving is the default only when nothing but saving follows from it: no program ends and it can save.
fn saves_by_default(words: &WindowQuestion) -> bool {
    words.discard.is_some() && words.ends.is_empty() && words.unsavable.is_none()
}

impl AppWindow {
    /// The one entry for an act of the user that ends the window's items: reads what runs in every terminal, goes on
    /// at once when nothing does and nothing is unsaved, else asks. A request while the check or the question is open
    /// (or a tab's save runs) is ignored; an open tab question is cancelled first. While the shells change hands a
    /// request to leave the window's items is kept for later.
    pub(crate) fn request_close(&mut self, leave: Leave, window: &mut Window, cx: &mut Context<Self>) {
        if self.keep_for_later(&leave) {
            return;
        }
        if self.is_asking(cx) {
            return;
        }
        let keep = self.work.update(cx, |work, cx| {
            work.cancel_close_question(cx);
            let items = leave.items(work);
            match leave {
                Leave::Tabs(_) => work.save_themselves(items.clone(), cx),
                Leave::Window | Leave::Open(..) => work.keep(&items, cx),
            }
        });
        // The process ends with its window, and a switch not yet written with it.
        let written = matches!(leave, Leave::Window).then(|| SavedChoices::written(cx));
        self.close = Guard::Checking { _check: cx.spawn_in(window, async move |this, cx| {
            keep.await;
            if let Some(written) = written {
                written.await;
            }
            // Looked after the waits: a program may begin during them.
            let check = this.update(cx, |this, cx| {
                this.work.update(cx, |work, cx| work.check_closing(leave.items(work), cx))
            });
            let Ok(check) = check else { return };
            let rows = check.await;
            let _ = this.update_in(cx, |this, window, cx| this.checked(leave, rows, window, cx));
        }) };
    }

    /// An act that ends the items and was chosen where no window is at hand: asked on the next turn.
    pub(super) fn leave_after_question(&mut self, leave: Leave, cx: &mut Context<Self>) {
        let (handle, this) = (self.handle, cx.weak_entity());
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let _ = this.update(cx, |this, cx| this.request_close(leave, window, cx));
            });
        });
    }

    /// A question of the window is being read or is open, or a tab's save runs: `request_close` ignores a request.
    pub(super) fn is_asking(&self, cx: &App) -> bool {
        !matches!(self.close, Guard::Closed) || self.work.read(cx).tab_saving()
    }

    pub(super) fn ask_close_for_every_file(&mut self, cx: &mut Context<Self>) {
        self.hand_overs.every_unsaved = true;
        self.leave_after_question(Leave::Window, cx);
    }

    fn risked(&self, leave: &Leave, cx: &App) -> Vec<ItemId> {
        let work = self.work.read(cx);
        match leave {
            Leave::Window if self.hand_overs.every_unsaved => leave.items(work),
            _ => leave.risked(work, cx),
        }
    }

    fn checked(&mut self, leave: Leave, rows: Vec<ClosingRow>, window: &mut Window, cx: &mut Context<Self>) {
        self.close = Guard::Closed;
        let rows = words_of(rows);
        let items = self.risked(&leave, cx);
        let work = self.work.read(cx);
        if rows.iter().all(|row| row.running == Running::Idle) && work.unsaved_among(&items, cx).is_empty() {
            return self.leave(leave, window, cx);
        }
        // A tab's popover opened while this was read gives way: never two questions.
        self.work.update(cx, |work, cx| work.cancel_close_question(cx));
        let words = self.question_words(&rows, &leave, None, cx);
        let (accept, discard, cancel) = (cx.focus_handle(), cx.focus_handle(), cx.focus_handle());
        let focus = if saves_by_default(&words) { accept.clone() } else { cancel.clone() };
        let body = cx.new(|_| Body { words, listed: listed(&rows), saving: false });
        let (read, reread) = (leave.clone(), leave.clone());
        let recheck = recheck(
            cx,
            move |this, cx| this.work.update(cx, |work, cx| work.check_closing(read.items(work), cx)),
            move |this, rows, cx| this.reread(rows, &reread, cx),
        );
        self.show_question(&body, [&accept, &discard, &cancel], focus, window, cx);
        self.close = Guard::Open(Box::new(Question {
            leave,
            body,
            #[cfg(feature = "test-support")]
            accept,
            #[cfg(feature = "test-support")]
            discard,
            cancel,
            _recheck: recheck,
        }));
        cx.notify();
    }

    /// The words for what runs and what is unsaved now. A part the open question already has stays in it, settled:
    /// the form never shrinks under the pointer.
    fn question_words(&self, rows: &[Row], leave: &Leave, open: Option<&WindowQuestion>, cx: &App) -> WindowQuestion {
        let work = self.work.read(cx);
        let unsaved = work.unsaved_among(&self.risked(leave, cx), cx);
        let act = &leave.act(leave.items(work).len());
        if unsaved.is_empty() && open.is_none_or(|words| words.discard.is_none()) {
            return close_text::window_question(rows, act);
        }
        let folder = self.folder.path();
        let in_gone_folder = |path: &Path| self.folder.is_gone() && folder.is_some_and(|gone| path.starts_with(gone));
        let folder_gone = matches!(act, Act::OpenHere(_)) && unsaved.iter().any(|file| in_gone_folder(&file.path));
        let files: Vec<UnsavedFile> = unsaved
            .into_iter()
            .map(|file| UnsavedFile {
                name: file.name,
                path: path_in(&file.path, folder, self.home.as_deref()),
                can_save: file.can_save,
            })
            .collect();
        let busy = rows.iter().any(|row| row.running != Running::Idle);
        let terminals = (busy || open.is_some_and(|words| !words.ends.is_empty())).then_some(rows);
        let mut words = close_text::unsaved_window_question(&files, folder_gone, terminals, act);
        if let Some(open) = open.filter(|_| files.is_empty()) {
            words.title.clone_from(&open.title);
        }
        words
    }

    fn show_question(
        &mut self,
        body: &Entity<Body>,
        [accept, discard, cancel]: [&FocusHandle; 3],
        focus: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.weak_entity();
        let (body, accept, discard, cancel) = (body.clone(), accept.clone(), discard.clone(), cancel.clone());
        // The focus is set once, at the first build.
        let first = Cell::new(true);
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                focus.focus(window, cx);
            }
            let (words, saving) = {
                let body = body.read(cx);
                (body.words.clone(), body.saving)
            };
            let answer = |answer: Answer| {
                let this = this.clone();
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    let _ = this.update(cx, |this, cx| {
                        if this.answer_ends_question(answer, window, cx) {
                            window.close_dialog(cx);
                            this.close_question_ended(answer != Answer::Cancel, window, cx);
                        }
                    });
                }
            };
            // Closed here: the kit's own close on Enter gives the focus back late, and only if nothing took it.
            let enter = {
                let (accept, discard) = (accept.clone(), discard.clone());
                let on_accept = answer(Answer::Accept);
                let on_discard = answer(Answer::Discard);
                let on_cancel = answer(Answer::Cancel);
                move |click: &ClickEvent, window: &mut Window, cx: &mut App| {
                    if accept.is_focused(window) {
                        on_accept(click, window, cx);
                    } else if discard.is_focused(window) {
                        on_discard(click, window, cx);
                    } else {
                        on_cancel(click, window, cx);
                    }
                    false
                }
            };
            let dismissed = {
                let this = this.clone();
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    let ended = this.update(cx, |this, cx| {
                        let ends = this.answer_ends_question(Answer::Cancel, window, cx);
                        if ends {
                            this.close_question_ended(false, window, cx);
                        }
                        ends
                    });
                    ended.unwrap_or(true)
                }
            };
            let button = |id: &'static str, label: String, focus: &FocusHandle| {
                Button::new(id).label(label).track_focus(focus).h(px(28.)).min_w(px(72.))
            };
            let accept_button = button("close-dialog-accept", words.accept.clone(), &accept)
                .primary()
                .disabled(saving || words.unsavable.is_some())
                .when_some(words.unsavable, |button, why| button.tooltip(why))
                .on_click(answer(Answer::Accept));
            let discard_button = words.discard.clone().map(|label| {
                button("close-dialog-discard", label, &discard)
                    .secondary()
                    .disabled(saving)
                    .on_click(answer(Answer::Discard))
            });
            let cancel_button = button("close-dialog-cancel", words.cancel.clone(), &cancel)
                .secondary()
                .disabled(saving)
                .on_click(answer(Answer::Cancel));
            dialog
                .title(words.title.clone())
                .w(px(WIDTH))
                .entrance(DialogEntrance::None)
                .close_button(false)
                .on_ok(enter)
                .on_cancel(dismissed)
                .child(body.clone())
                .footer(DialogFooter::new().child(accept_button).children(discard_button).child(cancel_button))
        });
    }

    /// The rows and the unsaved set read again: the lines change in place, nothing closes by itself.
    fn reread(&mut self, rows: Vec<ClosingRow>, leave: &Leave, cx: &mut Context<Self>) {
        let Guard::Open(question) = &self.close else { return };
        let (body, cancel) = (question.body.clone(), question.cancel.clone());
        // The question about tabs goes with the last of them; a running save ends it itself.
        if matches!(leave, Leave::Tabs(_)) && leave.items(self.work.read(cx)).is_empty() && !body.read(cx).saving {
            let _ = self.handle.update(cx, |_, window, cx| window.close_dialog(cx));
            self.close = Guard::Closed;
            cx.notify();
            return;
        }
        let rows = words_of(rows);
        let open = body.read(cx).words.clone();
        let words = self.question_words(&rows, leave, Some(&open), cx);
        // Enter on a button that just came to end a program must not.
        if saves_by_default(&open) && !saves_by_default(&words) {
            let _ = self.handle.update(cx, |_, window, cx| cancel.focus(window, cx));
        }
        body.update(cx, |body, cx| {
            body.words = words;
            body.listed = listed(&rows);
            cx.notify();
        });
    }

    /// Whether the question is over with this answer. A saving button starts the saves and the question waits for them,
    /// taking no other answer.
    fn answer_ends_question(&mut self, answer: Answer, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Guard::Open(question) = &self.close else { return true };
        let body = question.body.clone();
        let Body { words, saving, .. } = body.read(cx);
        if *saving {
            return false;
        }
        if answer == Answer::Discard {
            let items = self.risked(&question.leave, cx);
            self.work.update(cx, |work, cx| work.give_up(&items, cx));
            return true;
        }
        if answer != Answer::Accept || words.discard.is_none() {
            return true;
        }
        if words.unsavable.is_some() {
            return false;
        }
        body.update(cx, |body, cx| {
            body.saving = true;
            cx.notify();
        });
        let items = self.risked(&question.leave, cx);
        let save = self.work.update(cx, |work, cx| work.save(items, cx));
        // Detached: dropping a save half way would leave the item saving for good.
        cx.spawn_in(window, async move |this, cx| {
            let saved = save.await;
            let _ = this.update_in(cx, |this, window, cx| {
                window.close_dialog(cx);
                this.close_question_ended(saved == Saved::Done, window, cx);
            });
        })
        .detach();
        false
    }

    /// The `Dialog` is closing: the act goes on or everything stays.
    fn close_question_ended(&mut self, go_on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Guard::Open(question) = std::mem::take(&mut self.close) else { return };
        if go_on {
            self.leave(question.leave, window, cx);
        }
        cx.notify();
    }

    fn leave(&mut self, leave: Leave, window: &mut Window, cx: &mut Context<Self>) {
        // Its check or question may be older than the hand-over.
        if self.keep_for_later(&leave) {
            return;
        }
        match leave {
            Leave::Window => window.remove_window(),
            Leave::Open(path, origin) => self.open_here(path, origin, cx),
            Leave::Tabs(closing) => self.work.update(cx, |work, cx| work.close_tabs(&closing, cx)),
        }
    }
}

/// What runs in the rows the question lists: the busy ones, in tab order, as many as it names.
fn listed(rows: &[Row]) -> Vec<Running> {
    rows.iter().filter(|row| row.running != Running::Idle).take(close_text::ROW_LIMIT).map(|row| row.running.clone()).collect()
}

/// The project as the question names it: its folder's name.
fn project_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// Registers the window's close handling: the `WindowClose` loop on `on_window_closed` and the should-close hook, which refuses and goes through `request_close`.
pub(super) fn watch(this: WeakEntity<AppWindow>, window: &mut Window, cx: &mut App) {
    cx.on_window_closed({
        let this = this.clone();
        move |cx, _| {
            let _ = this.update(cx, |this, cx| {
                this.stop_listening();
                for end in this.registry.of::<WindowClose>() {
                    end(WINDOW_CLOSE_WAIT, &this.parts, cx);
                }
                this.own_record.close();
            });
        }
    })
    .detach();
    window.on_window_should_close(cx, move |window, cx| {
        let _ = this.update(cx, |this, cx| this.request_close(Leave::Window, window, cx));
        false
    });
}

/// The kit's title bar with its close button on `request_close`: the kit's own one removes the window at once.
pub(super) fn title_bar(this: WeakEntity<AppWindow>) -> TitleBar {
    TitleBar::new().on_close_window(move |_, window, cx| {
        let _ = this.update(cx, |this, cx| this.request_close(Leave::Window, window, cx));
    })
}

/// What the behaviour tests ask of the window's question; a normal build has none of it.
#[cfg(feature = "test-support")]
impl AppWindow {
    /// The `Dialog`'s lines (title, the files' part, the terminals' part, the button labels) while the window's question
    /// is open.
    pub fn window_question_lines(&self, cx: &App) -> Option<Vec<String>> {
        let Guard::Open(question) = &self.close else { return None };
        let words = &question.body.read(cx).words;
        let mut lines = vec![words.title.clone()];
        lines.extend(words.files.iter().cloned());
        lines.extend([&words.files_more, &words.files_settled, &words.note].into_iter().flatten().cloned());
        lines.extend(words.rows.iter().cloned());
        lines.extend(words.more.iter().chain(words.settled.iter()).cloned());
        lines.extend((!words.ends.is_empty()).then(|| words.ends.clone()));
        lines.push(words.accept.clone());
        lines.extend(words.discard.clone());
        lines.push(words.cancel.clone());
        Some(lines)
    }

    /// The label of the `Dialog`'s button that has the focus while the window's question is open.
    pub fn window_question_focus(&self, window: &Window, cx: &App) -> Option<String> {
        let Guard::Open(question) = &self.close else { return None };
        let words = &question.body.read(cx).words;
        let focused = |handle: &FocusHandle| handle.is_focused(window);
        if focused(&question.accept) {
            Some(words.accept.clone())
        } else if focused(&question.discard) {
            words.discard.clone()
        } else {
            focused(&question.cancel).then(|| words.cancel.clone())
        }
    }

    /// The tab's popover lines, as `WorkArea::tab_question_lines`.
    pub fn tab_question_lines(&self, cx: &App) -> Option<Vec<String>> {
        self.work.read(cx).tab_question_lines()
    }

    /// The tab popover's focused button, as `WorkArea::tab_question_focus`.
    pub fn tab_question_focus(&self, window: &Window, cx: &App) -> Option<String> {
        self.work.read(cx).tab_question_focus(window)
    }
}

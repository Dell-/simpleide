//! The question before every change goes back, in a `Dialog` of its own over Settings.

use std::cell::Cell as Once;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::{DialogEntrance, DialogFooter};
use gpui_kit::component::{WindowExt as _, h_flex, v_flex};
use gpui_kit::*;
use workbench::shortcuts::{Edit, Level};

use super::super::is_low;
use super::model::{self, Cell};
use super::view::muted;
use super::{Page, words};
use crate::shortcuts::Shortcuts;

const CANCEL: &str = "Cancel";

/// Held by the question's `Dialog` alone, so it is gone once that closes.
pub(super) struct Question {
    accept: FocusHandle,
    cancel: FocusHandle,
}

struct Asked {
    title: String,
    /// Per named row: its name, its keys now, its keys after.
    changes: Vec<[String; 3]>,
    more: Option<String>,
    /// What the reset leaves of the other side.
    stays: Option<String>,
    accept: String,
}

impl Page {
    pub(in super::super) fn is_asking(&self) -> bool {
        self.question.upgrade().is_some()
    }

    fn asked(&self, window: &Window, cx: &App) -> Asked {
        let limit = if is_low(window) { 4 } else { 8 };
        let system = self.model.system;
        let rows = self.model.groups.iter().flat_map(|group| &group.rows);
        let changes = rows.filter_map(|entry| {
            let (Cell::Changeable(now), Some(after)) = (&entry.cell, &entry.below) else { return None };
            Some([entry.row.name.to_owned(), model::keys_below(now, system), model::keys_below(after, system)])
        });
        let count = self.changed_count();
        let more = (count > limit).then(|| format!("and {} more", count - limit));
        let accept = format!("Reset {count} {}", if count == 1 { "Shortcut" } else { "Shortcuts" });
        let shortcuts = Shortcuts::of(cx).read(cx);
        let project = shortcuts.project_name();
        let (title, stays) = if self.side == Level::Project {
            let title = format!("Reset all shortcuts of {project} to the global keys?");
            (title, Some("The global keys stay as they are.".to_owned()))
        } else {
            let stays = match shortcuts.levels().project.rows().count() {
                0 => None,
                1 => Some(format!("The shortcut of the project {project} stays.")),
                count => Some(format!("The {count} shortcuts of the project {project} stay.")),
            };
            ("Reset all global shortcuts to the defaults?".to_owned(), stays)
        };
        Asked { title, changes: changes.take(limit).collect(), more, stays, accept }
    }

    pub(super) fn ask_reset_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The closing question gives the focus back to where it was at the opening.
        window.focus(&self.reset_all, cx);
        let question = cx
            .new(|cx| Question { accept: cx.focus_handle().tab_stop(true), cancel: cx.focus_handle().tab_stop(true) });
        self.question = question.downgrade();
        // The frame already drawn still dims Settings.
        window.observe_release(&question, cx, |_, window, _| window.refresh()).detach();
        let page = cx.weak_entity();
        let first = Once::new(true);
        let dialog = window.open_dialog(cx, move |dialog, window, cx| {
            let (accept, cancel) = {
                let question = question.read(cx);
                (question.accept.clone(), question.cancel.clone())
            };
            if first.replace(false) {
                cancel.focus(window, cx);
            }
            let Some(asked) = page.upgrade().map(|page| page.read(cx).asked(window, cx)) else { return dialog };
            let yes = {
                let page = page.clone();
                move |window: &mut Window, cx: &mut App| {
                    window.close_dialog(cx);
                    page.update(cx, |page, cx| page.reset_every_row(window, cx)).ok();
                }
            };
            let enter = {
                let (accept, yes) = (accept.clone(), yes.clone());
                move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                    if accept.is_focused(window) {
                        yes(window, cx);
                    } else {
                        window.close_dialog(cx);
                    }
                    false
                }
            };
            let button = |id: &'static str, label: String, focus: &FocusHandle| {
                Button::new(id).label(label).track_focus(focus).h(px(28.))
            };
            let accept_button = button("settings-reset-yes", asked.accept, &accept)
                .primary()
                .on_click(move |_, window, cx| yes(window, cx));
            let cancel_button = button("settings-reset-cancel", CANCEL.to_owned(), &cancel)
                .on_click(|_, window, cx| window.close_dialog(cx));
            let width = px(460.).min(window.viewport_size().width - px(32.));
            dialog
                .title(asked.title)
                .w(width)
                // 130 under the window's top: the kit moves a second dialog 16 down.
                .margin_top(px(114.))
                .entrance(DialogEntrance::None)
                .close_button(false)
                .on_ok(enter)
                .child(body(asked.changes, asked.more.into_iter().chain(asked.stays)))
                .footer(DialogFooter::new().child(accept_button).child(cancel_button))
        });
        self.question_dialog = Some(dialog);
        cx.notify();
    }

    /// Removes every line of the shown side's file for a running row of this system.
    fn reset_every_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.changed_count();
        let mut entries = self.model.groups.iter().flat_map(|group| &group.rows);
        let Some(first) = entries.find(|entry| entry.below.is_some()).map(|entry| entry.row.id) else { return };
        let side = self.side;
        let text = Shortcuts::of(cx).update(cx, |shortcuts, cx| {
            let rows = model::changes(shortcuts.levels(), side).rows();
            let edits = rows.map(|row| Edit { row: row.to_owned(), keys: None, moved: Vec::new() }).collect();
            shortcuts.change(side, edits, cx);
            words::of_side(shortcuts, side, words::all_reset(count))
        });
        self.open = None;
        self.say_changed(text, first, cx);
        window.focus(&self.undo_focus, cx);
        cx.notify();
    }

    /// The lines of `test_support::reset_question`.
    #[cfg(feature = "test-support")]
    pub(in super::super) fn question_lines(&self, window: &Window, cx: &App) -> Option<Vec<String>> {
        if !self.is_asking() {
            return None;
        }
        let asked = self.asked(window, cx);
        let changes = asked.changes.iter().map(|[name, now, after]| format!("{name} | {now} → {after}"));
        let lines = std::iter::once(asked.title).chain(changes).chain(asked.more).chain(asked.stays);
        Some(lines.chain([asked.accept, CANCEL.to_owned()]).collect())
    }

    #[cfg(feature = "test-support")]
    pub(super) fn question_focus(&self, window: &Window, cx: &App) -> Option<String> {
        let question = self.question.upgrade()?;
        let question = question.read(cx);
        if question.cancel.is_focused(window) {
            return Some(CANCEL.to_owned());
        }
        question.accept.is_focused(window).then(|| self.asked(window, cx).accept)
    }
}

fn body(changes: Vec<[String; 3]>, after: impl Iterator<Item = String>) -> Div {
    let lines = changes.into_iter().map(|[name, now, after]| {
        let keys = || div().w(px(120.)).flex_none();
        h_flex()
            .items_start()
            .gap(px(8.))
            .child(div().flex_1().min_w_0().child(name))
            .child(keys().child(muted(now)))
            .child(muted("→"))
            .child(keys().child(after))
    });
    v_flex().text_size(px(13.)).line_height(px(19.)).gap(px(6.)).children(lines).children(after.map(muted))
}

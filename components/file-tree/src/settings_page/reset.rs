//! The question of Reset All, in a `Dialog` of its own over Settings.

use std::cell::Cell;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::{DialogEntrance, DialogFooter};
use gpui_kit::component::{WindowExt as _, v_flex};
use gpui_kit::*;

use super::Page;
use crate::page_look::muted;

/// Held by the question's `Dialog` alone, so it is gone once that closes.
pub(super) struct Question {
    accept: FocusHandle,
    cancel: FocusHandle,
}

impl Page {
    pub(super) fn is_asking(&self) -> bool {
        self.question.upgrade().is_some()
    }

    pub(super) fn close_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(dialog) = self.question_dialog.take().filter(|_| self.is_asking()) {
            window.close_dialog_by_id(dialog, cx);
        }
    }

    pub(super) fn reset_label(&self) -> &'static str {
        if self.is_project() { "Reset All to Global…" } else { "Reset All to Defaults…" }
    }

    /// The question and what it would do.
    pub(super) fn asked(&self, cx: &App) -> Option<(String, Vec<String>)> {
        let title = if self.is_project() {
            format!("Reset what {} hides to the global list?", self.project)
        } else {
            "Reset the hidden files to the defaults?".to_owned()
        };
        self.reset_to(cx).map(|(_, says)| (title, says))
    }

    pub(super) fn ask_reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The closing question gives the focus back to where it was at the opening.
        let opener = self.stop("tree-list-reset", cx);
        window.focus(&opener, cx);
        let question =
            cx.new(|cx| Question { accept: cx.focus_handle().tab_stop(true), cancel: cx.focus_handle().tab_stop(true) });
        self.question = question.downgrade();
        // The frame already drawn still dims Settings.
        window.observe_release(&question, cx, |_, window, _| window.refresh()).detach();
        let page = cx.weak_entity();
        let first = Cell::new(true);
        let dialog = window.open_dialog(cx, move |dialog, window, cx| {
            let (accept, cancel) = {
                let question = question.read(cx);
                (question.accept.clone(), question.cancel.clone())
            };
            if first.replace(false) {
                cancel.focus(window, cx);
            }
            let Some((title, says)) = page.upgrade().and_then(|page| page.read(cx).asked(cx)) else { return dialog };
            let yes = {
                let page = page.clone();
                move |window: &mut Window, cx: &mut App| {
                    window.close_dialog(cx);
                    page.update(cx, |page, cx| page.reset(window, cx)).ok();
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
            let button = |id: &'static str, label: &'static str, focus: &FocusHandle| {
                Button::new(id).label(label).track_focus(focus).h(px(28.))
            };
            let accept = button("tree-reset-yes", "Reset All", &accept)
                .primary()
                .on_click(move |_, window, cx| yes(window, cx));
            let cancel =
                button("tree-reset-cancel", "Cancel", &cancel).on_click(|_, window, cx| window.close_dialog(cx));
            let says = v_flex().text_size(px(13.)).line_height(px(19.)).gap(px(6.)).children(says.into_iter().map(muted));
            dialog
                .title(title)
                .w(px(460.).min(window.viewport_size().width - px(32.)))
                // 130 under the window's top: the kit moves a second dialog 16 down.
                .margin_top(px(114.))
                .entrance(DialogEntrance::None)
                .close_button(false)
                .on_ok(enter)
                .child(says)
                .footer(DialogFooter::new().child(accept).child(cancel))
        });
        self.question_dialog = Some(dialog);
        cx.notify();
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((after, _)) = self.reset_to(cx) {
            let says = if self.is_project() {
                format!("What {} hides is as in Global again.", self.project)
            } else {
                "The hidden files are the default ones again.".to_owned()
            };
            self.adding = None;
            self.change(after, says, cx);
        }
        window.focus(&self.undo, cx);
        cx.notify();
    }
}

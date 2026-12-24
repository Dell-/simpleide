//! The user's own changes of a proposed text. It is edited in the kit's editor, in the place of the two sides. Accept
//! is not there meanwhile: only a text shown beside the file can be accepted.

use std::sync::Arc;

use editor::file::{self, Endings};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::Size;
use gpui_kit::component::input::{Editor, EditorState, TabSize};
use gpui_kit::*;

use super::{ChangeView, Notice, Read, read};
use crate::text_item::{TAB_WIDTH, surface};
use crate::{diff_view, documents, highlighter, hold};

pub(super) struct Edit {
    state: Entity<EditorState>,
    /// The line ends the text came with; the editor holds a CRLF text with `\n`, like the text tabs.
    endings: Endings,
    /// The two sides are being made of the edited text.
    ending: Option<Task<()>>,
}

impl Edit {
    pub(super) fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.state.read(cx).focus_handle(cx)
    }

    pub(super) fn is_ending(&self) -> bool {
        self.ending.is_some()
    }

    /// The two sides are no longer waited for.
    pub(super) fn stay(&mut self) {
        self.ending = None;
    }

    pub(super) fn view(&self) -> impl IntoElement + use<> {
        let state = self.state.clone();
        let menu_of = self.state.clone();
        let editor = Editor::new(&self.state)
            .gutter_style(surface::line_numbers())
            .bordered(false)
            // What is typed while the sides are made would be lost.
            .readonly(self.is_ending())
            .with_size(Size::XSmall)
            .text_size(px(theme::EDITOR_TEXT_SIZE))
            .line_height(px(theme::EDITOR_LINE_HEIGHT))
            .on_paste(move |item, window, cx| {
                // A very long line that does not wrap stops the window.
                if item.text().is_some_and(|text| surface::wraps_with(&state, &text, cx)) {
                    state.update(cx, |state, cx| state.set_soft_wrap(true, window, cx));
                }
                false
            })
            .context_menu(move |menu, _, cx| crate::text_menu::clipboard(menu, &menu_of, cx))
            .size_full();
        div().id("change-editor").test_support().flex_1().min_h_0().child(editor)
    }

    pub(super) fn text(&self, cx: &App) -> String {
        let text = self.state.read(cx).value();
        if self.endings == Endings::Crlf { file::with_crlf(&text) } else { text.to_string() }
    }
}

impl ChangeView {
    pub(super) fn start_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_locked(cx) || self.edit.is_some() {
            return;
        }
        let (text, endings) = file::split_endings(self.text.to_string());
        let tab = TabSize { tab_size: TAB_WIDTH, hard_tabs: false };
        let wrap = file::wraps(&text);
        let state = cx.new(|cx| EditorState::new(window, cx).searchable(false).soft_wrap(wrap).tab_size(tab));
        state.update(cx, |state, cx| {
            if let Some(picked) = self.picked {
                state.set_highlighter_factory(highlighter::factory(picked), cx);
                state.set_highlighter(picked.name(), cx);
            }
            state.set_value(text, window, cx);
            state.set_scrollbar_renderer(Some(surface::sliders()));
            surface::set_colors(state, cx);
        });
        state.read(cx).focus_handle(cx).focus(window, cx);
        self.edit = Some(Edit { state, endings, ending: None });
        // An Accept Anyway pressed for the text before is not one for the text to come.
        if self.notice == Notice::Unsaved {
            self.notice = Notice::Asking;
        }
        cx.notify();
    }

    /// Shows the edited text beside the file. The file must still be the one the user was asked about.
    pub(super) fn end_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A press can come before the draw that takes the button away.
        if !self.asks() {
            return;
        }
        let Some(edit) = self.edit.as_mut().filter(|edit| !edit.is_ending()) else { return };
        let new: Arc<str> = edit.text(cx).into();
        let (path, picked, text) = (self.path.clone(), self.picked, new.clone());
        let name = documents::file_name(&path);
        let held = hold::gate(hold::Step::Patch, cx);
        edit.ending = Some(cx.spawn_in(window, async move |this, cx| {
            let made = cx.background_spawn(async move {
                let made = read(&path, &text, &name, picked);
                held.await;
                made
            });
            let made = made.await;
            let _ = this.update_in(cx, |this, window, cx| this.show_edited(new, made, window, cx));
        }));
        cx.notify();
    }

    fn show_edited(&mut self, new: Arc<str>, made: Option<Read>, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let Some(edit) = &mut self.edit else { return };
        edit.ending = None;
        match made {
            Some(made) if made.base.is_same(&self.base) && made.target == self.target => {
                let had_keys = edit.focus_handle(cx).is_focused(window);
                self.text = new;
                self.diff = diff_view::state(made.files, self.picked, cx);
                self.marked = made.marked;
                self.line_ends = made.line_ends;
                self.edit = None;
                self.notice = Notice::Asking;
                self.round += 1;
                self.relocked = true;
                if had_keys {
                    self.diff.focus_handle(cx).focus(window, cx);
                }
                // The file may have changed since it was read.
                self.look_at_disk(cx);
            }
            Some(_) => self.notice = Notice::Old,
            // The disk decides which of the two it is.
            None => {
                self.notice = Notice::NotShown;
                self.look_at_disk(cx);
            }
        }
    }
}

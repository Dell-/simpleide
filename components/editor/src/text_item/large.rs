//! A tab of a file too large for the editor: the large view in the editor's place.

use editor::file::LargeReason;
use gpui_kit::*;

use super::reveal::Reveal;
use super::{Content, NextMatch, PreviousMatch, TextView};
use crate::documents;
use crate::large_item::{LargeView, keys};
use crate::notice_bar::loading_at_the_top;

/// What a tab of a file too large for the editor shows in the editor's place.
pub(super) struct Large {
    pub(super) view: Entity<LargeView>,
    pub(super) reason: LargeReason,
    pub(super) bytes: u64,
    pub(super) copy_cut: bool,
}

impl TextView {
    pub(crate) fn load_large(&mut self, reason: LargeReason, bytes: u64, cx: &mut Context<Self>) {
        let (path, setup, ports) = (self.shared.clone(), documents::large_setup(cx), self.ports.clone());
        // Inside the tab's focus, so that the find bar beside the view is the tab's and has none of the view's keys.
        let focus = cx.focus_handle();
        let view = cx.new(|cx| LargeView::new(path, bytes, setup, ports, focus, cx));
        // Asked for while the tab was loading.
        if let Some(Reveal::Place { at, .. }) = self.reveal.take() {
            view.update(cx, |view, cx| view.reveal(at, cx));
        }
        self.subscriptions.push(cx.observe(&view, Self::follow_large));
        self.content = Content::Large(Large { view, reason, bytes, copy_cut: false });
        // The file may have changed since it was found large.
        self.look_at_disk(cx);
        cx.notify();
    }

    pub(super) fn render_large(&self, large: &Large, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let view = large.view.read(cx);
        let (reading, bar, focus) = (view.reading(), view.shown_bar(), view.focus_handle());
        // The frame focuses the tab's handle; the keys go to the view.
        if self.focus.is_focused(window) {
            focus.focus(window, cx);
        }
        let rows = keys::with_keys(div().track_focus(&focus), &large.view);
        let (next, previous) = (large.view.clone(), large.view.clone());
        div()
            .id("large-item")
            .track_focus(&self.focus)
            // Here and not on the rows: the find bar's field is beside them.
            .on_action(move |_: &NextMatch, _, cx| next.update(cx, |view, _| view.step(true)))
            .on_action(move |_: &PreviousMatch, _, cx| previous.update(cx, |view, _| view.step(false)))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .children(self.notice())
            .children(bar)
            .child(rows.flex_1().min_h_0().child(large.view.clone()))
            .children(reading.then(|| loading_at_the_top("large-loading")))
            .into_any_element()
    }
}

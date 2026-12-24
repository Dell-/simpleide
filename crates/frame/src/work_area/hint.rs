//! The hint popover of a kind whose icon makes no item (the Editor): the focus moves to the side view and a
//! text-only popover opens above the icon. It closes at the next click anywhere, on Escape, and when the focus leaves
//! the side view.

use gpui_kit::*;
use layout::KindId;
use theme::popup;

use super::WorkArea;
use crate::kind_strip::{ICON_WIDTH, STRIP_HEIGHT, STRIP_PADDING};

const WIDTH: f32 = 300.;
const GAP: f32 = 6.;

pub(super) struct Hint {
    kind: KindId,
    text: &'static str,
    /// The focus was seen in the side view: a later focus elsewhere closes the hint.
    armed: bool,
}

/// What the side view gives the hint: whether one is registered, and the handle that focuses it (none until a folder
/// opens, and after it is gone).
pub(super) struct Side {
    pub(super) registered: bool,
    focus: Option<FocusHandle>,
}

impl Side {
    pub(super) fn new(registered: bool) -> Self {
        Self { registered, focus: None }
    }
}

impl WorkArea {
    pub fn set_side_focus(&mut self, focus: Option<FocusHandle>) {
        self.side.focus = focus;
    }

    pub(super) fn open_hint(&mut self, kind: KindId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.kinds.get(kind).hint(self.side.registered) else { return };
        if let Some(focus) = &self.side.focus {
            window.focus(focus, cx);
        }
        self.refocus = false;
        self.list_closed_at = None;
        self.hint = Some(Hint { kind, text, armed: false });
    }

    fn close_hint(&mut self, cx: &mut Context<Self>) {
        self.hint = None;
        cx.notify();
    }

    /// Escape closes the hint wherever the focus is (the window hands every key down to it first).
    pub fn escape(&mut self, cx: &mut Context<Self>) {
        if self.hint.is_some() {
            self.close_hint(cx);
        }
    }

    /// The focus leaving the side view closes the hint, once it has been seen there.
    pub(super) fn sync_hint(&mut self, window: &Window, cx: &App) {
        let (Some(hint), Some(side)) = (&mut self.hint, &self.side.focus) else { return };
        if side.contains_focused(window, cx) {
            hint.armed = true;
        } else if hint.armed {
            self.hint = None;
        }
    }

    #[cfg(feature = "test-support")]
    pub fn hint_text(&self) -> Option<&'static str> {
        self.hint.as_ref().map(|hint| hint.text)
    }

    pub(super) fn hint_view(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let hint = self.hint.as_ref()?;
        Some(
            popup::frame(div())
                .id("kind-hint")
                .test_support()
                .occlude()
                .absolute()
                .bottom(px(STRIP_HEIGHT + GAP))
                .left(px(STRIP_PADDING + ICON_WIDTH * hint.kind.0 as f32))
                .w(px(WIDTH))
                .p(px(8.))
                .text_size(px(13.))
                .text_color(rgb(theme::FG))
                .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.list_closed_at = Some(event.position);
                    this.close_hint(cx);
                }))
                .child(hint.text),
        )
    }
}

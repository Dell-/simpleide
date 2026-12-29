//! The line beside the side bar: dragged to change the side bar's width.

use super::*;

pub(super) const SIDEBAR_GAP: f32 = 5.;

impl AppWindow {
    pub(super) fn side_line(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .id("side-divider")
            .test_support()
            .w(px(SIDEBAR_GAP))
            .ml(px(-SIDEBAR_GAP))
            .h_full()
            .flex_none()
            .cursor_col_resize()
            .when(self.side_drag, |d| d.bg(rgb(theme::ACCENT)))
            .hover(|d| d.bg(rgb(theme::ACCENT)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    this.side_drag = true;
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
    }

    /// The pointer drags the held line wherever it goes, as a divider of the work area: listened for in every frame,
    /// in the capture phase and by the window itself, so a release is heard right after the press, outside the window
    /// and over what covers it.
    pub(super) fn follow_side_line(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.entity();
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let moved = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.capture() {
                        moved.update(cx, |this, cx| this.drag_side_line(event, window, cx));
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() && event.button == MouseButton::Left {
                        this.update(cx, |this, cx| this.drop_side_line(cx));
                    }
                });
            },
        )
        .absolute()
    }

    fn drag_side_line(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        if !self.side_drag {
            return;
        }
        // A release the window never saw.
        if event.pressed_button != Some(MouseButton::Left) {
            return self.drop_side_line(cx);
        }
        let most = (f32::from(window.viewport_size().width) - 300. - theme::PANEL_EDGE_INSET).max(160.);
        self.side_width = f32::from(event.position.x).clamp(160., most);
        cx.notify();
    }

    fn drop_side_line(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.side_drag) {
            cx.notify();
        }
    }
}

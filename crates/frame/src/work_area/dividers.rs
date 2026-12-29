//! The dividers between the panels: drawn from `layout::geometry`, dragged to move share between their two
//! neighbours, a double click makes the shares equal. A divider of a split that overflows is inert.

use std::time::Duration;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use layout::geometry::PlacedDivider;
use layout::{Axis, Divider};

use super::WorkArea;

/// The width of the pointer's target round the 1 px line.
const HIT: f32 = 6.;
const DRAGGED_LINE: f32 = 4.;
/// The pointer rests this long on a divider before it lights.
const HOVER_DELAY: Duration = Duration::from_millis(300);

/// A divider being dragged: which one, and how far the pointer was from its line when it was grabbed.
pub(super) struct Drag {
    divider: Divider,
    grab: f32,
}

impl WorkArea {
    pub(crate) fn is_divider_dragged(&self) -> bool {
        self.drag.is_some()
    }

    pub(super) fn divider(&self, n: usize, placed: &PlacedDivider, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let line = placed.line;
        let (x, y, w, h) = match placed.axis {
            Axis::Row => (line.x + line.w / 2. - HIT / 2., line.y, HIT, line.h),
            Axis::Column => (line.x, line.y + line.h / 2. - HIT / 2., line.w, HIT),
        };
        let dragged = self.drag.as_ref().is_some_and(|drag| drag.divider == placed.divider);
        let lit = dragged || self.lit_divider == Some(n);
        let thickness = if lit { DRAGGED_LINE } else { 1. };
        let colour = if lit { theme::ACCENT } else { theme::BORDER };
        let down = placed.clone();
        div()
            .id(("divider", n as u32))
            .test_support()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .flex()
            .items_center()
            .justify_center()
            .child(match placed.axis {
                Axis::Row => div().w(px(thickness)).h_full().bg(rgb(colour)),
                Axis::Column => div().h(px(thickness)).w_full().bg(rgb(colour)),
            })
            .when(!placed.is_inert(), |zone| {
                let zone = match placed.axis {
                    Axis::Row => zone.cursor_col_resize(),
                    Axis::Column => zone.cursor_row_resize(),
                };
                zone.on_hover(cx.listener(move |this, hovered: &bool, _, cx| this.hover_divider(n, *hovered, cx)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| this.grab(&down, event, cx)),
                    )
            })
    }

    /// The divider lights after the pointer rested on it for `HOVER_DELAY`, and goes out when it leaves.
    fn hover_divider(&mut self, n: usize, hovered: bool, cx: &mut Context<Self>) {
        if !hovered {
            if self.hover_timer.take().is_some() || self.lit_divider == Some(n) {
                self.lit_divider = None;
                cx.notify();
            }
            return;
        }
        self.hover_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HOVER_DELAY).await;
            this.update(cx, |work, cx| {
                work.lit_divider = Some(n);
                cx.notify();
            })
            .ok();
        }));
    }

    /// The pointer's place along the split's axis, in the field's own coordinates.
    fn along(&self, axis: Axis, position: Point<Pixels>) -> f32 {
        match axis {
            Axis::Row => f32::from(position.x - self.field.origin.x),
            Axis::Column => f32::from(position.y - self.field.origin.y),
        }
    }

    fn grab(&mut self, placed: &PlacedDivider, event: &MouseDownEvent, cx: &mut Context<Self>) {
        // The target overlaps the terminals' edges: the press is the divider's, not a terminal's.
        cx.stop_propagation();
        if event.click_count >= 2 {
            self.layout.equalize(&placed.divider.path);
        } else {
            let line = match placed.axis {
                Axis::Row => placed.line.x,
                Axis::Column => placed.line.y,
            };
            self.drag =
                Some(Drag { divider: placed.divider.clone(), grab: self.along(placed.axis, event.position) - line });
        }
        cx.notify();
    }

    fn drag_to(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = &self.drag else { return };
        let placement = self.placement();
        let Some(placed) = placement.dividers.iter().find(|d| d.divider == drag.divider) else { return };
        let delta = placed.shift(self.along(placed.axis, position) - drag.grab);
        self.layout.resize(&placed.divider, delta);
        cx.notify();
    }

    fn drop_divider(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            cx.notify();
        }
    }
}

/// The pointer drags the held divider wherever it goes, also outside the field. Listened for in every frame, so a
/// release right after the press is heard, and in the capture phase, so nothing under the pointer keeps it back.
pub(super) fn follow_pointer(work: &Entity<WorkArea>, window: &mut Window) {
    let moved = work.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase.capture() {
            moved.update(cx, |work, cx| match event.pressed_button {
                Some(MouseButton::Left) => work.drag_to(event.position, cx),
                // A release the window never saw.
                _ => work.drop_divider(cx),
            });
        }
    });
    let released = work.clone();
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase.capture() && event.button == MouseButton::Left {
            released.update(cx, |work, cx| work.drop_divider(cx));
        }
    });
}

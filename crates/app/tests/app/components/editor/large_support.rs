//! The helpers of the tests of the large view's scrolling, keys and jumps.

use editor_component::test_support::{DrawnRow, LargeDrawn, Thumb};
use gpui_kit::{MouseButton, Pixels, ScrollDelta, ScrollEvent, VisualTestContext, point};

use super::large::{CAP, Probe};
use super::*;

pub(super) const SMALL_BLOCK: usize = 1024;
/// One notch of a wheel: the platform counts it as three lines.
pub(super) const NOTCH_DOWN: (f32, f32) = (0., -3.);

impl Fixture {
    pub(super) fn window_context(&self, cx: &mut TestAppContext) -> VisualTestContext {
        VisualTestContext::from_window(self.window.into(), cx)
    }

    pub(super) fn large_top(&self, cx: &mut TestAppContext) -> u64 {
        let view = self.large(cx).expect("a large view");
        cx.update(|cx| view.read(cx).top())
    }

    pub(super) fn thumb(&self, cx: &mut TestAppContext) -> Thumb {
        let view = self.large(cx).expect("a large view");
        cx.update(|cx| view.read(cx).thumb())
    }

    pub(super) fn wheel(&self, (x, y): (f32, f32), cx: &mut TestAppContext) {
        let position = self.large_drawn(cx).area.center();
        let delta = ScrollDelta::Lines(point(x, y));
        self.window_context(cx).simulate_event(ScrollEvent { position, delta, ..Default::default() });
        cx.run_until_parked();
        self.frame(cx);
    }

    pub(super) fn view_key(&self, key: &'static str, cx: &mut TestAppContext) {
        self.type_key(key, None, cx);
    }

    pub(super) fn drag(&self, from: (Pixels, Pixels), to: (Pixels, Pixels), cx: &mut TestAppContext) {
        let mut window = self.window_context(cx);
        let (from, to) = (point(from.0, from.1), point(to.0, to.1));
        window.simulate_mouse_move(from, None, Default::default());
        self.frame(cx);
        window.simulate_mouse_down(from, MouseButton::Left, Default::default());
        window.simulate_mouse_move(to, Some(MouseButton::Left), Default::default());
        window.simulate_mouse_up(to, MouseButton::Left, Default::default());
        cx.run_until_parked();
        self.frame(cx);
    }

    pub(super) fn wait_for_top(&self, byte: u64, cx: &mut TestAppContext) {
        self.wait_within(CAP, &format!("the row at byte {byte} at the top"), cx, |app, cx| app.large_top(cx) == byte);
        self.frame(cx);
    }

    pub(super) fn wait_for_first(&self, number: u64, cx: &mut TestAppContext) {
        self.wait_within(CAP, &format!("line {number} at the top"), cx, |app, cx| {
            app.large_drawn(cx).rows.first().is_some_and(|row| row.number == Some(number))
        });
        self.frame(cx);
    }

    pub(super) fn wait_for_row(&self, what: &str, cx: &mut TestAppContext, found: impl Fn(&DrawnRow) -> bool) -> LargeDrawn {
        self.wait_within(CAP, what, cx, |app, cx| app.large_drawn(cx).rows.iter().any(&found));
        self.frame(cx);
        self.large_drawn(cx)
    }

    /// The rows that fit wholly in the view.
    pub(super) fn full(&self, cx: &mut TestAppContext) -> u64 {
        (f32::from(self.large_drawn(cx).area.size.height) / theme::EDITOR_LINE_HEIGHT).floor() as u64
    }
}

/// Lets the held read at `at` pass and holds the next block: the thread answers what was asked in between.
pub(super) fn step(probe: &Probe, at: u64) {
    probe.hold(at + SMALL_BLOCK as u64, 0);
    probe.release(at);
}

pub(super) fn share(part: u64, whole: u64) -> f64 {
    part as f64 / whole as f64
}

pub(super) fn close(thumb: Thumb, position: f64, size: f64) {
    assert!(
        (thumb.position - position).abs() < 1e-9 && (thumb.size - size).abs() < 1e-9,
        "{thumb:?}, expected {position} and {size}"
    );
}

/// The row numbered `number` stands within a row of the middle of the view.
pub(super) fn in_the_middle(drawn: &LargeDrawn, number: u64) {
    let row = drawn.rows.iter().find(|row| row.number == Some(number)).expect("the line is shown");
    let off = f32::from(row.bounds.center().y - drawn.area.center().y).abs();
    assert!(off <= theme::EDITOR_LINE_HEIGHT, "{off} px from the middle");
}

/// Where the last shaped row `row` ends.
pub(super) fn right_end(drawn: &LargeDrawn, row: usize) -> Pixels {
    drawn.text_x - drawn.scroll_x + drawn.rows[row].width
}

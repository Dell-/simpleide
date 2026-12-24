//! The lines between the panels and beside the side bar let go of the pointer with the button, also when the
//! window hears of the release late or never.

use gpui_kit::{MouseDownEvent, MouseUpEvent, Pixels, PlatformInput, Point};

use super::*;

const LINES: [&str; 2] = ["side", "panels"];

/// Two Terminal panels side by side, and the first one's id.
fn two_panels(cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture, u32) {
    let (guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    app.split(first, cx);
    (guard, app, first)
}

impl Fixture {
    fn line_at(&self, line: &str, cx: &mut TestAppContext) -> Point<Pixels> {
        let r = match line {
            "side" => self.rect("side-divider", cx),
            _ => self.rect(("divider", 0u32), cx),
        };
        point(px(r.0 + r.2 / 2.), px(r.1 + r.3 / 2.))
    }

    fn move_to(&self, at: Point<Pixels>, held: Option<MouseButton>, cx: &mut TestAppContext) {
        VisualTestContext::from_window(self.window.into(), cx).simulate_mouse_move(at, held, Modifiers::default());
        cx.run_until_parked();
        self.frame(cx);
    }
}

fn right_of(at: Point<Pixels>, dx: f32) -> Point<Pixels> {
    point(at.x + px(dx), at.y)
}

// Bug caught: only the release event ended the drag, so a release the window never saw (another window took it, the
// pointer left) glued the line to the pointer.
#[gpui_kit::test]
fn a_line_whose_release_was_not_seen_does_not_follow_the_pointer(cx: &mut TestAppContext) {
    let (_guard, app, _) = two_panels(cx);
    for line in LINES {
        let from = app.line_at(line, cx);
        let mut pointer = VisualTestContext::from_window(app.window.into(), cx);
        pointer.simulate_mouse_move(from, None, Modifiers::default());
        pointer.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        app.move_to(right_of(from, 40.), Some(MouseButton::Left), cx);
        let dragged = app.line_at(line, cx);
        assert!((f32::from(dragged.x - from.x) - 40.).abs() < 3., "{line}: it follows: {from:?} {dragged:?}");
        app.move_to(right_of(from, 90.), None, cx);
        assert_eq!(app.line_at(line, cx), dragged, "{line}: no button is down");
        app.move_to(right_of(from, 120.), Some(MouseButton::Left), cx);
        assert_eq!(app.line_at(line, cx), dragged, "{line}: a later press elsewhere is not the line's");
        VisualTestContext::from_window(app.window.into(), cx).simulate_mouse_up(
            right_of(from, 120.),
            MouseButton::Left,
            Modifiers::default(),
        );
    }
}

// Bug caught: the release was listened for only from the next drawn frame on, so a quick press and release left the
// line held, and lit.
#[gpui_kit::test]
fn a_press_and_release_before_the_next_frame_leaves_no_line_held(cx: &mut TestAppContext) {
    let (_guard, app, first) = two_panels(cx);
    for line in LINES {
        let from = app.line_at(line, cx);
        app.move_to(from, None, cx);
        cx.update_window(app.window.into(), |_, window, cx| {
            let button = MouseButton::Left;
            let down = MouseDownEvent { button, position: from, click_count: 1, ..Default::default() };
            let up = MouseUpEvent { button, position: from, click_count: 1, ..Default::default() };
            window.dispatch_event(PlatformInput::MouseDown(down), cx);
            window.dispatch_event(PlatformInput::MouseUp(up), cx);
        })
        .unwrap();
        cx.run_until_parked();
        app.frame(cx);
        // A selection in the terminal: the button is down, but not on the line.
        let r = app.panel_rect(first, cx);
        app.move_to(point(px(r.0 + r.2 / 2.), px(r.1 + r.3 / 2.)), Some(MouseButton::Left), cx);
        assert_eq!(app.line_at(line, cx), from, "{line}: released, so it stays");
    }
}

// Bug caught: the release was heard only with the pointer over the window's own area, not past its edge and not over a
// toast, which keeps the pointer from everything under it.
#[gpui_kit::test]
fn a_release_outside_the_window_or_over_a_toast_ends_the_drag(cx: &mut TestAppContext) {
    let (_guard, app, _) = two_panels(cx);
    let notice = contract::Notice {
        title: "A toast".into(),
        detail: String::new(),
        path: None,
        detail_path: None,
        tone: contract::Tone::Error,
        actions: vec![],
    };
    let ports = app.ports(cx);
    cx.update(|cx| ports.notices.post(notice, cx));
    app.frame(cx);
    let toast = app.bounds_of(("toast-icon", 0usize), cx).center();
    // The side bar last: at its widest the panels are at their least width and their line does not move.
    for line in ["panels", "side"] {
        for end in [point(px(-30.), px(300.)), toast] {
            let from = app.line_at(line, cx);
            let mut pointer = VisualTestContext::from_window(app.window.into(), cx);
            pointer.simulate_mouse_move(from, None, Modifiers::default());
            pointer.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
            app.move_to(end, Some(MouseButton::Left), cx);
            let dragged = app.line_at(line, cx);
            assert_ne!(dragged, from, "{line}: it follows to {end:?}");
            VisualTestContext::from_window(app.window.into(), cx).simulate_mouse_up(
                end,
                MouseButton::Left,
                Modifiers::default(),
            );
            // A move without a button would end the drag by itself and hide the bug.
            app.move_to(point(px(500.), px(300.)), Some(MouseButton::Left), cx);
            assert_eq!(app.line_at(line, cx), dragged, "{line}: released at {end:?}");
        }
    }
}

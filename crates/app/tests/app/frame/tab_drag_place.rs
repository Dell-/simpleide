//! Where a dragged tab lands and what of it is drawn.

use contract::Opening;
use gpui_kit::{Bounds, MouseDownEvent, MouseUpEvent, Pixels, Point, rgb};

use super::layout_keep::ALL;
use super::tab_drag::{Half, text_files};
use super::*;

const SHELLS: [&str; 4] = ["sh 1", "sh 2", "sh 3", "sh 4"];
/// 80 px and 200 px, the least and the most a tab takes.
const SHORT: &str = "a.txt";
const WIDE: &str = "a_very_long_file_name_that_fills_the_widest_tab.txt";

/// `sh 1` to `sh {count}` in one panel of a window `width` wide, the last active.
fn terminals(count: usize, width: f32, cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture, u32) {
    let (guard, folder) = dir();
    let app = open_sized(cx, size(px(width), px(800.)), Some(&folder), "/bin/sh", None);
    for _ in 1..count {
        app.click("new-terminal", cx);
    }
    app.frame(cx);
    let panel = app.panels(cx)[0].id;
    (guard, app, panel)
}

/// Editor tabs of `names`, in this order, in their own panel.
fn files(names: &[&str], cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture, u32) {
    let (guard, folder) = text_files(names);
    let app = open_list(cx, ALL, Some(&folder));
    let count = names.len();
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == count);
    for (n, name) in names.iter().enumerate() {
        app.open_file(folder.join(name).to_str().unwrap(), Opening::Keep, cx);
        app.wait_until("the tab", cx, |a, cx| a.panels(cx).iter().map(|p| p.tabs.len()).sum::<usize>() == n + 2);
    }
    app.frame(cx);
    let panel = app.panel_with(names[0], cx).id;
    (guard, app, panel)
}

fn beside(at: Point<Pixels>, x: f32) -> Point<Pixels> {
    point(at.x + px(x), at.y)
}

fn visible(app: &Fixture, id: impl Into<ElementId>, cx: &mut TestAppContext) -> bool {
    let id = id.into();
    cx.update_window(app.window.into(), |_, window, _| window.find(id).visible()).unwrap()
}

fn face_visible(app: &Fixture, name: &str, cx: &mut TestAppContext) -> bool {
    let id = app.numbered("tab-face", name, cx);
    visible(app, id, cx)
}

fn face(app: &Fixture, name: &str, cx: &mut TestAppContext) -> Bounds<Pixels> {
    app.face_bounds(name, cx)
}

// Breaks (bug): the held tab's middle is compared with the neighbour's: between unequal widths the room comes late, and
// a wide tab never reaches the place of a narrow one at an end.
#[gpui_kit::test]
fn a_neighbour_of_another_width_gives_way_at_its_middle(cx: &mut TestAppContext) {
    let (_guard, app, panel) = files(&[SHORT, WIDE], cx);
    assert!(app.width(WIDE, cx) > 2. * app.width(SHORT, cx), "the tabs differ in width");
    let mut order = [SHORT, WIDE];
    for (held, other) in [(SHORT, WIDE), (SHORT, WIDE), (WIDE, SHORT), (WIDE, SHORT)] {
        let (own, them) = (app.tab_bounds(held, cx), app.tab_bounds(other, cx));
        let toward: f32 = if them.left() > own.left() { 1. } else { -1. };
        // Where the pointer, holding the tab by its centre, has the leading edge on the other's middle.
        let edge = point(them.center().x - own.size.width / 2. * toward, them.center().y);
        app.drag_press(own.center(), cx);
        app.drag_move(beside(edge, -toward), cx);
        app.slides_end(cx);
        app.assert_home(&[other], &format!("{held} 1 px short of the middle"), cx);
        app.drag_move(beside(edge, toward), cx);
        app.slides_end(cx);
        let (shift, width) = (app.shift(other, cx), f32::from(own.size.width));
        assert!((shift + toward * width).abs() < 1., "{held} 1 px past the middle: {other} stands {shift} aside");
        app.drag_release(beside(edge, toward), cx);
        app.slides_end(cx);
        order.swap(0, 1);
        assert_eq!(app.order(panel, cx), order, "{held}");
    }
}

// Breaks (bug): a room away from the held tab.
#[gpui_kit::test]
fn the_room_is_never_more_than_half_a_neighbour_from_the_held_tab(cx: &mut TestAppContext) {
    let names = [SHORT, WIDE, "b.txt"];
    let (_guard, app, _) = files(&names, cx);
    for (from, held) in [(0, SHORT), (1, WIDE)] {
        let widest = names.iter().filter(|name| **name != held).map(|name| app.width(name, cx)).fold(0., f32::max);
        let own = app.tab_bounds(held, cx);
        let grip = point(own.left() + own.size.width * 0.1, own.center().y);
        let first = f32::from(app.tab_bounds(names[0], cx).left());
        let tabs: f32 = names.iter().map(|name| app.width(name, cx)).sum();
        app.drag_press(grip, cx);
        for step in 0..=((tabs - f32::from(own.size.width)) / 5.) as i32 {
            app.drag_move(beside(grip, 5. * step as f32 - (f32::from(own.left()) - first)), cx);
            app.slides_end(cx);
            let mut room = first;
            for (n, name) in names.iter().enumerate() {
                let shift = app.shift(name, cx);
                if n != from && ((n < from && shift.abs() < 0.5) || (n > from && shift < -0.5)) {
                    room += app.width(name, cx);
                }
            }
            let away = (app.face_x(held, cx) - room).abs();
            assert!(away <= widest / 2. + 1., "{held}, step {step}: {away} px from the room");
        }
        app.press_key("escape", cx);
        app.drag_release(grip, cx);
        app.slides_end(cx);
    }
}

// Breaks (bug): the place is still read from the pointer, so it depends on where the tab was taken.
#[gpui_kit::test]
fn the_place_does_not_depend_on_where_the_tab_is_gripped(cx: &mut TestAppContext) {
    for share in [0.15, 0.45] {
        let (_guard, app, panel) = terminals(4, 1280., cx);
        let own = app.tab_bounds("sh 1", cx);
        let grip = point(own.left() + own.size.width * share, own.center().y);
        let to = beside(grip, f32::from(own.size.width) * 0.9);
        app.drag_press(grip, cx);
        app.drag_move(to, cx);
        app.drag_release(to, cx);
        assert_eq!(app.order(panel, cx), ["sh 2", "sh 1", "sh 3", "sh 4"], "gripped at {share}");
    }
}

// Breaks (bug): a release over + drops after the last tab, also while some are scrolled out there.
#[gpui_kit::test]
fn a_release_over_plus_in_a_scrolled_strip_lands_in_the_room_that_is_seen(cx: &mut TestAppContext) {
    let (_guard, app, panel) = terminals(12, 640., cx);
    let strip = app.drag_bounds("tabs", cx);
    let left = point(strip.left() + px(4.), strip.center().y);
    app.drag_hold("sh 12", left, cx);
    app.scroll_steps_until(cx, |a, cx| a.tab_bounds("sh 1", cx).left() >= strip.left());
    app.drag_release(left, cx);
    app.slides_end(cx);

    let plus = app.drag_bounds("new-terminal", cx).center();
    app.drag_hold("sh 12", plus, cx);
    for _ in 0..3 {
        app.pass(Duration::from_millis(16), cx);
    }
    let right = face(&app, "sh 12", cx).right();
    let passed = (1..12).filter(|n| app.tab_bounds(&format!("sh {n}"), cx).center().x < right).count();
    assert!(passed < 11, "the scroll has not ended");
    app.drag_release(plus, cx);
    assert_eq!(app.order(panel, cx)[passed], "sh 12", "after the tabs the room had passed");
}

// Breaks (bug): a tab whose place is scrolled out is drawn over the side bar, + or Restart Terminal.
#[gpui_kit::test]
fn nothing_of_a_tab_is_drawn_outside_the_shown_part_of_its_strip(cx: &mut TestAppContext) {
    let (_guard, app, panel) = terminals(12, 640., cx);
    let strip = app.drag_bounds("tabs", cx);
    let (x, y, w, h) = app.panel_rect(panel, cx);
    let text = point(px(x + w / 2.), px(y + h / 2.));
    let scrolled = |held: &str, to: Point<Pixels>, cx: &mut TestAppContext| {
        app.drag_hold(held, to, cx);
        // 120 px: more than a tab, and little enough that its place stays inside the window.
        for _ in 0..12 {
            app.pass(Duration::from_millis(16), cx);
        }
        assert!(face_visible(&app, held, cx), "{held} in the hand is seen");
        app.drag_move(text, cx);
        app.slides_end(cx);
    };

    let left = point(strip.left() + px(4.), strip.center().y);
    scrolled("sh 12", left, cx);
    assert!(face(&app, "sh 12", cx).left() >= strip.right(), "its place is right of the shown part");
    assert!(!face_visible(&app, "sh 12", cx), "nothing of it over + or Restart Terminal");
    app.drag_release(text, cx);

    // sh 12's place is out of view now; sh 9 is in it.
    app.drag_hold("sh 9", left, cx);
    app.scroll_steps_until(cx, |a, cx| a.tab_bounds("sh 1", cx).left() >= strip.left());
    app.press_key("escape", cx);
    app.drag_release(left, cx);
    app.slides_end(cx);
    let right = point(strip.right() - px(4.), strip.center().y);
    scrolled("sh 1", right, cx);
    assert!(face(&app, "sh 1", cx).right() <= strip.left(), "its place is left of the shown part");
    assert!(face(&app, "sh 1", cx).right() > px(0.), "and inside the window");
    assert!(!face_visible(&app, "sh 1", cx), "nothing of it over the side bar");
}

// Breaks (bug): the tab card sits on top of the lifted tab's drag surface.
#[gpui_kit::test]
fn the_held_tab_uses_its_drag_surface(cx: &mut TestAppContext) {
    let (_guard, app, _) = terminals(4, 1280., cx);
    let card = |cx: &mut TestAppContext| {
        let face = app.numbered("tab-face", "sh 4", cx);
        cx.update_window(app.window.into(), |_, window, _| {
            [theme::ACCENT, theme::WIDGET_BORDER]
                .into_iter()
                .any(|colour| window.within(face.clone()).try_find(("tab-card", colour)).is_some())
        })
        .unwrap()
    };
    let at = app.tab_bounds("sh 4", cx).center();
    app.drag_press(at, cx);
    app.drag_move(beside(at, -30.), cx);
    assert!(app.lifted(cx));
    assert!(!card(cx), "the lifted tab carries its own drag surface");
    app.drag_release(beside(at, -30.), cx);
    app.slides_end(cx);
    assert!(card(cx), "the card returns with the release");
}

// Breaks (bug): the tab jumps under the hand when the pointer comes back over the strip.
#[gpui_kit::test]
fn the_held_tab_catches_up_when_the_pointer_comes_back(cx: &mut TestAppContext) {
    let (_guard, app, panel) = terminals(4, 1280., cx);
    let (x, y, w, h) = app.panel_rect(panel, cx);
    let text = point(px(x + w / 2.), px(y + h / 2.));
    let from = app.tab_bounds("sh 1", cx).center();
    let to = app.over("sh 3", Half::Right, cx);
    let hand = f32::from(to.x - from.x);
    app.drag_hold("sh 1", to, cx);
    app.drag_move(text, cx);
    app.slides_end(cx);
    app.assert_home(&["sh 1"], "outside", cx);

    app.drag_move(to, cx);
    let shift = app.shift("sh 1", cx);
    assert!(shift.abs() < 0.5, "drawn where it was, not {shift} aside");
    app.pass(Duration::from_millis(60), cx);
    let shift = app.shift("sh 1", cx);
    assert!(shift > 1. && shift < hand - 1., "on its way at {shift}");
    app.drag_move(beside(to, 6.), cx);
    app.slides_end(cx);
    let shift = app.shift("sh 1", cx);
    assert!((shift - hand - 6.).abs() < 0.5, "caught up with the hand, at {shift}");

    app.drag_move(text, cx);
    app.slides_end(cx);
    app.drag_move(to, cx);
    app.drag_release(to, cx);
    assert_eq!(app.order(panel, cx), ["sh 2", "sh 3", "sh 1", "sh 4"], "the place is where the hand has the tab");
}

// Breaks (bug): a release off the held tab's own slot with no new place does nothing, depending on the grip.
#[gpui_kit::test]
fn a_release_over_the_strip_with_no_new_place_selects_the_held_tab(cx: &mut TestAppContext) {
    let (_guard, app, panel) = terminals(4, 1280., cx);
    let own = app.tab_bounds("sh 2", cx);
    let grip = point(own.right() - px(4.), own.center().y);
    app.drag_press(grip, cx);
    app.drag_move(beside(grip, 25.), cx);
    app.drag_release(beside(grip, 25.), cx);
    assert_eq!(app.order(panel, cx), SHELLS);
    assert_eq!(app.active_in(panel, cx), "sh 2");
    app.run("echo ke''ys", cx);
    app.wait_for_line("keys", cx);
}

// Breaks (bug): a hand that drifts off the 35 px of the strip throws the tab back.
#[gpui_kit::test]
fn a_running_drag_stays_over_the_strip_16_px_above_and_below_it(cx: &mut TestAppContext) {
    let (_guard, app, panel) = terminals(4, 1280., cx);
    let strip = app.drag_bounds("tabs", cx);
    let x = app.over("sh 3", Half::Right, cx).x;
    let (above, below) = (point(x, strip.top() - px(15.)), point(x, strip.bottom() + px(15.)));
    for (at, order) in [(above, ["sh 2", "sh 3", "sh 1", "sh 4"]), (below, ["sh 1", "sh 2", "sh 3", "sh 4"])] {
        let held = app.order(panel, cx)[if at == above { 0 } else { 2 }].clone();
        let to = if at == above { at } else { point(app.over("sh 2", Half::Left, cx).x, at.y) };
        app.drag_hold(&held, to, cx);
        assert!(app.lifted(cx), "still over the strip at {to:?}");
        app.drag_release(to, cx);
        app.slides_end(cx);
        assert_eq!(app.order(panel, cx), order, "{to:?}");
    }
    let order = app.order(panel, cx);
    for y in [strip.top() - px(17.), strip.bottom() + px(17.)] {
        app.drag_hold("sh 1", point(x, y), cx);
        assert!(!app.lifted(cx), "outside at {y:?}");
        app.drag_release(point(x, y), cx);
        app.slides_end(cx);
        assert_eq!(app.order(panel, cx), order, "{y:?}");
    }
}

/// A press at `from` and a release at `to` as the platform reports the `count`th click in a row.
fn nth_click(app: &Fixture, from: Point<Pixels>, to: Point<Pixels>, count: usize, cx: &mut TestAppContext) {
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    let mut window = VisualTestContext::from_window(app.window.into(), cx);
    window.simulate_event(MouseDownEvent { button, position: from, modifiers, click_count: count, first_mouse: false });
    // The pointer is followed from the frame drawn after the press.
    app.frame(cx);
    let mut window = VisualTestContext::from_window(app.window.into(), cx);
    if to != from {
        window.simulate_mouse_move(to, Some(button), modifiers);
    }
    window.simulate_event(MouseUpEvent { button, position: to, modifiers, click_count: count });
    app.frame(cx);
}

fn double_click(app: &Fixture, name: &str, drift: f32, cx: &mut TestAppContext) {
    let at = app.tab_bounds(name, cx).center();
    nth_click(app, at, at, 1, cx);
    nth_click(app, at, beside(at, drift), 2, cx);
}

// Breaks (bug): a hand that moves during the second click starts a drag, and the field never opens.
#[gpui_kit::test]
fn a_double_click_that_drifts_still_names_the_tab(cx: &mut TestAppContext) {
    let (_guard, app, _) = terminals(4, 1280., cx);
    double_click(&app, "sh 2", 5., cx);
    assert!(app.shows("tab-rename", cx));
    assert_eq!(app.tabs(cx), SHELLS);
}

// Breaks (bug): a drag begun while a name field is open gives the focus back to the field, which is gone by then.
#[gpui_kit::test]
fn keys_reach_a_terminal_after_a_drag_that_began_while_a_tab_was_named(cx: &mut TestAppContext) {
    let (_guard, app, panel) = terminals(4, 1280., cx);
    let (x, y, w, h) = app.panel_rect(panel, cx);
    let text = point(px(x + w / 2.), px(y + h / 2.));
    // A field takes its name on losing the focus, which only an active window reports.
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.frame(cx);
    for (end, mark) in [("escape", "escaped"), ("release outside", "released")] {
        // The strip is not read while a field stands for a label, so the id is taken before.
        let third = app.numbered("tab", "sh 3", cx);
        double_click(&app, "sh 1", 0., cx);
        assert!(app.shows("tab-rename", cx), "{end}");
        let at = app.drag_bounds(third, cx).center();
        app.drag_press(at, cx);
        app.drag_move(text, cx);
        if end == "escape" {
            app.press_key("escape", cx);
        }
        app.drag_release(text, cx);
        assert!(!app.shows("tab-rename", cx), "{end}");
        app.run(&format!("echo {mark}"), cx);
        app.wait_for_line(mark, cx);
    }
}

// Breaks (bug): a held temporary tab gets 4 px narrower as it is kept, and the tabs after its new place jump.
#[gpui_kit::test]
fn dropping_the_temporary_tab_leaves_the_tabs_where_they_were_drawn(cx: &mut TestAppContext) {
    let names = ["a.txt", "b.txt"];
    let (guard, app, _) = files(&names, cx);
    let temporary = guard.path().join("t.txt");
    std::fs::write(&temporary, "t").unwrap();
    app.open_file(temporary.to_str().unwrap(), Opening::Preview, cx);
    app.wait_until("the temporary tab", cx, |a, cx| a.panels(cx).iter().any(|p| p.tabs.len() == 3));
    app.frame(cx);
    let to = app.over("a.txt", Half::Left, cx);
    app.drag_hold("t.txt", to, cx);
    app.slides_end(cx);
    let drawn: Vec<_> = names.iter().map(|name| app.face_x(name, cx)).collect();
    app.drag_release(to, cx);
    app.slides_end(cx);
    for (name, was) in names.iter().zip(drawn) {
        let now = app.face_x(name, cx);
        assert!((now - was).abs() < 1., "{name} was drawn at {was}, after the release at {now}");
    }
}

/// Holds "sh 1" over "sh 4" with toasts over the strip.
fn held_under_toasts(cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture, Point<Pixels>) {
    let (guard, folder) = dir();
    let app = open_sized(cx, size(px(800.), px(300.)), Some(&folder), "/bin/sh", None);
    for _ in 1..4 {
        app.click("new-terminal", cx);
    }
    app.frame(cx);
    // Off the place it would land in, so that a release has a way to slide.
    let to = app.over("sh 3", Half::Right, cx);
    app.drag_hold("sh 1", to, cx);
    let ports = app.ports(cx);
    for n in 0..4 {
        let title = format!("Toast {n}");
        let notice = contract::Notice {
            title,
            detail: "over the strip".into(),
            path: None,
            detail_path: None,
            tone: contract::Tone::Error,
            actions: vec![],
        };
        cx.update(|cx| ports.notices.post(notice, cx));
    }
    app.frame(cx);
    app.slides_end(cx);
    (guard, app, to)
}

fn assert_toast_over(app: &Fixture, what: &str, cx: &mut TestAppContext) {
    let face = face(app, "sh 1", cx);
    let (tab, toast) = cx
        .update_window(app.window.into(), |_, window, _| {
            let face = face.scale(window.scale_factor());
            let toast_width = px(420.).scale(window.scale_factor());
            // In drawing order: what stands later lies over what stands before.
            let quads = window.painted_quads();
            let card = Bounds::new(
                face.origin + point(px(0.).scale(window.scale_factor()), px(3.5).scale(window.scale_factor())),
                size(face.size.width - px(4.).scale(window.scale_factor()), px(28.).scale(window.scale_factor())),
            );
            let tab = quads.iter().rposition(|q| q.bounds == face || q.bounds == card);
            // Check the width as well as the fill to identify the toast.
            let toast = quads.iter().position(|q| {
                q.background == rgb(theme::TOAST_BG).into()
                    && q.bounds.size.width == toast_width
                    && q.bounds.intersect(&q.content_mask.bounds).intersects(&face)
            });
            (tab, toast)
        })
        .unwrap();
    let (tab, toast) = (tab.expect(what), toast.expect("a toast over the tab"));
    assert!(toast > tab, "{what}: the toast {toast} is drawn before the tab {tab}");
}

fn assert_slid(app: &Fixture, cx: &mut TestAppContext) {
    let from = app.face_x("sh 1", cx);
    app.slides_end(cx);
    assert!((app.face_x("sh 1", cx) - from).abs() > 5., "the tab was not on its way");
}

// Breaks (bug): a toast over a strip is covered by the tab held there.
#[gpui_kit::test]
fn a_held_tab_is_drawn_under_a_toast(cx: &mut TestAppContext) {
    let (_guard, app, _) = held_under_toasts(cx);
    assert!(app.lifted(cx));
    assert_toast_over(&app, "held", cx);
}

// Breaks (bug): the tab slides back over the toast after the drop.
#[gpui_kit::test]
fn a_dropped_tab_slides_under_a_toast(cx: &mut TestAppContext) {
    let (_guard, app, to) = held_under_toasts(cx);
    app.drag_release(to, cx);
    assert_toast_over(&app, "dropped", cx);
    assert_slid(&app, cx);
}

// Breaks (bug): the same after Escape.
#[gpui_kit::test]
fn a_tab_given_up_slides_under_a_toast(cx: &mut TestAppContext) {
    let (_guard, app, _) = held_under_toasts(cx);
    app.press_key("escape", cx);
    assert_toast_over(&app, "given up", cx);
    assert_slid(&app, cx);
}

// Breaks (bug): the strip does not scroll under a held tab, or the place is computed without the scroll.
#[gpui_kit::test]
fn holding_a_tab_near_an_edge_scrolls_the_strip_and_the_drop_lands_in_the_room(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_sized(cx, size(px(640.), px(800.)), Some(&folder), "/bin/sh", None);
    for _ in 1..12 {
        app.click("new-terminal", cx);
    }
    app.frame(cx);
    let panel = app.panels(cx)[0].id;
    let mut expected: Vec<String> = (1..=12).map(|n| format!("sh {n}")).collect();
    let strip = app.drag_bounds("tabs", cx);

    assert!(app.tab_bounds("sh 1", cx).right() < strip.left(), "the strip is scrolled to its end");

    let left = point(strip.left() + px(4.), strip.center().y);
    app.drag_hold("sh 12", left, cx);
    app.scroll_steps_until(cx, |a, cx| a.tab_bounds("sh 1", cx).left() >= strip.left());
    app.drag_release(left, cx);
    expected.rotate_right(1);
    assert_eq!(app.order(panel, cx), expected, "sh 12 landed first");

    let right = point(strip.right() - px(4.), strip.center().y);
    app.drag_hold("sh 12", right, cx);
    app.scroll_steps_until(cx, |a, cx| a.tab_bounds("sh 11", cx).right() <= strip.right());
    app.drag_release(right, cx);
    expected.rotate_left(1);
    assert_eq!(app.order(panel, cx), expected, "sh 12 landed last");
}

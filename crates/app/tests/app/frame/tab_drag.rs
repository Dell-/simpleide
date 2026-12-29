//! Tabs change places by dragging in their strip. Driven by pointer events.

use contract::Opening;
use gpui_kit::{Bounds, Pixels, Point};

use super::layout_keep::ALL;
use super::*;
use crate::scratch_env::scratch;

const SLIDE: Duration = Duration::from_millis(120);

const SHELLS: [&str; 4] = ["sh 1", "sh 2", "sh 3", "sh 4"];

#[derive(Clone, Copy)]
pub(super) enum Half {
    Left,
    Right,
}

impl Fixture {
    pub(super) fn drag_bounds(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) -> Bounds<Pixels> {
        let id = id.into();
        cx.update_window(self.window.into(), |_, window, _| window.find(id).bounds()).unwrap()
    }

    pub(super) fn tab_bounds(&self, name: &str, cx: &mut TestAppContext) -> Bounds<Pixels> {
        let id = self.numbered("tab", name, cx);
        self.drag_bounds(id, cx)
    }

    pub(super) fn over(&self, name: &str, half: Half, cx: &mut TestAppContext) -> Point<Pixels> {
        let tab = self.tab_bounds(name, cx);
        let share = match half {
            Half::Left => 0.25,
            Half::Right => 0.75,
        };
        point(tab.left() + tab.size.width * share, tab.center().y)
    }

    /// Where the tab is drawn; `tab_bounds` is its place in the layout.
    pub(super) fn face_bounds(&self, name: &str, cx: &mut TestAppContext) -> Bounds<Pixels> {
        let id = self.numbered("tab-face", name, cx);
        self.drag_bounds(id, cx)
    }

    pub(super) fn shift(&self, name: &str, cx: &mut TestAppContext) -> f32 {
        f32::from(self.face_bounds(name, cx).left() - self.tab_bounds(name, cx).left())
    }

    pub(super) fn face_x(&self, name: &str, cx: &mut TestAppContext) -> f32 {
        f32::from(self.face_bounds(name, cx).left())
    }

    pub(super) fn width(&self, name: &str, cx: &mut TestAppContext) -> f32 {
        f32::from(self.tab_bounds(name, cx).size.width)
    }

    pub(super) fn lifted(&self, cx: &mut TestAppContext) -> bool {
        cx.update_window(self.window.into(), |_, window, _| window.try_find("tab-lift").is_some()).unwrap()
    }

    pub(super) fn pass(&self, time: Duration, cx: &mut TestAppContext) {
        cx.executor().advance_clock(time);
        cx.run_until_parked();
        self.frame(cx);
    }

    pub(super) fn slides_end(&self, cx: &mut TestAppContext) {
        self.pass(SLIDE, cx);
    }

    pub(super) fn assert_home(&self, names: &[&str], what: &str, cx: &mut TestAppContext) {
        for name in names {
            let shift = self.shift(name, cx);
            assert!(shift.abs() < 0.5, "{what}: {name} is drawn {shift} from its place");
        }
    }

    /// The frames asked for by the last draws; running them is the next frame of a real window.
    fn next_frame(&self, cx: &mut TestAppContext) -> usize {
        cx.update_window(self.window.into(), |_, window, cx| window.simulate_next_frame(cx)).unwrap()
    }

    pub(super) fn drag_press(&self, at: Point<Pixels>, cx: &mut TestAppContext) {
        let mut window = VisualTestContext::from_window(self.window.into(), cx);
        window.simulate_mouse_move(at, None, Modifiers::default());
        window.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        self.frame(cx);
    }

    pub(super) fn drag_move(&self, at: Point<Pixels>, cx: &mut TestAppContext) {
        let mut window = VisualTestContext::from_window(self.window.into(), cx);
        window.simulate_mouse_move(at, Some(MouseButton::Left), Modifiers::default());
        cx.run_until_parked();
        self.frame(cx);
    }

    pub(super) fn drag_release(&self, at: Point<Pixels>, cx: &mut TestAppContext) {
        let mut window = VisualTestContext::from_window(self.window.into(), cx);
        window.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        self.frame(cx);
    }

    pub(super) fn drag_hold(&self, name: &str, to: Point<Pixels>, cx: &mut TestAppContext) {
        let from = self.tab_bounds(name, cx).center();
        self.drag_press(from, cx);
        self.drag_move(to, cx);
    }

    /// Runs the held tab's scroll by the test clock alone: a limit in real time would depend on the machine.
    pub(super) fn scroll_steps_until(&self, cx: &mut TestAppContext, done: impl Fn(&Self, &mut TestAppContext) -> bool) {
        for _ in 0..150 {
            if done(self, cx) {
                return;
            }
            cx.executor().advance_clock(Duration::from_millis(16));
            cx.run_until_parked();
            self.frame(cx);
        }
        panic!("the strip stopped before its edge");
    }

    pub(super) fn order(&self, panel: u32, cx: &mut TestAppContext) -> Vec<String> {
        self.strip(panel, cx).tabs.into_iter().map(|tab| tab.label.text).collect()
    }

    pub(super) fn active_in(&self, panel: u32, cx: &mut TestAppContext) -> String {
        self.panels(cx).into_iter().find(|p| p.id == panel).unwrap().active
    }
}

/// Four terminal tabs, `sh 1` to `sh 4`, the last active.
fn four_terminals(cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture, u32) {
    let (guard, folder) = dir();
    let app = open(cx, Some(&folder));
    for _ in 0..3 {
        app.click("new-terminal", cx);
    }
    app.frame(cx);
    let panel = app.panels(cx)[0].id;
    (guard, app, panel)
}

pub(super) fn text_files(names: &[&str]) -> (tempfile::TempDir, PathBuf) {
    let (guard, folder) = dir();
    for name in names {
        std::fs::write(folder.join(name), format!("{name}\n")).unwrap();
    }
    (guard, folder)
}

const FILES: [&str; 4] = ["a.txt", "b.txt", "c.txt", "d.txt"];

/// Four editor tabs in their own panel, above the terminal.
fn four_files(cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture, u32) {
    let (guard, folder) = text_files(&FILES);
    let app = open_list(cx, ALL, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 4);
    for (n, name) in FILES.iter().enumerate() {
        app.open_file(folder.join(name).to_str().unwrap(), Opening::Keep, cx);
        app.wait_until("the tab", cx, |a, cx| a.panels(cx).iter().map(|p| p.tabs.len()).sum::<usize>() == n + 2);
    }
    app.frame(cx);
    let panel = app.panel_with("a.txt", cx).id;
    (guard, app, panel)
}

/// Every case starts from the order the one before it left; `names` are the tabs in their first order.
fn moves_by_dragging(app: &Fixture, panel: u32, names: [&str; 4], cx: &mut TestAppContext) {
    let [a, b, c, d] = names;
    let cases = [
        (a, d, Half::Right, [b, c, d, a], "first to last"),
        (a, b, Half::Left, [a, b, c, d], "last to first"),
        (a, b, Half::Right, [b, a, c, d], "one place right by the right half"),
    ];
    for (dragged, target, half, expected, what) in cases {
        let to = app.over(target, half, cx);
        let held = app.width(dragged, cx);
        app.drag_hold(dragged, to, cx);
        app.slides_end(cx);
        // The room is where the dragged tab will lie: it begins at the target's place or ends there.
        let aside = match half {
            Half::Left => held,
            Half::Right => -held,
        };
        let shift = app.shift(target, cx);
        assert!((shift - aside).abs() < 1., "{what}: {target} stands {shift} aside, not {aside}");
        app.drag_release(to, cx);
        app.slides_end(cx);
        assert_eq!(app.order(panel, cx), expected, "{what}");
        assert_eq!(app.active_in(panel, cx), dragged, "{what}: the moved tab is active");
        app.assert_home(&names, what, cx);
        assert!(!app.lifted(cx), "{what}: the lift goes");
    }
    // The held tab's right edge 1 px short of a's middle changes nothing, 1 px past it makes the room.
    let held = app.width(b, cx);
    let middle = app.tab_bounds(a, cx).center();
    let short = point(middle.x - px(held / 2. + 1.), middle.y);
    app.drag_hold(b, short, cx);
    app.slides_end(cx);
    app.assert_home(&[a, c, d], "no room where the drop changes nothing", cx);
    app.drag_move(point(short.x + px(2.), short.y), cx);
    app.slides_end(cx);
    let shift = app.shift(a, cx);
    assert!((shift + held).abs() < 1., "1 px past the middle: {a} stands {shift} aside");
    app.drag_move(short, cx);
    app.drag_release(short, cx);
    assert_eq!(app.order(panel, cx), [b, a, c, d]);
}

// Breaks (bug): the drop index is taken before the item is taken out, so a tab moved right lands one place off.
#[gpui_kit::test]
fn a_terminal_tab_dragged_in_its_strip_lands_in_the_room(cx: &mut TestAppContext) {
    let (_guard, app, panel) = four_terminals(cx);
    moves_by_dragging(&app, panel, ["sh 1", "sh 2", "sh 3", "sh 4"], cx);
}

// Breaks (bug): the same in an Editor panel, or the move is done for terminals only.
#[gpui_kit::test]
fn an_editor_tab_dragged_in_its_strip_lands_in_the_room(cx: &mut TestAppContext) {
    let (_guard, app, panel) = four_files(cx);
    moves_by_dragging(&app, panel, FILES, cx);
}

// Breaks (bug): a drop right of the last tab does nothing.
#[gpui_kit::test]
fn a_drop_on_plus_or_on_the_empty_strip_puts_the_tab_last(cx: &mut TestAppContext) {
    let (_guard, app, panel) = four_terminals(cx);
    for (dragged, target, expected) in [
        ("sh 1", "new-terminal", ["sh 2", "sh 3", "sh 4", "sh 1"]),
        ("sh 2", "strip-empty", ["sh 3", "sh 4", "sh 1", "sh 2"]),
    ] {
        let to = app.drag_bounds(target, cx).center();
        app.drag_hold(dragged, to, cx);
        app.slides_end(cx);
        assert!(app.shift("sh 4", cx) < -1., "the tabs close up over {target}");
        app.drag_release(to, cx);
        assert_eq!(app.order(panel, cx), expected, "{target}");
    }
}

// Breaks (bug): a moved preview tab stays a preview (the next file replaces it), or a drag that moves nothing keeps it.
#[gpui_kit::test]
fn a_preview_tab_dragged_to_another_place_becomes_an_ordinary_one(cx: &mut TestAppContext) {
    let (_guard, folder) = text_files(&["a.txt", "b.txt"]);
    let app = open_list(cx, ALL, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 2);
    app.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_until("the tab", cx, |a, cx| a.panels(cx).len() == 2);
    app.open_file(folder.join("b.txt").to_str().unwrap(), Opening::Preview, cx);
    app.wait_until("both tabs", cx, |a, cx| a.panels(cx).iter().any(|p| p.tabs.len() == 2));
    app.frame(cx);
    let panel = app.panel_with("a.txt", cx).id;
    let previews = |cx: &mut TestAppContext| cx.update(|cx| app.app.read(cx).preview_tabs(cx));

    let own = app.over("b.txt", Half::Right, cx);
    app.drag_hold("b.txt", own, cx);
    app.drag_release(own, cx);
    assert_eq!(app.order(panel, cx), ["b.txt", "a.txt"]);
    assert_eq!(previews(cx), ["b.txt"]);

    let to = app.over("a.txt", Half::Right, cx);
    app.drag_hold("b.txt", to, cx);
    app.drag_release(to, cx);
    assert_eq!(app.order(panel, cx), ["a.txt", "b.txt"]);
    assert!(previews(cx).is_empty());
}

// Breaks (bug): the drag swallows clicks (a tab is not selected, a preview is not kept, the x does not close).
#[gpui_kit::test]
fn a_movement_under_4_px_stays_a_click_and_the_close_button_starts_no_drag(cx: &mut TestAppContext) {
    let (_guard, app, panel) = four_terminals(cx);
    let at = app.tab_bounds("sh 2", cx).center();
    app.drag_press(at, cx);
    app.drag_move(point(at.x + px(3.), at.y), cx);
    assert!(!app.lifted(cx));
    app.assert_home(&["sh 2"], "under 4 px", cx);
    app.drag_release(point(at.x + px(3.), at.y), cx);
    assert_eq!(app.active_in(panel, cx), "sh 2", "the click selects the tab");
    assert_eq!(app.order(panel, cx), ["sh 1", "sh 2", "sh 3", "sh 4"]);

    let close = app.numbered("close", "sh 2", cx);
    let from = app.drag_bounds(close, cx).center();
    let to = app.over("sh 4", Half::Right, cx);
    app.drag_press(from, cx);
    app.drag_move(to, cx);
    assert!(!app.lifted(cx), "no drag from the close button");
    app.drag_release(to, cx);
    assert_eq!(app.order(panel, cx), ["sh 1", "sh 2", "sh 3", "sh 4"]);

    app.close_tab("sh 2", cx);
    app.wait_until("the tab to close", cx, |a, cx| a.tabs(cx) == ["sh 1", "sh 3", "sh 4"]);
}

// Breaks (bug): an unsteady click, released on the tab it was pressed on, does nothing.
#[gpui_kit::test]
fn a_drag_that_ends_on_its_own_tab_is_a_click(cx: &mut TestAppContext) {
    let (_guard, app, panel) = four_terminals(cx);
    let at = app.tab_bounds("sh 2", cx).center();
    app.drag_press(at, cx);
    app.drag_move(point(at.x + px(10.), at.y), cx);
    app.drag_release(point(at.x + px(10.), at.y), cx);
    assert_eq!(app.active_in(panel, cx), "sh 2");
    assert_eq!(app.order(panel, cx), ["sh 1", "sh 2", "sh 3", "sh 4"]);
}

// Breaks (bug): the double click that keeps a preview tab is swallowed.
#[gpui_kit::test]
fn a_double_click_still_keeps_a_preview_tab(cx: &mut TestAppContext) {
    let (_guard, folder) = text_files(&["a.txt"]);
    let app = open_list(cx, ALL, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 1);
    app.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Preview, cx);
    app.wait_until("the tab", cx, |a, cx| a.panels(cx).len() == 2);
    app.frame(cx);
    let tab = app.numbered("tab", "a.txt", cx);
    cx.update_window(app.window.into(), |_, window, cx| window.double_click(tab, cx)).unwrap();
    cx.run_until_parked();
    assert!(cx.update(|cx| app.app.read(cx).preview_tabs(cx)).is_empty());
}

// Breaks (bug): a tab dropped outside its strip still moves, or the drag or a shifted tab stays.
#[gpui_kit::test]
fn a_release_outside_the_strip_changes_nothing(cx: &mut TestAppContext) {
    let (_guard, app, first) = four_terminals(cx);
    let second = app.split(first, cx);
    app.frame(cx);
    let before = app.order(first, cx);
    let active = app.active_in(first, cx);
    let other = app.tab_bounds("sh 5", cx).center();
    let (x, y, w, h) = app.panel_rect(first, cx);
    let text = point(px(x + w / 2.), px(y + h / 2.));
    for (to, what) in [(other, "another panel's strip"), (text, "the text")] {
        let own = app.over("sh 4", Half::Right, cx);
        app.drag_hold("sh 1", own, cx);
        assert!(app.lifted(cx), "{what}: the drag started");
        app.drag_move(to, cx);
        app.slides_end(cx);
        assert!(!app.lifted(cx), "{what}: no lift");
        app.assert_home(&SHELLS, what, cx);
        app.drag_release(to, cx);
        assert_eq!(app.order(first, cx), before, "{what}");
        assert_eq!(app.order(second, cx), ["sh 5"], "{what}");
        assert_eq!(app.active_in(first, cx), active, "{what}");
        // Nothing is left held: the pointer moving over the strip draws no line.
        let mut window = VisualTestContext::from_window(app.window.into(), cx);
        window.simulate_mouse_move(own, None, Modifiers::default());
        app.slides_end(cx);
        assert!(!app.lifted(cx), "{what}: the drag is over");
        app.assert_home(&SHELLS, what, cx);
    }
}

// Breaks (bug): Escape does not end the drag, the release after it still moves or selects, or the key reaches the shell.
#[gpui_kit::test]
fn escape_ends_the_drag_only(cx: &mut TestAppContext) {
    let (_guard, app, panel) = four_terminals(cx);
    app.run("cat -v", cx);
    app.wait_for_text("cat -v", cx);
    let to = app.over("sh 1", Half::Left, cx);
    app.drag_hold("sh 3", to, cx);
    assert!(app.lifted(cx));
    app.press_key("escape", cx);
    app.frame(cx);
    assert!(!app.lifted(cx), "the lift goes at once");
    app.drag_move(point(to.x + px(1.), to.y), cx);
    app.slides_end(cx);
    assert!(!app.lifted(cx), "the drag does not come back");
    app.assert_home(&SHELLS, "after Escape", cx);
    app.drag_release(to, cx);
    assert_eq!(app.order(panel, cx), ["sh 1", "sh 2", "sh 3", "sh 4"]);
    assert_eq!(app.active_in(panel, cx), "sh 4");
    app.run("x", cx);
    app.wait_for_line("x", cx);
    assert!(!app.terminal_text(cx).contains("^["), "the shell got no Escape");
}

// Breaks (bug): the dragged tab's program ends and the drop panics or moves the tab that took its place.
#[gpui_kit::test]
fn the_dragged_tab_closing_ends_the_drag_without_a_change(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.click("new-terminal", cx);
    app.frame(cx);
    app.run("while [ ! -e go ]; do sleep 0.05; done; exit", cx);
    app.click("new-terminal", cx);
    app.frame(cx);
    let panel = app.panels(cx)[0].id;
    let to = app.over("sh 1", Half::Left, cx);
    app.drag_hold("sh 2", to, cx);
    assert!(app.lifted(cx));
    std::fs::write(folder.join("go"), "").unwrap();
    app.wait_until("the tab to close", cx, |a, cx| a.tabs(cx) == ["sh 1", "sh 3"]);
    app.slides_end(cx);
    assert!(!app.lifted(cx), "the lift goes with the tab");
    app.assert_home(&["sh 1", "sh 3"], "after the close", cx);
    let active = app.active_in(panel, cx);
    app.drag_move(point(to.x + px(2.), to.y), cx);
    app.drag_release(to, cx);
    assert_eq!(app.order(panel, cx), ["sh 1", "sh 3"]);
    assert_eq!(app.active_in(panel, cx), active);
}

// Breaks (bug): the focus stays on the dragged tab when its release was never delivered: keys go nowhere.
#[gpui_kit::test]
fn a_release_that_never_came_gives_the_keys_back(cx: &mut TestAppContext) {
    let (_guard, app, panel) = four_terminals(cx);
    let to = app.over("sh 1", Half::Left, cx);
    app.drag_hold("sh 3", to, cx);
    assert!(app.lifted(cx));
    let mut window = VisualTestContext::from_window(app.window.into(), cx);
    window.simulate_mouse_move(to, None, Modifiers::default());
    app.slides_end(cx);
    assert!(!app.lifted(cx), "the drag is over");
    app.assert_home(&SHELLS, "the release never came", cx);
    assert_eq!(app.order(panel, cx), ["sh 1", "sh 2", "sh 3", "sh 4"]);
    app.run("echo ke''ys", cx);
    app.wait_for_line("keys", cx);
}

// Breaks (bug): the drag gives the focus back to a terminal that ended meanwhile: keys go nowhere.
#[gpui_kit::test]
fn a_drag_during_which_the_focused_tab_closed_leaves_the_keys_to_the_next_one(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder));
    app.click("new-terminal", cx);
    app.click("new-terminal", cx);
    app.frame(cx);
    app.run("while [ ! -e go ]; do sleep 0.05; done; exit", cx);
    let to = app.over("sh 1", Half::Left, cx);
    app.drag_hold("sh 2", to, cx);
    std::fs::write(folder.join("go"), "").unwrap();
    app.wait_until("the tab to close", cx, |a, cx| a.tabs(cx) == ["sh 1", "sh 2"]);
    app.press_key("escape", cx);
    app.frame(cx);
    app.drag_release(to, cx);
    app.run("echo ke''ys", cx);
    app.wait_for_line("keys", cx);
}

// Breaks (bug): a move that is not reported as a change, so the folder comes back in the old order.
#[gpui_kit::test]
fn the_new_order_comes_back_when_the_folder_is_opened_again(cx: &mut TestAppContext) {
    scratch();
    let (_guard, folder) = text_files(&["a.txt", "b.txt"]);
    let first = open_keeping(cx, ALL, Some(&folder));
    first.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 2);
    for name in ["a.txt", "b.txt"] {
        first.open_file(folder.join(name).to_str().unwrap(), Opening::Keep, cx);
        first.wait_until("the tab", cx, |a, cx| a.all_tabs(cx).iter().any(|tab| tab == name));
    }
    first.frame(cx);
    let panel = first.panel_with("a.txt", cx).id;
    let to = first.over("a.txt", Half::Left, cx);
    first.drag_hold("b.txt", to, cx);
    first.drag_release(to, cx);
    assert_eq!(first.order(panel, cx), ["b.txt", "a.txt"]);

    let second = open_keeping(cx, ALL, Some(&folder));
    second.wait_until("the kept tabs", cx, |a, cx| {
        cx.executor().advance_clock(Duration::from_millis(100));
        a.all_tabs(cx).len() == 3
    });
    second.pass_time(1, cx);
    let kept = second.panel_with("a.txt", cx).id;
    assert_eq!(second.order(kept, cx), ["b.txt", "a.txt"]);
}

// Breaks (bug): the held tab stays where it is, or leaves the strip's tabs.
#[gpui_kit::test]
fn the_held_tab_follows_the_pointer_between_the_ends_of_the_tabs(cx: &mut TestAppContext) {
    let (_guard, app, _) = four_terminals(cx);
    let at = app.tab_bounds("sh 2", cx).center();
    let top = app.face_bounds("sh 2", cx).top();
    app.drag_press(at, cx);
    app.drag_move(point(at.x + px(30.), at.y + px(5.)), cx);
    assert!((app.shift("sh 2", cx) - 30.).abs() < 0.5, "the pointer keeps the point it took");
    assert_eq!(app.face_bounds("sh 2", cx).top(), top, "sideways only");
    assert!(app.lifted(cx));

    let strip = app.drag_bounds("tabs", cx);
    app.drag_move(point(strip.left() + px(1.), at.y), cx);
    assert_eq!(app.face_bounds("sh 2", cx).left(), app.tab_bounds("sh 1", cx).left(), "stops at the first tab");
    let empty = app.drag_bounds("strip-empty", cx).center();
    app.drag_move(empty, cx);
    assert_eq!(app.face_bounds("sh 2", cx).right(), app.tab_bounds("sh 4", cx).right(), "stops after the last");
}

// Breaks (bug): the neighbours jump at the release, or the dropped tab jumps into the room.
#[gpui_kit::test]
fn the_release_leaves_every_tab_where_it_is_drawn(cx: &mut TestAppContext) {
    let (_guard, app, panel) = four_terminals(cx);
    let to = app.over("sh 3", Half::Right, cx);
    let room = f32::from(app.tab_bounds("sh 3", cx).right()) - app.width("sh 1", cx);
    app.drag_hold("sh 1", to, cx);
    app.slides_end(cx);
    let before = SHELLS.map(|name| app.face_x(name, cx));
    app.drag_release(to, cx);
    assert_eq!(app.order(panel, cx), ["sh 2", "sh 3", "sh 1", "sh 4"]);
    for (name, x) in SHELLS.into_iter().zip(before) {
        let now = app.face_x(name, cx);
        assert!((now - x).abs() < 1., "{name} was drawn at {x}, after the release at {now}");
    }
    app.slides_end(cx);
    assert!((app.face_x("sh 1", cx) - room).abs() < 1., "the dropped tab ends in the room");
    app.assert_home(&SHELLS, "after the drop", cx);
}

// Breaks (bug): a slide started from the wrong place, or the target measured on the shifted tabs (it flickers).
#[gpui_kit::test]
fn a_neighbour_never_jumps_when_the_pointer_goes_back_and_forth(cx: &mut TestAppContext) {
    let (_guard, app, _) = four_terminals(cx);
    let over = app.over("sh 2", Half::Right, cx);
    let width = app.width("sh 1", cx);
    // Where the pointer has the held tab's right edge on sh 2's middle.
    let middle = app.tab_bounds("sh 2", cx).center();
    let edge = point(middle.x - px(width / 2.), middle.y);
    let back = point(edge.x - px(10.), edge.y);
    app.drag_hold("sh 1", over, cx);
    app.pass(Duration::from_millis(60), cx);
    let midway = app.shift("sh 2", cx);
    assert!(midway < -1. && midway > 1. - width, "half way at {midway}");

    app.drag_move(back, cx);
    let turned = app.shift("sh 2", cx);
    assert!((turned - midway).abs() < 0.5, "turned back from {midway}, drawn at {turned}");
    app.pass(Duration::from_millis(16), cx);
    let next = app.shift("sh 2", cx);
    assert!(next > turned && next - turned < width / 2., "from {turned} to {next} in one frame");
    app.slides_end(cx);
    app.assert_home(&["sh 2"], "back", cx);

    app.drag_move(point(edge.x + px(1.), edge.y), cx);
    app.slides_end(cx);
    for _ in 0..3 {
        app.pass(Duration::from_millis(16), cx);
        assert!((app.shift("sh 2", cx) + width).abs() < 1., "the room stays while the pointer rests");
    }
}

// Breaks (bug): the drawn place and the hit place differ while the dropped tab slides.
#[gpui_kit::test]
fn a_click_during_the_slide_after_a_drop_acts_as_if_it_had_ended(cx: &mut TestAppContext) {
    let (_guard, app, panel) = four_terminals(cx);
    let to = app.over("sh 3", Half::Right, cx);
    app.drag_hold("sh 1", to, cx);
    app.drag_release(to, cx);
    let at = app.tab_bounds("sh 3", cx).center();
    app.drag_press(at, cx);
    app.assert_home(&SHELLS, "the press ends the slide", cx);
    app.drag_release(at, cx);
    assert_eq!(app.active_in(panel, cx), "sh 3");
}

// Breaks (bug): an animation that never ends asks for frames for ever.
#[gpui_kit::test]
fn no_frame_is_asked_for_once_the_slides_have_ended(cx: &mut TestAppContext) {
    let (_guard, app, _) = four_terminals(cx);
    let to = app.over("sh 3", Half::Right, cx);
    app.drag_hold("sh 1", to, cx);
    assert!(app.next_frame(cx) > 0, "a slide asks for frames");
    let rest = |what: &str, cx: &mut TestAppContext| {
        app.slides_end(cx);
        app.next_frame(cx);
        app.frame(cx);
        assert_eq!(app.next_frame(cx), 0, "{what}");
    };
    rest("held still", cx);
    app.drag_release(to, cx);
    rest("after the drop", cx);
}

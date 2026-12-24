//! The temporary (preview) tab stands first and looks different.

use contract::Opening;
use gpui_kit::{Bounds, Pixels};

use ::frame::test_support::{DrawnRect, DrawnTab};

use super::layout_keep::ALL;
use super::tab_drag::{Half, text_files};
use super::*;
use crate::scratch_env::scratch;

const HINT: &str = "Temporary: the next file you click opens here. Double-click to keep it.";

/// `a.txt`, `b.txt`, `c.txt` are open as ordinary tabs, the last active; the rest of `names` are only on disk.
fn three_open(names: &[&str], cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture, u32) {
    let (guard, folder) = text_files(names);
    let app = open_list(cx, ALL, Some(&folder));
    let count = names.len();
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == count);
    for (n, name) in ["a.txt", "b.txt", "c.txt"].into_iter().enumerate() {
        app.open_file(folder.join(name).to_str().unwrap(), Opening::Keep, cx);
        app.wait_until("the tab", cx, |a, cx| a.panels(cx).iter().map(|p| p.tabs.len()).sum::<usize>() == n + 2);
    }
    app.frame(cx);
    let panel = app.panel_with("a.txt", cx).id;
    (guard, app, panel)
}

fn wait_for_order(app: &Fixture, panel: u32, order: &[&str], cx: &mut TestAppContext) {
    app.wait_until(&format!("the tabs {order:?}"), cx, |a, cx| a.order(panel, cx) == order);
    app.frame(cx);
}

fn previews(app: &Fixture, cx: &mut TestAppContext) -> Vec<String> {
    app.preview_labels(cx)
}

fn element(app: &Fixture, id: &'static str, cx: &mut TestAppContext) -> Option<Bounds<Pixels>> {
    app.frame(cx);
    cx.update_window(app.window.into(), |_, window, _| window.try_find(id).map(|found| found.bounds())).unwrap()
}

fn rect_of(app: &Fixture, id: &'static str, cx: &mut TestAppContext) -> Option<DrawnRect> {
    element(app, id, cx).map(|b| DrawnRect {
        x: b.origin.x.into(),
        y: b.origin.y.into(),
        w: b.size.width.into(),
        h: b.size.height.into(),
    })
}

fn right(rect: DrawnRect) -> f32 {
    rect.x + rect.w
}

// Breaks (bug): the preview opens right of the active tab; a kept one is replaced by the next click or jumps.
#[gpui_kit::test]
fn a_click_opens_the_temporary_tab_first_and_a_kept_one_stays_where_it_is(cx: &mut TestAppContext) {
    let names = ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt", "f.txt", "g.txt"];
    let (_guard, app, panel) = three_open(&names, cx);

    app.click_file("d.txt", cx);
    wait_for_order(&app, panel, &["d.txt", "a.txt", "b.txt", "c.txt"], cx);
    assert_eq!(previews(&app, cx), ["d.txt"]);

    app.double_click_file("d.txt", cx);
    app.wait_until("d.txt to be kept", cx, |a, cx| previews(a, cx).is_empty());
    app.click_file("e.txt", cx);
    wait_for_order(&app, panel, &["e.txt", "d.txt", "a.txt", "b.txt", "c.txt"], cx);

    app.wait_for_editor_text("e.txt\n", cx);
    app.click_text(cx);
    app.type_key("x", Some("x"), cx);
    app.wait_until("the edit to keep e.txt", cx, |a, cx| previews(a, cx).is_empty());
    app.click_file("f.txt", cx);
    wait_for_order(&app, panel, &["f.txt", "e.txt", "d.txt", "a.txt", "b.txt", "c.txt"], cx);

    app.press_enter(cx);
    app.wait_until("Enter to keep f.txt", cx, |a, cx| previews(a, cx).is_empty());
    app.click_file("g.txt", cx);
    wait_for_order(&app, panel, &["g.txt", "f.txt", "e.txt", "d.txt", "a.txt", "b.txt", "c.txt"], cx);
    assert_eq!(previews(&app, cx), ["g.txt"]);
}

// Breaks (bug): a layout kept with the preview in the middle comes back so, or another tab becomes active.
#[gpui_kit::test]
fn a_kept_layout_with_the_temporary_tab_in_the_middle_comes_back_with_it_first(cx: &mut TestAppContext) {
    scratch();
    let (_guard, folder) = text_files(&["a.txt", "b.txt", "c.txt"]);
    let first = open_list(cx, ALL, Some(&folder));
    first.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 3);
    for (n, name) in ["a.txt", "b.txt", "c.txt"].into_iter().enumerate() {
        first.open_file(folder.join(name).to_str().unwrap(), Opening::Keep, cx);
        first.wait_until("the tab", cx, |a, cx| a.all_tabs(cx).len() == n + 2);
    }
    first.frame(cx);
    first.select_tab("a.txt", cx);
    first.pass_time(1, cx);

    // An older build's file: the preview is the second of the three, the first is active.
    let layouts = scratch().state.join("simple-ide/layouts");
    let own = folder.join("a.txt").to_str().unwrap().to_string();
    let (file, text) = std::fs::read_dir(layouts)
        .unwrap()
        .flatten()
        .filter_map(|entry| Some((entry.path(), std::fs::read_to_string(entry.path()).ok()?)))
        .find(|(_, text)| text.contains(&own))
        .expect("the kept layout");
    let line = text.lines().find(|line| line.starts_with("panel editor ")).expect("the editor panel");
    assert!(line.ends_with(" 3"), "three tabs and no preview: {line}");
    std::fs::write(&file, text.replace(line, &format!("{line} 1"))).unwrap();

    let second = open_list(cx, ALL, Some(&folder));
    second.wait_until("the kept tabs", cx, |a, cx| {
        cx.executor().advance_clock(Duration::from_millis(100));
        a.all_tabs(cx).len() == 4
    });
    second.pass_time(1, cx);
    let panel = second.panel_with("a.txt", cx).id;
    assert_eq!(second.order(panel, cx), ["b.txt", "a.txt", "c.txt"]);
    assert_eq!(second.active_in(panel, cx), "a.txt");
    assert_eq!(previews(&second, cx), ["b.txt"]);
}

// Breaks (bug): a drop before the temporary tab, or a line drawn where no drop is allowed.
#[gpui_kit::test]
fn a_drop_at_the_left_end_or_in_the_gap_lands_after_the_temporary_tab(cx: &mut TestAppContext) {
    let (_guard, app, panel) = three_open(&["a.txt", "b.txt", "c.txt", "d.txt"], cx);
    app.click_file("d.txt", cx);
    wait_for_order(&app, panel, &["d.txt", "a.txt", "b.txt", "c.txt"], cx);

    let to = app.over("d.txt", Half::Left, cx);
    app.drag_hold("c.txt", to, cx);
    app.slides_end(cx);
    let held = f32::from(app.tab_bounds("c.txt", cx).size.width);
    let shift = app.shift("a.txt", cx);
    assert!((shift - held).abs() < 1., "the room begins at a.txt's place: it stands {shift} aside, not {held}");
    app.drag_release(to, cx);
    assert_eq!(app.order(panel, cx), ["d.txt", "c.txt", "a.txt", "b.txt"]);

    let gap = element(&app, "tab-gap", cx).expect("the gap").center();
    app.drag_hold("b.txt", gap, cx);
    app.drag_release(gap, cx);
    assert_eq!(app.order(panel, cx), ["d.txt", "b.txt", "c.txt", "a.txt"]);
    assert_eq!(previews(&app, cx), ["d.txt"]);

    // The first ordinary tab held over the temporary one has nowhere else to go.
    let to = app.over("d.txt", Half::Left, cx);
    app.drag_hold("b.txt", to, cx);
    app.slides_end(cx);
    app.assert_home(&["d.txt", "c.txt", "a.txt"], "nowhere else to go", cx);
    let first = app.tab_bounds("b.txt", cx).left();
    assert_eq!(app.face_bounds("b.txt", cx).left(), first, "the held tab stops after the temporary one");
    app.drag_release(to, cx);

    let active = app.active_in(panel, cx);
    app.click("tab-gap", cx);
    assert_eq!(app.active_in(panel, cx), active, "the gap is empty strip");
}

// Breaks (bug): with the gap in the strip, an unsteady click on a tab after it is measured on the tab before.
#[gpui_kit::test]
fn an_unsteady_click_after_the_gap_selects_the_pressed_tab(cx: &mut TestAppContext) {
    let (_guard, app, panel) = three_open(&["a.txt", "b.txt", "c.txt", "d.txt"], cx);
    app.click_file("d.txt", cx);
    wait_for_order(&app, panel, &["d.txt", "a.txt", "b.txt", "c.txt"], cx);
    for name in ["a.txt", "b.txt", "c.txt"] {
        let to = app.over(name, Half::Right, cx);
        app.drag_hold(name, to, cx);
        app.drag_release(to, cx);
        assert_eq!(app.active_in(panel, cx), name);
    }
    assert_eq!(app.order(panel, cx), ["d.txt", "a.txt", "b.txt", "c.txt"]);
}

/// The box of the temporary tab: 4 px inside the tab's sides (its right one is a 1 px line), 5 px from the strip's top
/// and bottom.
fn assert_boxed(app: &Fixture, tab: &DrawnTab, what: &str, cx: &mut TestAppContext) {
    let boxed = rect_of(app, "tab-box", cx).unwrap_or_else(|| panic!("{what}: no box"));
    let expected = DrawnRect { x: tab.rect.x + 4., y: tab.rect.y + 5., w: tab.rect.w - 9., h: 25. };
    assert_eq!(boxed, expected, "{what}");
    assert!(boxed.x < tab.label.rect.x && right(tab.slot_rect) <= right(boxed), "{what}: label and x inside");
}

fn assert_gap(app: &Fixture, tab: &DrawnTab, next: &DrawnTab, what: &str, cx: &mut TestAppContext) {
    let gap = rect_of(app, "tab-gap", cx).unwrap_or_else(|| panic!("{what}: no gap"));
    assert_eq!(gap, DrawnRect { x: right(tab.rect), y: tab.rect.y, w: 8., h: 35. }, "{what}");
    assert_eq!(next.rect.x, right(gap), "{what}: the next tab");
}

// Breaks (bug): a gap that stays, a box cut by a long name, ordinary tabs with other rectangles.
#[gpui_kit::test]
fn the_temporary_tab_is_boxed_and_followed_by_a_gap(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, LKIND_ALONE, Some(&folder));
    let short = app.add_look("lkind", look("a"), cx);
    let long = app.add_look("lkind", look("a_name_of_forty_characters_for_a_tab.rs!"), cx);
    let panel = app.panel_numbers(cx)[0];
    let preview = |item: &LookState, cx: &mut TestAppContext| {
        assert!(cx.update(|cx| app.app.update(cx, |window, cx| window.make_preview(item.number.get(), cx))));
        app.frame(cx);
    };
    let strip = |cx: &mut TestAppContext| app.strip(panel, cx);
    assert_eq!(rect_of(&app, "tab-box", cx), None, "no temporary tab, no box");
    assert_eq!(rect_of(&app, "tab-gap", cx), None, "and no place kept");

    preview(&short, cx);
    let tabs = strip(cx).tabs;
    assert_eq!(tabs[0].item, short.number.get());
    assert_eq!((tabs[0].rect.x, tabs[0].rect.w), (strip(cx).panel_rect.x, 84.), "active");
    assert_boxed(&app, &tabs[0], "active", cx);
    assert_gap(&app, &tabs[0], &tabs[1], "active", cx);

    app.click(Fixture::tab_el(&long), cx);
    app.frame(cx);
    let tabs = strip(cx).tabs;
    assert_boxed(&app, &tabs[0], "inactive", cx);
    assert_gap(&app, &tabs[0], &tabs[1], "inactive", cx);
    app.hover(Fixture::tab_el(&short), cx);
    app.frame(cx);
    assert_boxed(&app, &strip(cx).tabs[0], "hovered", cx);

    // Kept by a double click: box and gap go at once.
    cx.update_window(app.window.into(), |_, window, cx| window.double_click(Fixture::tab_el(&short), cx)).unwrap();
    cx.run_until_parked();
    app.frame(cx);
    assert_eq!((rect_of(&app, "tab-box", cx), rect_of(&app, "tab-gap", cx)), (None, None), "kept");
    let tabs = strip(cx).tabs;
    assert_eq!((tabs[0].rect.w, tabs[1].rect.x), (80., right(tabs[0].rect)));

    preview(&long, cx);
    let tabs = strip(cx).tabs;
    assert_eq!((tabs[0].item, tabs[0].rect.w), (long.number.get(), 204.));
    assert!(tabs[0].label.cut);
    assert_boxed(&app, &tabs[0], "long name", cx);
    assert_eq!(tabs[1].rect.w, 80., "the ordinary tab is as before");
    assert_gap(&app, &tabs[0], &tabs[1], "long name", cx);

    app.click(Fixture::tab_el(&short), cx);
    app.click(Fixture::close_el(&short), cx);
    app.frame(cx);
    assert_eq!(rect_of(&app, "tab-gap", cx), None, "alone: no gap");
    assert_boxed(&app, &strip(cx).tabs[0], "alone", cx);
}

// Breaks (bug): the line on every tab, or not on the temporary one.
#[gpui_kit::test]
fn only_the_temporary_tab_s_tooltip_says_that_it_is_temporary(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, LKIND_ALONE, Some(&folder));
    let state = contract::TabLook { tooltip: ("src/a.rs".into(), Some("Read-only".into())), ..look("a.rs") };
    let stated = app.add_look("lkind", state, cx);
    // Its tooltip says no more than its label, so an ordinary tab has none.
    let plain = app.add_look("lkind", contract::TabLook { tooltip: ("b.rs".into(), None), ..look("b.rs") }, cx);
    assert_eq!(app.drawn_tab(&stated, cx).tooltip_hint, None);

    for item in [&stated, &plain] {
        assert!(cx.update(|cx| app.app.update(cx, |window, cx| window.make_preview(item.number.get(), cx))));
        app.frame(cx);
        let tab = app.drawn_tab(item, cx);
        assert_eq!(tab.tooltip_hint.as_deref(), Some(HINT));
        let other = if item.number == stated.number { &plain } else { &stated };
        assert_eq!(app.drawn_tab(other, cx).tooltip_hint, None);
        cx.update_window(app.window.into(), |_, window, cx| window.double_click(Fixture::tab_el(item), cx)).unwrap();
        cx.run_until_parked();
        app.frame(cx);
        assert_eq!(app.drawn_tab(item, cx).tooltip_hint, None, "kept");
    }
    assert_eq!(app.drawn_tab(&stated, cx).tooltip, ("src/a.rs".to_string(), Some("Read-only".to_string())));
}

// Breaks (bug): the temporary tab opens out of sight, at the far left of a strip scrolled to its end.
#[gpui_kit::test]
fn a_click_in_the_tree_scrolls_the_strip_to_the_temporary_tab(cx: &mut TestAppContext) {
    let names: Vec<String> = (10..40).map(|n| format!("{n}.txt")).chain(["0.txt".into()]).collect();
    let (_guard, folder) = text_files(&names.iter().map(String::as_str).collect::<Vec<_>>());
    let app = open_list(cx, ALL, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 31);
    for (n, name) in names[..30].iter().enumerate() {
        app.open_file(folder.join(name).to_str().unwrap(), Opening::Keep, cx);
        app.wait_until("the tab", cx, |a, cx| a.panels(cx).iter().map(|p| p.tabs.len()).sum::<usize>() == n + 2);
    }
    app.frame(cx);
    let panel = app.panel_with("10.txt", cx).id;
    let in_view = |name: &str, cx: &mut TestAppContext| {
        app.frame(cx);
        let strip = app.strip(panel, cx);
        let tab = strip.tabs.iter().find(|tab| tab.label.text == name).expect("the tab").rect;
        tab.x >= strip.panel_rect.x && right(tab) <= right(strip.panel_rect)
    };
    assert!(in_view("39.txt", cx) && !in_view("10.txt", cx), "scrolled to the end");

    app.click_file("0.txt", cx);
    app.wait_until("the temporary tab", cx, |a, cx| a.order(panel, cx).len() == 31);
    assert_eq!(app.order(panel, cx)[0], "0.txt");
    assert!(in_view("0.txt", cx));

    app.open_file(folder.join("39.txt").to_str().unwrap(), Opening::Keep, cx);
    assert!(in_view("39.txt", cx) && !in_view("0.txt", cx), "scrolled away");
    app.click_file("0.txt", cx);
    assert!(in_view("0.txt", cx), "also when the file is open already");
}

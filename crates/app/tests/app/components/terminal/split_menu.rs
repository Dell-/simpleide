//! The strip menu (Split Right, Split Down): opening, closing, keys, rooms.

use super::*;

// After the two split rows the strip menu has four rows that move the panel to an edge of the work area. With one panel they are disabled, with a reason.
const SPLIT_ROWS: [&str; 6] = ["Split Right", "Split Down", "Move Left", "Move Right", "Move Up", "Move Down"];

#[gpui_kit::test]
fn split_right_puts_a_new_panel_with_one_new_terminal_right_of_the_panel_and_focuses_it(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    let before = app.panel_rect(first, cx);
    let second = app.split(first, cx);
    let panels = app.panels(cx);
    assert_eq!(panels.iter().map(|p| p.tabs.clone()).collect::<Vec<_>>(), [["sh 1"], ["sh 2"]]);
    assert_eq!(app.focused_panel(cx), Some(second));
    assert_eq!(app.badge(cx), 2);
    assert_eq!(app.split_menu(cx), None, "the menu closes with the item");
    let (a, b) = (app.panel_rect(first, cx), app.panel_rect(second, cx));
    assert!(near(a.2, b.2) && near(a.2 + b.2 + LINE, before.2), "each takes half: {a:?} {b:?} of {before:?}");
    assert!(near(b.0, a.0 + a.2 + LINE) && near(a.1, b.1) && near(a.3, b.3), "right of the source: {a:?} {b:?}");
    assert!(app.shows(("divider", 0u32), cx), "a divider between them");
    app.run("echo in the second", cx);
    app.wait_for_line("in the second", cx);
    assert_eq!(app.active_tab(cx).as_deref(), Some("sh 2"), "typing goes to the new terminal");
}

#[gpui_kit::test]
fn split_down_puts_a_new_panel_below_the_panel_with_the_same_width_and_focuses_it(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    let before = app.panel_rect(first, cx);
    let second = app.split_down(first, cx);
    assert_eq!(app.focused_panel(cx), Some(second));
    assert_eq!(app.badge(cx), 2);
    let (a, b) = (app.panel_rect(first, cx), app.panel_rect(second, cx));
    assert!(near(a.2, before.2) && near(b.2, before.2), "full width each: {a:?} {b:?}");
    assert!(near(a.3 + b.3 + LINE, before.3) && near(b.1, a.1 + a.3 + LINE), "below the source: {a:?} {b:?}");
    app.run("echo below", cx);
    app.wait_for_line("below", cx);
    assert_eq!(app.active_tab(cx).as_deref(), Some("sh 2"));
}

#[gpui_kit::test]
fn four_actions_make_a_two_by_two_grid_read_a_c_b_d(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let a = app.panels(cx)[0].id;
    let b = app.split(a, cx);
    let c = app.split_down(a, cx);
    let d = app.split_down(b, cx);
    let order: Vec<u32> = app.shown_panels(cx).iter().map(|p| p.id).collect();
    assert_eq!(order, [a, c, b, d], "reading order, 13.4");
    let (ra, rb, rc, rd) = (app.panel_rect(a, cx), app.panel_rect(b, cx), app.panel_rect(c, cx), app.panel_rect(d, cx));
    assert!(
        near(ra.0, rc.0) && near(rb.0, rd.0) && near(ra.1, rb.1) && near(rc.1, rd.1),
        "{ra:?} {rb:?} {rc:?} {rd:?}"
    );
    assert!(rb.0 > ra.0 && rc.1 > ra.1 && near(ra.2, rc.2) && near(rb.2, rd.2));
}

#[gpui_kit::test]
fn a_secondary_click_on_a_tab_opens_the_menu_at_the_pointer_and_does_not_select_the_tab(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    app.click_in(first, "new-terminal", cx);
    assert_eq!(app.active_tab(cx).as_deref(), Some("sh 2"));
    assert_eq!(app.split_menu(cx), None);
    app.right_click_in(first, app.numbered("tab", "sh 1", cx), cx);
    let rows = app.menu(cx);
    let texts: Vec<_> = rows.iter().map(|r| (r.0.as_str(), r.2, r.3)).collect();
    // A tab's menu begins with the closing items.
    assert_eq!(
        texts,
        [
            ("Close", true, false),
            ("Close Others", true, false),
            ("Close to the Right", true, false),
            ("Close to the Left", false, false),
            ("Close All", true, false),
            ("Rename…", true, false),
            ("Give to Agent", true, false),
            ("Split Right", true, false),
            ("Split Down", true, false),
            ("Move Left", false, false),
            ("Move Right", false, false),
            ("Move Up", false, false),
            ("Move Down", false, false)
        ],
        "nothing highlighted; the move rows are off with one panel"
    );
    assert!(rows[6..9].iter().all(|r| r.1.is_empty()), "an enabled split row has no reason: {rows:?}");
    assert!(rows[9..].iter().all(|r| !r.1.is_empty()), "a disabled move row says why: {rows:?}");
    assert_eq!(app.active_tab(cx).as_deref(), Some("sh 2"), "the tab under the pointer is not activated");
    let tab = app.rect(app.numbered("tab", "sh 1", cx), cx);
    let menu = app.rect("split-menu", cx);
    assert!(near(menu.0, tab.0 + tab.2 / 2.0) && near(menu.1, tab.1 + tab.3 / 2.0), "at the pointer: {menu:?} {tab:?}");
    assert!(menu.2 >= 200.0 - 0.01, "at least 200 px wide: {menu:?}");
    assert!(near(app.rect("split-right", cx).3, 28.0) && near(app.rect("split-down", cx).3, 28.0), "rows of 28 px");
}

#[gpui_kit::test]
fn a_secondary_click_on_the_empty_strip_plus_or_restart_opens_the_same_menu_and_does_nothing_else(
    cx: &mut TestAppContext,
) {
    let (_guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    for id in ["strip-empty", "new-terminal", "restart-terminal"] {
        app.right_click_in(first, id, cx);
        let texts: Vec<_> = app.menu(cx).into_iter().map(|r| r.0).collect();
        assert_eq!(texts, SPLIT_ROWS, "{id}");
        assert_eq!(app.restart_confirm(cx), None, "{id}: no confirmation");
        assert_eq!(app.tabs(cx), ["sh 1"], "{id}: no new terminal");
        app.keys("escape", cx);
        assert_eq!(app.split_menu(cx), None);
    }
}

#[gpui_kit::test]
fn a_secondary_click_while_the_menu_is_open_opens_it_again_at_the_new_place(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    app.right_click_in(first, "strip-empty", cx);
    let at = app.rect("split-menu", cx);
    app.right_click_in(first, "new-terminal", cx);
    let again = app.rect("split-menu", cx);
    assert!(app.split_menu(cx).is_some() && (again.0 - at.0).abs() > 1.0, "{at:?} {again:?}");
}

#[gpui_kit::test]
fn a_click_outside_closes_the_menu_and_does_nothing_else(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    app.click_in(first, "new-terminal", cx);
    app.right_click_in(first, "strip-empty", cx);
    app.click(app.numbered("tab", "sh 1", cx), cx);
    app.frame(cx);
    assert_eq!(app.split_menu(cx), None);
    assert_eq!(app.active_tab(cx).as_deref(), Some("sh 2"), "the click did not select the tab");
    assert_eq!(app.panels(cx).len(), 1);
}

#[gpui_kit::test]
fn the_menu_closes_when_the_window_resizes(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    app.right_click_in(first, "strip-empty", cx);
    app.resize(1000., 700., cx);
    assert_eq!(app.split_menu(cx), None);
}

#[gpui_kit::test]
fn a_secondary_click_on_a_tab_or_plus_leaves_the_focus_in_the_terminal_after_escape_or_an_outside_click(
    cx: &mut TestAppContext,
) {
    let (_guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    for id in [app.numbered("tab", "sh 1", cx), "new-terminal".to_string()] {
        app.right_click_in(first, id.clone(), cx);
        app.keys("escape", cx);
        app.frame(cx);
        assert!(app.terminal_focused(cx), "{id}: Escape");
        app.run("echo typed", cx);
        app.wait_for_line("typed", cx);
        app.right_click_in(first, id.clone(), cx);
        app.click("kind-terminal", cx);
        app.frame(cx);
        assert_eq!(app.split_menu(cx), None);
        assert!(app.terminal_focused(cx), "{id}: outside click");
    }
}

#[gpui_kit::test]
fn a_secondary_click_outside_the_work_area_closes_the_menu(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    app.right_click_in(first, "strip-empty", cx);
    let mut window = VisualTestContext::from_window(app.window.into(), cx);
    window.simulate_mouse_down(point(px(100.), px(300.)), MouseButton::Right, Modifiers::default());
    window.simulate_mouse_up(point(px(100.), px(300.)), MouseButton::Right, Modifiers::default());
    app.frame(cx);
    assert_eq!(app.split_menu(cx), None);
}

#[gpui_kit::test]
fn the_menu_closes_when_another_panel_goes(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    app.split(first, cx);
    app.run("(sleep 1; kill -9 $$) &", cx);
    app.right_click_in(first, "strip-empty", cx);
    assert!(app.split_menu(cx).is_some());
    app.wait_until("the other panel to go", cx, |this, cx| this.panels(cx).len() == 1);
    assert_eq!(app.split_menu(cx), None);
}

#[gpui_kit::test]
fn the_menu_closes_when_its_terminal_ends_and_its_panel_goes(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    let second = app.split(first, cx);
    app.run("(sleep 1; kill -9 $$) &", cx);
    app.right_click_in(second, "strip-empty", cx);
    assert!(app.split_menu(cx).is_some());
    app.wait_until("the panel to go", cx, |this, cx| this.panels(cx).len() == 1);
    assert_eq!(app.split_menu(cx), None);
}

#[gpui_kit::test]
fn the_menu_closes_when_the_open_folder_goes(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let proj = folder.join("proj");
    std::fs::create_dir(&proj).unwrap();
    let app = open(cx, Some(&proj));
    app.wait_for_files("listing", cx, |a, cx| a.has_tree(cx));
    let first = app.panels(cx)[0].id;
    app.right_click_in(first, "strip-empty", cx);
    std::fs::remove_dir(&proj).unwrap();
    app.wait_for_files("gone", cx, |a, cx| a.is_gone(cx));
    assert_eq!(app.split_menu(cx), None);
    app.right_click_in(first, "strip-empty", cx);
    let rows = app.menu(cx);
    for row in rows.iter().take(2) {
        assert_eq!((row.1.as_str(), row.2), ("the folder no longer exists", false), "{row:?}");
    }
    app.click("split-right", cx);
    app.click("split-down", cx);
    assert_eq!(app.panels(cx).len(), 1, "a disabled item does nothing");
    assert!(app.split_menu(cx).is_some(), "and the menu stays open");
}

#[gpui_kit::test]
fn down_up_enter_and_space_work_inside_the_open_menu(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    app.right_click_in(first, "strip-empty", cx);
    let selected = |app: &Fixture, cx: &mut TestAppContext| app.menu(cx).iter().position(|r| r.3);
    assert_eq!(selected(&app, cx), None);
    app.keys("down", cx);
    assert_eq!(selected(&app, cx), Some(0));
    app.keys("down", cx);
    assert_eq!(selected(&app, cx), Some(1));
    app.keys("down", cx);
    assert_eq!(selected(&app, cx), Some(1), "stops at the end");
    app.keys("up", cx);
    assert_eq!(selected(&app, cx), Some(0));
    app.press_enter(cx);
    app.frame(cx);
    assert_eq!(app.split_menu(cx), None);
    assert_eq!(app.shown_panels(cx).len(), 2, "Enter used Split Right");
    let second = app.focused_panel(cx).unwrap();
    app.right_click_in(second, "strip-empty", cx);
    app.keys("up", cx);
    assert_eq!(selected(&app, cx), Some(5), "Up from nothing highlights the last (Move Down, enabled with two panels)");
    for _ in 0..4 {
        app.keys("up", cx);
    }
    assert_eq!(selected(&app, cx), Some(1));
    app.press_key("space", cx);
    app.frame(cx);
    assert_eq!(app.shown_panels(cx).len(), 3, "Space used Split Down");
}

#[gpui_kit::test]
fn shift_f10_on_a_focused_tab_or_plus_opens_the_menu_with_the_first_item_highlighted(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    // From no focus, n presses of Tab reach the nth stop: the gear, the Open Project button, the eye,
    // the tree, the tab, +, Restart.
    let mut places = Vec::new();
    for presses in 1..=6 {
        app.blur(cx);
        for _ in 0..presses {
            app.keys("tab", cx);
        }
        app.keys("shift-f10", cx);
        app.frame(cx);
        if app.split_menu(cx).is_none() {
            continue;
        }
        assert_eq!(app.menu(cx).iter().position(|r| r.3), Some(0), "the first enabled item");
        let menu = app.rect("split-menu", cx);
        let at = |c: Rect| near(menu.0, c.0) && (menu.1 - (c.1 + c.3)).abs() <= 1.01;
        let (tab, plus) = (app.rect(app.numbered("tab", "sh 1", cx), cx), app.rect("new-terminal", cx));
        assert!(at(tab) || at(plus), "at the focused control's bottom-left: {menu:?} {tab:?} {plus:?}");
        places.push((presses, at(tab)));
        app.keys("escape", cx);
        app.frame(cx);
    }
    assert_eq!(places, [(5, true), (6, false)], "the tab, then +; the other stops (Restart Terminal too) have no menu");
    assert_eq!(app.panels(cx).len(), 1);
}

#[gpui_kit::test]
fn the_menu_is_not_opened_by_shift_f10_in_the_terminal(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    app.keys("shift-f10", cx);
    app.frame(cx);
    assert_eq!(app.split_menu(cx), None);
}

#[gpui_kit::test]
fn each_item_is_disabled_alone_with_not_enough_room_and_there_is_no_fallback(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    // Wide, but only two halves of 140 px of height fit once.
    let app = open_sized(cx, size(px(1280.), px(400.)), Some(&folder), "/bin/sh", None);
    let first = app.panels(cx)[0].id;
    app.right_click_in(first, "strip-empty", cx);
    assert!(app.menu(cx).iter().take(2).all(|r| r.2), "both fit in the empty field");
    app.keys("escape", cx);
    let second = app.split_down(first, cx);
    app.right_click_in(first, "strip-empty", cx);
    let rows = app.menu(cx);
    assert_eq!((rows[0].1.as_str(), rows[0].2), ("", true), "Split Right still fits: {rows:?}");
    assert_eq!((rows[1].1.as_str(), rows[1].2), ("not enough room", false), "Split Down does not: {rows:?}");
    app.click("split-down", cx);
    assert_eq!(app.panels(cx).len(), 2, "a disabled item does nothing");
    assert!(app.split_menu(cx).is_some(), "and the menu stays open");
    app.click("split-right", cx);
    let panels = app.shown_panels(cx);
    assert_eq!(panels.len(), 3);
    let (a, c) = (app.panel_rect(first, cx), app.panel_rect(panels.iter().map(|p| p.id).max().unwrap(), cx));
    assert!(c.0 > a.0 && near(c.1, a.1), "the new panel is right of the first, never below: {a:?} {c:?}");
    assert!(app.panel_rect(second, cx).1 > a.1);
}

#[gpui_kit::test]
fn split_down_alone_fits_in_a_narrow_window_and_split_right_says_why_not(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    // The side bar leaves less than 2 x 220 + 1 of width, and more than 2 x 140 + 1 of height.
    let app = open_sized(cx, size(px(640.), px(800.)), Some(&folder), "/bin/sh", None);
    let first = app.panels(cx)[0].id;
    let a = app.panel_rect(first, cx);
    app.right_click_in(first, "strip-empty", cx);
    let rows = app.menu(cx);
    assert_eq!((rows[0].1.as_str(), rows[0].2), ("not enough room", false), "{rows:?}");
    assert_eq!((rows[1].1.as_str(), rows[1].2), ("", true), "{rows:?}");
    assert!(app.menu(cx)[0].0 == "Split Right", "labels are never cut or replaced");
    app.click("split-right", cx);
    assert_eq!(app.panels(cx).len(), 1);
    app.click("split-down", cx);
    let second = app.panels(cx)[1].id;
    let (a2, b) = (app.panel_rect(first, cx), app.panel_rect(second, cx));
    assert!(near(a2.2, a.2) && near(b.2, a.2), "full width each: {a2:?} {b:?}");
    assert!(b.1 > a2.1 && a2.3 >= MIN_H - 0.01 && b.3 >= MIN_H - 0.01);
}

#[gpui_kit::test]
fn with_neither_axis_fitting_both_items_are_disabled_and_the_menu_still_opens(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_sized(cx, size(px(640.), px(400.)), Some(&folder), "/bin/sh", None);
    let first = app.panels(cx)[0].id;
    app.split_down(first, cx);
    for p in app.shown_panels(cx) {
        app.right_click_in(p.id, "strip-empty", cx);
        let rows = app.menu(cx);
        for row in rows.iter().take(2) {
            assert_eq!((row.1.as_str(), row.2), ("not enough room", false), "{row:?}");
        }
        app.keys("down", cx);
        assert_eq!(app.menu(cx).iter().position(|r| r.3), Some(2), "Down skips the disabled split items: the first move row");
        app.click("split-right", cx);
        assert!(app.split_menu(cx).is_some(), "a disabled item does nothing and the menu stays open");
        app.keys("escape", cx);
    }
    assert_eq!(app.panels(cx).len(), 2);
    for p in app.shown_panels(cx) {
        let r = app.panel_rect(p.id, cx);
        assert!(r.2 >= MIN_W - 0.01 && r.3 >= MIN_H - 0.01, "the minimums are kept: {r:?}");
    }
}

#[gpui_kit::test]
fn each_panel_has_its_own_tabs_and_plus_adds_a_tab_to_its_own_panel(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    let second = app.split(first, cx);
    app.click_in(first, "new-terminal", cx);
    let panels = app.panels(cx);
    assert_eq!(panels[0].tabs, ["sh 1", "sh 3"]);
    assert_eq!(panels[1].tabs, ["sh 2"]);
    assert_eq!(app.focused_panel(cx), Some(first), "the panel that got the tab takes the focus");
    assert_eq!(app.badge(cx), 3);
    app.click_in(second, "restart-terminal", cx);
    app.click("restart-confirm-restart", cx);
    assert_eq!(app.panels(cx)[1].tabs, ["sh 2"], "restart works on the panel where it was clicked");
}

#[gpui_kit::test]
fn both_items_stay_disabled_while_the_panels_overflow_and_plus_still_works(cx: &mut TestAppContext) {
    let (_guard, app) = three_panels(cx);
    app.resize(800.0, 800.0, cx);
    let focused = app.focused_panel(cx).unwrap();
    app.right_click_in(focused, "strip-empty", cx);
    for row in app.menu(cx).into_iter().take(2) {
        assert_eq!((row.1.as_str(), row.2), ("not enough room", false), "{row:?}");
    }
    app.keys("escape", cx);
    app.click_in(focused, "new-terminal", cx);
    assert_eq!(app.badge(cx), 4, "a tab adds no panel");
    app.resize(1280.0, 800.0, cx);
    app.right_click_in(focused, "strip-empty", cx);
    let rows = app.menu(cx);
    assert!(!rows[0].2 && rows[1].2, "below the panel: the lower half keeps 140 px, the right half is too narrow");
}

// Breaks (bug): a move row does nothing or moves the panel the wrong way (left for
// right, the whole field instead of the panel's half), or takes the other panels' room.
#[gpui_kit::test]
fn move_left_and_move_down_put_the_panel_at_that_edge_of_the_work_area(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    let second = app.split(first, cx);
    // [first | second]: the second moves to the left edge.
    app.right_click_in(second, "strip-empty", cx);
    app.click("move-left", cx);
    assert_eq!(app.split_menu(cx), None, "the menu closes with the use");
    let (a, b) = (app.panel_rect(first, cx), app.panel_rect(second, cx));
    assert!(b.0 < a.0 && near(a.1, b.1) && near(a.3, b.3), "the second is now left of the first: {a:?} {b:?}");
    assert_eq!(app.badge(cx), 2, "no terminal was made or lost");
    // The first moves to the bottom edge: below the second, each the full width.
    app.right_click_in(first, "strip-empty", cx);
    app.click("move-down", cx);
    let (a, b) = (app.panel_rect(first, cx), app.panel_rect(second, cx));
    assert!(a.1 > b.1 && near(a.2, b.2), "the first is now below the second, as wide: {a:?} {b:?}");
}

// Breaks (bug): a tab cannot be named by a double click or from its menu, Escape keeps what was typed, the keys go on into the
// field after Enter, or an emptied name does not bring the terminal's own one back.
#[gpui_kit::test]
fn a_terminal_tab_is_named_by_the_user(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let twice = |app: &Fixture, name: &str, cx: &mut TestAppContext| {
        let (x, y, w, h) = app.rect(app.numbered("tab", name, cx), cx);
        let at = gpui_kit::point(gpui_kit::px(x + w / 3.), gpui_kit::px(y + h / 2.));
        let mut window = gpui_kit::VisualTestContext::from_window(app.window.into(), cx);
        for click_count in [1, 2] {
            let (button, modifiers) = (gpui_kit::MouseButton::Left, gpui_kit::Modifiers::default());
            window.simulate_event(gpui_kit::MouseDownEvent { button, position: at, modifiers, click_count, first_mouse: false });
            window.simulate_event(gpui_kit::MouseUpEvent { button, position: at, modifiers, click_count });
        }
        app.frame(cx);
    };
    twice(&app, "sh 1", cx);
    assert!(app.shows("tab-rename", cx));
    cx.simulate_input(app.window.into(), "build");
    app.press_enter(cx);
    assert_eq!(app.tabs(cx), ["build"]);
    app.run("echo keys-are-back", cx);
    app.wait_for_line("keys-are-back", cx);

    let panel = app.panels(cx)[0].id;
    app.right_click_in(panel, app.numbered("tab", "build", cx), cx);
    cx.update_window(app.window.into(), |_, window, cx| window.within("split-menu").click("rename", cx)).unwrap();
    app.frame(cx);
    cx.simulate_input(app.window.into(), "no");
    app.keys("escape", cx);
    app.frame(cx);
    assert!(!app.shows("tab-rename", cx));
    assert_eq!(app.tabs(cx), ["build"]);

    app.click_in(panel, "new-terminal", cx);
    assert_eq!(app.tabs(cx), ["build", "sh 2"], "the number of the named one stays taken");
    twice(&app, "build", cx);
    app.keys("backspace", cx);
    app.press_enter(cx);
    assert_eq!(app.tabs(cx), ["sh 1", "sh 2"]);
}

// Breaks (bug): a row's icon is not in the program, so the row has an empty place.
#[test]
fn the_menus_icons_are_in_the_program() {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::IconName as Lucide;
    let tab = [Lucide::Bot, Lucide::UserRound, Lucide::Columns2, Lucide::Rows2];
    let moves = [Lucide::PanelLeft, Lucide::PanelRight, Lucide::PanelTop, Lucide::PanelBottom];
    let tree = [Lucide::FilePlus, Lucide::FolderPlus, Lucide::Terminal];
    for icon in tab.into_iter().chain(moves).chain(tree) {
        assert!(::frame::test_support::AppAssets.load(&icon.path()).unwrap().is_some(), "{}", icon.path());
    }
}

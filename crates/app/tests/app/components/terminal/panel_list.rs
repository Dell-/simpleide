//! The panel list, Hide All and Show All.

use super::*;

#[gpui_kit::test]
fn a_click_outside_closes_the_panel_list_with_no_change(cx: &mut TestAppContext) {
    let (_guard, app) = three_panels(cx);
    app.click("kind-terminal", cx);
    assert!(app.list(cx).is_some());
    let first = app.panels(cx)[0].id;
    app.click(("panel", first), cx);
    assert!(app.list(cx).is_none());
    assert_eq!(app.shown_panels(cx).len(), 3);
}

#[gpui_kit::test]
fn a_row_acts_like_the_icon_for_its_panel_and_the_list_closes(cx: &mut TestAppContext) {
    let (_guard, app) = three_panels(cx);
    let ids: Vec<u32> = app.panels(cx).iter().map(|p| p.id).collect();
    app.click("kind-terminal", cx);
    app.row(0, cx);
    assert!(app.list(cx).is_none(), "the list closes after a row is used");
    assert_eq!(app.focused_panel(cx), Some(ids[0]), "a shown panel's row focuses it");
    assert_eq!(app.shown_panels(cx).len(), 3, "and hides nothing");
    app.click("kind-terminal", cx);
    app.row(0, cx);
    assert_eq!(app.shown_panels(cx).len(), 2, "the focused panel's row hides it");
    assert!(app.panels(cx).iter().find(|p| p.id == ids[0]).is_some_and(|p| !p.shown));
    assert_eq!(app.focused_panel(cx), Some(ids[1]), "the focus goes to the panel that takes its space");
    assert_eq!(app.badge(cx), 3, "its terminal runs on");
}

#[gpui_kit::test]
fn hidden_panels_come_after_the_shown_ones_and_a_shown_one_returns_where_it_was(cx: &mut TestAppContext) {
    let (_guard, app) = three_panels(cx);
    let ids: Vec<u32> = app.panels(cx).iter().map(|p| p.id).collect();
    let before = app.panel_rect(ids[1], cx);
    app.click("kind-terminal", cx);
    app.row(1, cx); // the second panel, shown and not focused: focus it
    app.click("kind-terminal", cx);
    app.row(1, cx); // now focused: hide it
    assert!(!app.panels(cx).iter().find(|p| p.id == ids[1]).unwrap().shown);
    app.assert_fills_field_in_a_row(cx);
    app.click("kind-terminal", cx);
    let rows = app.list(cx).unwrap();
    assert_eq!(
        rows.iter().map(|r| (r.text.as_str(), r.checked)).collect::<Vec<_>>(),
        [
            ("Terminal panel 1", true),
            ("Terminal panel 2", true),
            ("Terminal panel 3", false),
            ("Hide All Terminal Panels", false)
        ],
        "the hidden panel is last and has no check"
    );
    assert_eq!(rows[2].detail, "sh 2");
    app.row(2, cx);
    assert_eq!(app.focused_panel(cx), Some(ids[1]), "showing focuses it");
    assert!(same_rects(&[app.panel_rect(ids[1], cx)], &[before]), "back in its old place with its old size");
}

#[gpui_kit::test]
fn hide_all_and_show_all_hide_and_bring_back_every_panel_where_it_was(cx: &mut TestAppContext) {
    let (_guard, app) = three_panels(cx);
    let ids: Vec<u32> = app.panels(cx).iter().map(|p| p.id).collect();
    let before = app.rects(cx);
    app.click("kind-terminal", cx);
    app.click("panel-list-all", cx);
    app.frame(cx);
    assert!(app.list(cx).is_none());
    assert!(app.shown_panels(cx).is_empty());
    assert!(app.shows_empty_state(cx));
    assert_eq!(app.icon(cx), KindState::Hidden);
    assert_eq!(app.badge(cx), 3, "they run on");
    assert_eq!(app.empty_lines(cx)[..3], ["All panels are hidden.", "Show Terminal", "3 running"]);
    app.click("kind-terminal", cx);
    let rows = app.list(cx).unwrap();
    assert_eq!(rows.last().unwrap().text, "Show All Terminal Panels");
    assert!(rows[..3].iter().all(|r| !r.checked));
    app.click("panel-list-all", cx);
    app.frame(cx);
    assert!(same_rects(&app.rects(cx), &before));
    assert_eq!(app.focused_panel(cx), Some(ids[2]), "the focus goes to the last focused panel");
}

#[gpui_kit::test]
fn the_empty_states_show_terminal_brings_back_every_hidden_panel(cx: &mut TestAppContext) {
    let (_guard, app) = three_panels(cx);
    app.click("kind-terminal", cx);
    app.click("panel-list-all", cx);
    app.frame(cx);
    app.click("show-terminal-empty", cx);
    app.frame(cx);
    assert_eq!(app.shown_panels(cx).len(), 3);
}

#[gpui_kit::test]
fn a_hidden_panels_row_is_disabled_with_the_reason_when_showing_it_would_not_fit(cx: &mut TestAppContext) {
    let (_guard, app) = three_panels(cx);
    for row in [2, 1] {
        app.click("kind-terminal", cx);
        app.row(row, cx); // the focused panel's row hides it; the focus moves left
    }
    assert_eq!(app.shown_panels(cx).len(), 1);
    app.resize(640.0, 800.0, cx); // 360 wide: one panel fits, two do not
    app.click("kind-terminal", cx);
    let rows = app.list(cx).unwrap();
    assert!(rows[0].enabled && rows[0].checked);
    for hidden in &rows[1..3] {
        assert!(!hidden.enabled, "{hidden:?}");
        assert!(hidden.detail.starts_with("not enough room - "), "{hidden:?}");
    }
    assert!(rows[3].enabled, "Hide rows are never disabled");
    app.row(1, cx);
    assert!(app.list(cx).is_some(), "a click on a disabled row leaves the list open");
    assert_eq!(app.shown_panels(cx).len(), 1);
}

#[gpui_kit::test]
fn a_hidden_panels_row_is_disabled_once_the_room_is_used_by_the_others(cx: &mut TestAppContext) {
    let (_guard, app) = three_panels(cx);
    app.click("kind-terminal", cx);
    app.row(2, cx);
    app.click("kind-terminal", cx);
    app.row(1, cx); // panels 2 and 3 hidden, panel 1 shown
    app.resize(800.0, 800.0, cx); // 520 wide: two panels fit, three do not
    app.click("kind-terminal", cx);
    let rows = app.list(cx).unwrap();
    assert!(rows[1].enabled && rows[2].enabled, "each fits beside the first: {rows:?}");
    assert_eq!(rows.last().unwrap().text, "Hide All Terminal Panels", "one is shown, so Hide All");
    app.row(1, cx);
    assert_eq!(app.shown_panels(cx).len(), 2);
    app.click("kind-terminal", cx);
    let rows = app.list(cx).unwrap();
    assert!(!rows[2].enabled, "a third panel does not fit now");
}

#[gpui_kit::test]
fn the_empty_states_show_terminal_is_disabled_when_the_hidden_panels_would_not_fit_together(cx: &mut TestAppContext) {
    let (_guard, app) = three_panels(cx);
    app.click("kind-terminal", cx);
    app.click("panel-list-all", cx);
    app.frame(cx);
    app.resize(800.0, 800.0, cx);
    assert!(!app.empty_state_enabled(cx));
    app.click("show-terminal-empty", cx);
    assert!(app.shown_panels(cx).is_empty(), "a disabled button does nothing");
    app.click("kind-terminal", cx);
    let rows = app.list(cx).unwrap();
    assert_eq!(rows.last().unwrap().text, "Show All Terminal Panels");
    assert!(!rows.last().unwrap().enabled);
    app.row(0, cx);
    assert_eq!(app.shown_panels(cx).len(), 1, "each panel shows alone");
}

#[gpui_kit::test]
fn a_click_on_the_icon_while_the_panel_list_is_open_closes_it_and_the_terminal_takes_the_focus(
    cx: &mut TestAppContext,
) {
    let (_guard, app) = three_panels(cx);
    app.click("kind-terminal", cx);
    assert!(app.list(cx).is_some());
    app.click("kind-terminal", cx);
    app.frame(cx);
    assert!(app.list(cx).is_none(), "the press closes the list, the release does not open it again");
    assert!(app.terminal_focused(cx));
    assert_eq!(app.shown_panels(cx).len(), 3, "no change");
    app.click("kind-terminal", cx);
    assert!(app.list(cx).is_some(), "a later click opens it again");
}

#[gpui_kit::test]
fn a_divider_lights_after_300_ms_of_hover_and_goes_out_on_leave(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    app.split(first, cx);
    assert_eq!(app.lit_divider(cx), None);
    app.hover(("divider", 0u32), cx);
    cx.executor().advance_clock(Duration::from_millis(299));
    cx.run_until_parked();
    assert_eq!(app.lit_divider(cx), None, "not yet");
    cx.executor().advance_clock(Duration::from_millis(2));
    cx.run_until_parked();
    assert_eq!(app.lit_divider(cx), Some(0));
    app.hover(("panel", first), cx);
    assert_eq!(app.lit_divider(cx), None, "the pointer left");
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert_eq!(app.lit_divider(cx), None, "the timer of the left divider is gone");
}

#[gpui_kit::test]
fn a_press_that_closed_the_panel_list_on_the_icon_does_not_reopen_it_when_the_pointer_moved_a_pixel(
    cx: &mut TestAppContext,
) {
    let (_guard, app) = three_panels(cx);
    app.click("kind-terminal", cx);
    assert!(app.list(cx).is_some());
    let (x, y, w, h) = app.rect("kind-terminal", cx);
    let press = point(px(x + w / 2.), px(y + h / 2.));
    let mut pointer = app.pointer(cx);
    pointer.simulate_mouse_down(press, MouseButton::Left, Modifiers::default());
    pointer.simulate_mouse_up(point(press.x + px(1.), press.y), MouseButton::Left, Modifiers::default());
    app.frame(cx);
    assert!(app.list(cx).is_none(), "the release one pixel off is still the click that closed it");
}

#[gpui_kit::test]
fn the_pointer_on_a_list_row_draws_the_outline_round_that_panel_only(cx: &mut TestAppContext) {
    let (_guard, app) = three_panels(cx);
    let ids: Vec<u32> = app.panels(cx).iter().map(|p| p.id).collect();
    app.click("kind-terminal", cx);
    assert!(!app.shows("panel-outline", cx));
    app.hover(("panel-row", 0u32), cx);
    app.frame(cx);
    assert_eq!(app.rect("panel-outline", cx), app.panel_rect(ids[0], cx));
    app.hover(("panel-row", 1u32), cx);
    app.frame(cx);
    assert_eq!(app.rect("panel-outline", cx), app.panel_rect(ids[1], cx));
    app.keys("escape", cx);
    app.frame(cx);
    assert!(!app.shows("panel-outline", cx));
}

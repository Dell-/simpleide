//! Several Terminal panels: the dividers, the squeeze, hover on a divider.

use super::*;

pub(crate) const LINE: f32 = 1.0;
pub(crate) const MIN_W: f32 = 220.0;
pub(crate) const MIN_H: f32 = 140.0;

/// The panel's rectangle on screen: x, y, width, height.
pub(crate) type Rect = (f32, f32, f32, f32);

impl Fixture {
    pub(crate) fn panels(&self, cx: &mut TestAppContext) -> Vec<PanelSummary> {
        cx.update(|cx| self.app.read(cx).terminal_panels(cx))
    }

    pub(crate) fn shown_panels(&self, cx: &mut TestAppContext) -> Vec<PanelSummary> {
        self.panels(cx).into_iter().filter(|p| p.shown).collect()
    }

    pub(crate) fn focused_panel(&self, cx: &mut TestAppContext) -> Option<u32> {
        cx.update(|cx| self.app.read(cx).focused_panel(cx))
    }

    pub(crate) fn rect(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) -> Rect {
        let id = id.into();
        cx.update_window(self.window.into(), |_, window, _| {
            let b = window.find(id).bounds();
            (f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height))
        })
        .unwrap()
    }

    pub(crate) fn panel_rect(&self, panel: u32, cx: &mut TestAppContext) -> Rect {
        self.rect(("panel", panel), cx)
    }

    /// Clicks a control that every panel has, in the given panel.
    pub(crate) fn click_in(&self, panel: u32, id: &'static str, cx: &mut TestAppContext) {
        cx.update_window(self.window.into(), |_, window, cx| window.within(("panel", panel)).click(id, cx)).unwrap();
        cx.run_until_parked();
        self.frame(cx);
    }

    /// A secondary click on the control of the panel's strip.
    pub(crate) fn right_click_in(&self, panel: u32, id: impl Into<ElementId>, cx: &mut TestAppContext) {
        let right = ClickOptions::new().with_button(MouseButton::Right);
        cx.update_window(self.window.into(), |_, window, cx| {
            window.within(("panel", panel)).click_with_options(id, right, cx)
        })
        .unwrap();
        cx.run_until_parked();
        self.frame(cx);
    }

    /// The tab strip's menu while it is open.
    pub(crate) fn split_menu(&self, cx: &mut TestAppContext) -> Option<Vec<ListRow>> {
        cx.update(|cx| self.app.read(cx).split_menu(cx))
    }

    /// The menu's rows as (text, reason, enabled, highlighted).
    pub(crate) fn menu(&self, cx: &mut TestAppContext) -> Vec<(String, String, bool, bool)> {
        let rows = self.split_menu(cx).expect("the menu is open");
        rows.into_iter().map(|r| (r.text, r.detail, r.enabled, r.selected)).collect()
    }

    /// Opens the panel's menu on its empty strip, uses the item and returns the new panel.
    pub(crate) fn split_with(&self, panel: u32, item: &'static str, cx: &mut TestAppContext) -> u32 {
        let before: Vec<u32> = self.panels(cx).iter().map(|p| p.id).collect();
        self.right_click_in(panel, "strip-empty", cx);
        self.click(item, cx);
        self.frame(cx);
        let after = self.panels(cx);
        after.iter().map(|p| p.id).find(|id| !before.contains(id)).expect("the menu item makes a panel")
    }

    /// Split Right of the panel; returns the new panel.
    pub(crate) fn split(&self, panel: u32, cx: &mut TestAppContext) -> u32 {
        self.split_with(panel, "split-right", cx)
    }

    pub(crate) fn split_down(&self, panel: u32, cx: &mut TestAppContext) -> u32 {
        self.split_with(panel, "split-down", cx)
    }

    pub(crate) fn resize(&self, width: f32, height: f32, cx: &mut TestAppContext) {
        VisualTestContext::from_window(self.window.into(), cx).simulate_resize(size(px(width), px(height)));
        cx.run_until_parked();
        self.frame(cx);
    }

    pub(crate) fn drag_divider(&self, n: u32, dx: f32, dy: f32, cx: &mut TestAppContext) {
        cx.update_window(self.window.into(), |_, window, cx| {
            let from = window.find(("divider", n)).bounds().center();
            window.drag(from, point(from.x + px(dx), from.y + px(dy)), cx)
        })
        .unwrap();
        cx.run_until_parked();
        self.frame(cx);
    }

    pub(crate) fn double_click_divider(&self, n: u32, cx: &mut TestAppContext) {
        cx.update_window(self.window.into(), |_, window, cx| window.double_click(("divider", n), cx)).unwrap();
        cx.run_until_parked();
        self.frame(cx);
    }

    pub(crate) fn list(&self, cx: &mut TestAppContext) -> Option<Vec<ListRow>> {
        cx.update(|cx| self.app.read(cx).panel_list(cx))
    }


    pub(crate) fn empty_state_enabled(&self, cx: &mut TestAppContext) -> bool {
        cx.update(|cx| self.app.read(cx).empty_state_enabled(cx))
    }

    pub(crate) fn lit_divider(&self, cx: &mut TestAppContext) -> Option<usize> {
        cx.update(|cx| self.app.read(cx).lit_divider(cx))
    }

    pub(crate) fn icon_has_focus(&self, cx: &mut TestAppContext) -> bool {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).terminal_icon_has_focus(window, cx))
            .unwrap()
    }

    pub(crate) fn empty_button_has_focus(&self, cx: &mut TestAppContext) -> bool {
        cx.update_window(self.window.into(), |_, window, cx| self.app.read(cx).empty_button_has_focus(window, cx))
            .unwrap()
    }

    pub(crate) fn row(&self, k: u32, cx: &mut TestAppContext) {
        self.click(("panel-row", k), cx);
        self.frame(cx);
    }

    pub(crate) fn rects(&self, cx: &mut TestAppContext) -> Vec<Rect> {
        self.shown_panels(cx).iter().map(|p| self.panel_rect(p.id, cx)).collect()
    }

    /// The panels (all shown ones) and the lines between them fill the field, in a row.
    pub(crate) fn assert_fills_field_in_a_row(&self, cx: &mut TestAppContext) {
        let field = self.rect("field", cx);
        let rects = self.rects(cx);
        let total: f32 = rects.iter().map(|r| r.2).sum::<f32>() + LINE * (rects.len() as f32 - 1.0);
        assert!((total - field.2).abs() < 0.6, "panels and lines are {total} wide in a field of {}", field.2);
        assert!((rects[0].0 - field.0).abs() < 0.6);
        for r in &rects {
            assert!((r.3 - field.3).abs() < 0.6, "a panel is as high as the field");
        }
    }
}

pub(crate) fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1.01
}

pub(crate) fn same_rects(a: &[Rect], b: &[Rect]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| near(x.0, y.0) && near(x.1, y.1) && near(x.2, y.2) && near(x.3, y.3))
}

/// Three panels side by side, the last focused, in the 1280 x 800 window.
pub(crate) fn three_panels(cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture) {
    let (guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    let second = app.split(first, cx);
    app.split(second, cx);
    (guard, app)
}

/// What the panel's strip draws on top of its active tab: the colour in the line's own id, set where it is painted.
fn drawn_top_line(app: &Fixture, panel: u32, cx: &mut TestAppContext) -> Vec<u32> {
    cx.update_window(app.window.into(), |_, window, _| {
        [0x0078d4u32, 0x2b2b2b]
            .into_iter()
            .filter(|c| window.within(("panel", panel)).try_find(("tab-top-line", *c)).is_some())
            .collect()
    })
    .unwrap()
}

#[gpui_kit::test]
fn the_accent_top_line_follows_the_active_panel(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    let second = app.split(first, cx);
    assert_eq!(app.focused_panel(cx), Some(second));
    assert_eq!((drawn_top_line(&app, second, cx), drawn_top_line(&app, first, cx)), (vec![0x0078d4], vec![0x2b2b2b]));
    app.click_in(first, "new-terminal", cx);
    assert_eq!(app.focused_panel(cx), Some(first));
    let drawn = (drawn_top_line(&app, first, cx), drawn_top_line(&app, second, cx));
    assert_eq!(drawn, (vec![0x0078d4], vec![0x2b2b2b]), "the lines swap with the active panel");
}

#[gpui_kit::test]
fn closing_the_last_tab_of_a_panel_removes_that_panel_and_the_other_takes_the_field(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    let second = app.split(first, cx);
    let field = app.rect("field", cx);
    app.run("exit", cx);
    app.wait_until("the second panel to go", cx, |this, cx| this.panels(cx).len() == 1);
    assert_eq!(app.panels(cx)[0].tabs, ["sh 1"]);
    assert_eq!(app.focused_panel(cx), Some(first), "the focus goes to the panel that takes the space");
    let r = app.panel_rect(first, cx);
    assert!(near(r.2, field.2) && near(r.3, field.3));
    assert!(!app.shows(("divider", 0u32), cx));
    assert!(!app.shows(("panel", second), cx));
    assert_eq!(app.icon(cx), KindState::Focused);
}

#[gpui_kit::test]
fn a_divider_drag_moves_the_share_between_its_neighbours_and_stops_at_their_minimums(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    let second = app.split(first, cx);
    let (a, b) = (app.panel_rect(first, cx), app.panel_rect(second, cx));
    app.drag_divider(0, 100.0, 0.0, cx);
    let (a2, b2) = (app.panel_rect(first, cx), app.panel_rect(second, cx));
    assert!(near(a2.2, a.2 + 100.0) && near(b2.2, b.2 - 100.0), "moved by 100: {a2:?} {b2:?}");
    assert!(near(b2.0, a2.0 + a2.2 + LINE));
    app.drag_divider(0, 5000.0, 0.0, cx);
    let (a3, b3) = (app.panel_rect(first, cx), app.panel_rect(second, cx));
    assert!(near(b3.2, MIN_W), "the far panel stops at its minimum: {b3:?}");
    assert!(near(a3.2 + b3.2 + LINE, a.2 + b.2 + LINE));
    app.drag_divider(0, -5000.0, 0.0, cx);
    assert!(near(app.panel_rect(first, cx).2, MIN_W));
    app.assert_fills_field_in_a_row(cx);
}

#[gpui_kit::test]
fn a_double_click_on_a_divider_gives_its_neighbours_equal_shares(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    let second = app.split(first, cx);
    let equal = (app.panel_rect(first, cx).2, app.panel_rect(second, cx).2);
    app.drag_divider(0, 150.0, 0.0, cx);
    assert!(!near(app.panel_rect(first, cx).2, equal.0));
    app.double_click_divider(0, cx);
    assert!(near(app.panel_rect(first, cx).2, equal.0) && near(app.panel_rect(second, cx).2, equal.1));
}

#[gpui_kit::test]
fn a_window_too_small_for_the_panels_squeezes_them_in_proportion_and_hides_nothing(cx: &mut TestAppContext) {
    let (_guard, app) = three_panels(cx);
    let big = app.rects(cx);
    app.resize(800.0, 800.0, cx);
    let squeezed = app.rects(cx);
    assert_eq!(app.shown_panels(cx).len(), 3, "nothing is hidden");
    assert_eq!(app.focused_panel(cx), app.panels(cx).last().map(|p| p.id), "the focus stays");
    app.assert_fills_field_in_a_row(cx);
    for r in &squeezed {
        assert!(r.2 < MIN_W, "all of them are squeezed below the minimum: {r:?}");
        assert!(near(r.2, squeezed[0].2) || near(r.2, squeezed[1].2), "equal minimums, equal widths");
    }
    assert!(near(squeezed[0].2, squeezed[1].2) && near(squeezed[1].2, squeezed[2].2));
    app.resize(1280.0, 800.0, cx);
    assert!(same_rects(&app.rects(cx), &big), "growing the window gives the old rectangles back");
}

#[gpui_kit::test]
fn the_dividers_of_squeezed_panels_do_not_move_and_a_double_click_does_nothing(cx: &mut TestAppContext) {
    let (_guard, app) = three_panels(cx);
    app.resize(800.0, 800.0, cx);
    let squeezed = app.rects(cx);
    app.drag_divider(0, 60.0, 0.0, cx);
    app.drag_divider(1, -60.0, 0.0, cx);
    assert!(same_rects(&app.rects(cx), &squeezed), "the drags changed nothing");
    app.double_click_divider(0, cx);
    assert!(same_rects(&app.rects(cx), &squeezed), "and so did the double click");
    app.resize(1280.0, 800.0, cx);
    let before = app.panel_rect(app.panels(cx)[0].id, cx);
    app.drag_divider(0, 20.0, 0.0, cx);
    assert!(near(app.panel_rect(app.panels(cx)[0].id, cx).2, before.2 + 20.0), "usable again when the window grows");
}

#[gpui_kit::test]
fn a_squeezed_panel_keeps_its_strip_and_is_clipped_to_its_rectangle(cx: &mut TestAppContext) {
    let (_guard, app) = three_panels(cx);
    app.resize(800.0, 800.0, cx);
    for p in app.shown_panels(cx) {
        let r = app.panel_rect(p.id, cx);
        let strip = cx
            .update_window(app.window.into(), |_, window, _| window.within(("panel", p.id)).find("tab-strip").bounds())
            .unwrap();
        assert!(near(f32::from(strip.size.height), 35.0), "the strip keeps its 35 px");
        assert!(f32::from(strip.right()) <= r.0 + r.2 + 0.5, "the strip stays inside the panel");
    }
}

#[gpui_kit::test]
fn the_icon_with_several_panels_opens_the_panel_list_in_reading_order(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    app.click_in(first, "new-terminal", cx);
    app.split(first, cx);
    assert!(app.list(cx).is_none());
    assert_eq!(app.tooltip(cx), "Terminal - 2 panels");
    app.click("kind-terminal", cx);
    let rows = app.list(cx).expect("the list is open");
    let texts: Vec<_> = rows.iter().map(|r| (r.text.as_str(), r.detail.as_str(), r.checked, r.selected)).collect();
    assert_eq!(
        texts,
        [
            ("Terminal panel 1", "sh 1, sh 2", true, false),
            ("Terminal panel 2", "sh 3", true, true),
            ("Hide All Terminal Panels", "", false, false)
        ]
    );
    assert_eq!(app.panels(cx).len(), 2, "opening the list changes nothing");
    app.keys("escape", cx);
    app.frame(cx);
    assert!(app.list(cx).is_none(), "Escape closes it");
    assert_eq!(app.icon(cx), KindState::Focused);
}

#[gpui_kit::test]
fn a_divider_the_pointer_leaves_before_300_ms_never_lights(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    app.split(first, cx);
    app.hover(("divider", 0u32), cx);
    cx.executor().advance_clock(Duration::from_millis(200));
    app.hover(("panel", first), cx);
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert_eq!(app.lit_divider(cx), None);
}

#[gpui_kit::test]
fn the_focus_goes_to_the_icon_when_the_empty_states_button_is_disabled_by_hide_all(cx: &mut TestAppContext) {
    let (_guard, app) = three_panels(cx);
    app.resize(800.0, 800.0, cx);
    app.click("kind-terminal", cx);
    app.click("panel-list-all", cx);
    app.frame(cx);
    assert!(!app.empty_state_enabled(cx));
    assert!(app.icon_has_focus(cx), "no enabled button, the kind's icon");
    assert!(!app.empty_button_has_focus(cx));
}

#[gpui_kit::test]
fn a_divider_lit_by_hover_goes_out_when_the_layout_changes_under_the_pointer(cx: &mut TestAppContext) {
    let (_guard, app) = opened(cx);
    let first = app.panels(cx)[0].id;
    app.split(first, cx);
    app.hover(("divider", 0u32), cx);
    cx.executor().advance_clock(Duration::from_millis(301));
    cx.run_until_parked();
    assert_eq!(app.lit_divider(cx), Some(0));
    app.run("exit", cx);
    app.wait_until("the second panel to go", cx, |this, cx| this.panels(cx).len() == 1);
    app.frame(cx);
    assert_eq!(app.lit_divider(cx), None, "the divider is gone, none is lit in its place");
}

#[gpui_kit::test]
fn a_divider_lit_by_hover_goes_out_when_a_window_resize_makes_it_inert(cx: &mut TestAppContext) {
    let (_guard, app) = three_panels(cx);
    app.hover(("divider", 0u32), cx);
    cx.executor().advance_clock(Duration::from_millis(301));
    cx.run_until_parked();
    assert_eq!(app.lit_divider(cx), Some(0));
    app.resize(800.0, 800.0, cx);
    assert_eq!(app.lit_divider(cx), None, "an inert divider is not lit");
}

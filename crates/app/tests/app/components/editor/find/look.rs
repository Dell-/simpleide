//! The bar's sizes and states: no status moves a control, and a pressed toggle is seen.

use gpui_kit::{SharedString, rgb, rgba};

use super::*;

const CONTROLS: [&str; 7] =
    ["find-field", "find-case", "find-word", "find-expression", "find-previous", "find-next", "find-close"];

fn count(current: Option<Current>, total: u64) -> FindStatus {
    FindStatus::Count { current, total, more: false, cut: false, line_end: false }
}

impl Fixture {
    fn open_find_bar(&self, replace: bool, cx: &mut TestAppContext) {
        let shortcut = match (cfg!(target_os = "macos"), replace) {
            (true, true) => "cmd-shift-f",
            (true, false) => "cmd-f",
            (false, true) => "ctrl-h",
            (false, false) => "ctrl-f",
        };
        self.type_key(shortcut, None, cx);
    }

    /// The bar open in a window of this width, and the bar's width, which is the panel's.
    fn bar_in(&self, window: f32, replace: bool, cx: &mut TestAppContext) -> f32 {
        self.resize(window, 800., cx);
        self.click_text(cx);
        self.open_find_bar(replace, cx);
        self.frame(cx);
        f32::from(self.bounds_of(SharedString::from("find-bar"), cx).size.width)
    }

    fn put_status(&self, status: FindStatus, cx: &mut TestAppContext) {
        let view = self.view(cx);
        cx.update(|cx| view.update(cx, |view, cx| view.show_find_status(status, cx)));
        self.frame(cx);
    }

    /// The fill and the border colour of the quads drawn on the element's rectangle.
    pub(crate) fn quads_on(
        &self,
        id: &'static str,
        cx: &mut TestAppContext,
    ) -> Vec<(gpui_kit::Background, gpui_kit::Hsla, f32)> {
        let bounds = self.bounds_of(SharedString::from(id), cx);
        cx.update_window(self.window.into(), |_, window, _| {
            let scale = window.scale_factor();
            let at = bounds.scale(scale);
            let quads = window.painted_quads().into_iter().filter(|quad| quad.bounds == at);
            quads.map(|quad| (quad.background, quad.border_color, f64::from(quad.border_widths.top) as f32 / scale)).collect()
        })
        .unwrap()
    }
}

// Breaks (bug): a message that takes its room from the field, so that the expression to repair is not seen and a button
// moves under the pointer while it is typed.
#[gpui_kit::test]
fn no_status_moves_or_resizes_a_control_of_the_bar(cx: &mut TestAppContext) {
    let (_guard, _, app) = active_text(THREE, cx);
    for (window, panel) in [(1292., 1000.), (652., 360.)] {
        assert_eq!(app.bar_in(window, false, cx), panel, "precondition");
        let controls = |cx: &mut TestAppContext| CONTROLS.map(|id| app.bounds_of(SharedString::from(id), cx));
        app.put_status(count(Some(Current::Numbered(1)), 8), cx);
        let with_a_count = controls(cx);
        for status in [count(None, 0), FindStatus::Invalid("unclosed group".into()), FindStatus::Blank] {
            app.put_status(status.clone(), cx);
            assert_eq!(controls(cx), with_a_count, "{panel}: {status:?}");
        }
    }
}

// Breaks (bug): a field squeezed to nothing, or a button that leaves a narrow panel.
#[gpui_kit::test]
fn a_narrow_bar_keeps_the_field_and_every_button_inside(cx: &mut TestAppContext) {
    let (_guard, _, app) = active_text(THREE, cx);
    for (window, panel) in [(652., 360.), (512., 220.)] {
        assert_eq!(app.bar_in(window, true, cx), panel, "precondition");
        app.put_status(FindStatus::Invalid("unclosed group".into()), cx);
        let bar = app.bounds_of(SharedString::from("find-bar"), cx);
        let field = app.bounds_of(SharedString::from("find-field"), cx);
        assert!(f32::from(field.size.width) >= 132., "{panel}: {field:?}");
        for id in ["find-close", "find-replace-all"] {
            let right = app.bounds_of(SharedString::from(id), cx).right();
            assert!(f32::from(bar.right() - right) >= 12., "{panel}: {id} ends at {right:?} in {bar:?}");
        }
    }
}

// Breaks (bug): a status drawn larger than the query it counts.
#[gpui_kit::test]
fn the_count_is_drawn_in_14_px(cx: &mut TestAppContext) {
    let (_guard, _, app) = active_text(THREE, cx);
    app.open_find_bar(false, cx);
    app.put_status(count(Some(Current::Numbered(1)), 8), cx);
    // The test's text system gives every letter 0.6 of the text's size: "1/8" is 25.2 px at 14 px.
    let width = f32::from(app.bounds_of(SharedString::from("find-count"), cx).size.width);
    assert!((25.0..=26.0).contains(&width), "{width}");
}

// Breaks (bug): a pressed toggle that looks like one that is off, or a target of the icon's 12 px alone.
// The icon's white is not tested here: the test app serves no assets, so no icon is painted.
#[gpui_kit::test]
fn a_pressed_toggle_is_filled_and_bordered_and_every_toggle_is_16_px(cx: &mut TestAppContext) {
    let (_guard, _, app) = active_text(THREE, cx);
    app.open_find_bar(false, cx);
    app.frame(cx);
    let toggles = ["find-case", "find-word", "find-expression"];
    let at = toggles.map(|id| app.bounds_of(SharedString::from(id), cx));
    for (id, bounds) in toggles.iter().zip(at) {
        assert_eq!((f32::from(bounds.size.width), f32::from(bounds.size.height)), (16., 16.), "{id}");
    }
    assert_eq!([at[1].left() - at[0].right(), at[2].left() - at[1].right()].map(f32::from), [1., 1.]);

    let pressed = |id: &'static str, cx: &mut TestAppContext| {
        let filled = app.quads_on(id, cx).iter().any(|quad| quad.0 == rgba(0x6089ef45).into());
        let bordered = app.quads_on(id, cx).iter().any(|quad| quad.1 == rgb(0x6089ef).into() && quad.2 == 1.);
        (filled, bordered)
    };
    for id in ["find-case", "find-word", "find-expression", "find-replace-toggle"] {
        assert_eq!(pressed(id, cx), (false, false), "{id}, not pressed");
        app.click(id, cx);
        app.frame(cx);
        assert_eq!(pressed(id, cx), (true, true), "{id}, pressed: {:?}", app.quads_on(id, cx));
    }
}

// Breaks (bug): the step buttons disabled while the large view knows a match to step from, or enabled with none.
#[gpui_kit::test]
fn a_step_button_is_enabled_whenever_a_match_is_known(cx: &mut TestAppContext) {
    let (_guard, _, app) = active_text(THREE, cx);
    app.open_find_bar(false, cx);
    let still = |current, total| FindStatus::Count { current, total, more: true, cut: false, line_end: false };
    for (status, known) in [
        (still(Some(Current::Unnumbered), 0), true),
        (still(None, 0), false),
        (count(None, 3), true),
        (count(None, 0), false),
    ] {
        app.put_status(status.clone(), cx);
        for id in ["find-next", "find-previous"] {
            assert_eq!(!app.disabled(id, cx), known, "{id}: {status:?}");
        }
    }
}

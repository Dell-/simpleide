//! The page of keyboard shortcuts in a low window: what gives way to an open row.

use gpui_kit::{Pixels, TestAppContext, px};

use super::settings_project::{PROJECT_SIDE, Sides};
use super::shortcuts::TEXTS;

const ROW: &str = "settings-row-open-project";

impl Sides {
    /// The open row and the list it lies in, each as its top and bottom.
    fn open_in_list(&self, cx: &mut TestAppContext) -> [(Pixels, Pixels); 2] {
        [ROW, "settings-rows"].map(|id| {
            let bounds = self.kept.page.app.placed(&[id.into()], cx).expect("drawn");
            (bounds.top(), bounds.bottom())
        })
    }

    fn has(&self, id: &'static str, cx: &mut TestAppContext) -> bool {
        self.kept.page.app.placed(&[id.into()], cx).is_some()
    }

    fn assert_buttons_in_list(&self, buttons: [&'static str; 2], cx: &mut TestAppContext) {
        let [_, (top, bottom)] = self.open_in_list(cx);
        for id in buttons {
            let button = self.kept.page.app.placed(&[ROW.into(), id.into()], cx).expect(id);
            assert!(button.top() >= top && button.bottom() <= bottom, "{id}: {button:?} in {top:?}..{bottom:?}");
        }
    }
}

// A side is a test of its own: two windows in one app would share the keys in force.
fn the_buttons_are_seen_at_640_by_400(cx: &mut TestAppContext, side: Option<&'static str>) {
    let sides = Sides::open(cx, TEXTS, "", "");
    let page = &sides.kept.page;
    page.app.resize(640., 400., cx);
    if let Some(side) = side {
        sides.choose(side, cx);
    }
    page.app.typed("open project", cx);
    page.click_cell(ROW, cx);
    assert_eq!(page.row(cx), ["Open Project…", "Press the new keys…"], "no sentence about Escape");
    assert!(page.app.placed(&[ROW.into(), "settings-reset-link".into()], cx).is_none(), "nothing to reset");
    sides.assert_buttons_in_list(["settings-save", "settings-cancel"], cx);
    page.press("a", cx);
    sides.assert_buttons_in_list(["settings-save", "settings-cancel"], cx);
    page.press("ctrl-o", cx);
    sides.assert_buttons_in_list(["settings-move", "settings-cancel"], cx);
}

// Break (bug): at 640 x 400 the buttons of an open row end below the list's edge. The next one too.
#[gpui_kit::test]
fn the_buttons_of_an_open_row_of_global_are_seen_at_640_by_400(cx: &mut TestAppContext) {
    the_buttons_are_seen_at_640_by_400(cx, None);
}

#[gpui_kit::test]
fn the_buttons_of_an_open_row_of_project_are_seen_at_640_by_400(cx: &mut TestAppContext) {
    the_buttons_are_seen_at_640_by_400(cx, Some(PROJECT_SIDE));
}

// Break (bug): a row higher than the list is aligned by its top, and its buttons are cut off.
#[gpui_kit::test]
fn a_row_higher_than_the_list_stands_on_its_bottom_edge(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, TEXTS, "", "");
    let page = &sides.kept.page;
    page.app.resize(640., 340., cx);
    page.app.typed("open project", cx);
    page.click_cell(ROW, cx);
    page.press("ctrl-o", cx);
    let [(top, bottom), (list_top, list_bottom)] = sides.open_in_list(cx);
    assert!(bottom - top > list_bottom - list_top, "the row is higher than the list");
    assert!((bottom - list_bottom).abs() <= px(1.), "{bottom:?} at {list_bottom:?}");
}

// Break (bug): the usual sentence takes the room that an open row needs.
#[gpui_kit::test]
fn the_usual_sentence_is_not_drawn_below_500(cx: &mut TestAppContext) {
    let sides = Sides::open(cx, TEXTS, "", "");
    let page = &sides.kept.page;
    for side in [None, Some(PROJECT_SIDE)] {
        if let Some(side) = side {
            sides.choose(side, cx);
        }
        page.app.resize(1280., 500., cx);
        assert!(sides.has("settings-grey", cx));
        page.app.resize(1280., 499., cx);
        assert!(!sides.has("settings-grey", cx));
    }
}

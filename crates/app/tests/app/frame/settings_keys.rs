//! An open row with several keys: adding and removing them, why a button is off, and the Tab order.

use ::frame::test_support::{open_row_disabled, open_row_focus};
use gpui_kit::{AppContext as _, TestAppContext};

use super::settings_change::{Kept, Page, WAITING, lines};
use super::shortcuts::TEXTS;

const ROW: &str = "settings-row-open-project";
const NAME: &str = "Open Project…";

impl Page {
    pub(super) fn off(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.update_window(self.app.window.into(), |_, window, cx| open_row_disabled(window, cx)).unwrap()
    }

    fn focused(&self, cx: &mut TestAppContext) -> String {
        let focused = cx.update_window(self.app.window.into(), |_, window, cx| open_row_focus(window, cx)).unwrap();
        focused.unwrap_or_default()
    }
}

// Break (bug): a ninth key, a Save of nothing, a removed key that waits for another, or a button that is off with no
// reason.
#[gpui_kit::test]
fn a_row_takes_up_to_eight_keys_and_each_button_that_is_off_says_why(cx: &mut TestAppContext) {
    let kept = Kept::open(cx, TEXTS, "");
    let page = &kept.page;
    let shown = |boxes: &str| lines(NAME, boxes);
    let unchanged = "Reset to Default: nothing is changed";

    page.click_cell(ROW, cx);
    assert_eq!(page.off(cx), ["Add Key: press a key first", "Save: press a key first", unchanged]);
    page.click_in(ROW, "settings-add", cx);
    assert_eq!(page.row(cx), shown(WAITING), "Add Key is off while a key is awaited");
    page.press("escape", cx);
    assert_eq!(page.off(cx), ["Save: nothing is changed", unchanged]);
    page.click_in(ROW, "settings-save", cx);
    assert_eq!(page.row(cx), shown("Ctrl+R"), "Save is off with nothing changed");

    page.click_in(ROW, "settings-add", cx);
    assert_eq!(page.row(cx), shown(&format!("Ctrl+R | {WAITING}")));
    page.press("escape", cx);
    assert_eq!(page.row(cx), shown("Ctrl+R"), "a stopped Add Key leaves no field");

    for key in ["f5", "f6", "f7", "f8", "f9", "f10", "f11"] {
        page.click_in(ROW, "settings-add", cx);
        page.press(key, cx);
    }
    let eight = "Ctrl+R | F5 | F6 | F7 | F8 | F9 | F10 | F11";
    assert_eq!(page.row(cx), shown(eight));
    assert_eq!(page.off(cx), ["Add Key: 8 keys are the most", unchanged]);
    page.click_in(ROW, "settings-add", cx);
    assert_eq!(page.row(cx), shown(eight), "no ninth key");
    page.click_in(ROW, "settings-save", cx);
    assert_eq!(kept.file_lines(cx), ["linux.open-project = ctrl-r, f5, f6, f7, f8, f9, f10, f11"]);

    // Which of the eight the click on the cell hits depends on how they wrap.
    page.click_cell(ROW, cx);
    page.press("escape", cx);
    page.click_in(ROW, ("settings-key", 0usize), cx);
    page.click_in(ROW, ("settings-remove", 7usize), cx);
    assert_eq!(page.row(cx), shown("Ctrl+R | F5 | F6 | F7 | F8 | F9 | F10"), "the x stops the waiting");
    for _ in 0..7 {
        page.click_in(ROW, ("settings-remove", 0usize), cx);
    }
    assert_eq!(page.row(cx), shown(""));
    page.click_in(ROW, "settings-save", cx);
    assert_eq!(kept.file_lines(cx), ["linux.open-project = "]);
    assert_eq!(page.app.line(NAME, cx), "Open Project… | No key | Default: Ctrl+R");
}

// Break (bug): the focus leaves the open row, a box or its x cannot be reached or pressed without the mouse, or the
// order is not the drawn one.
#[gpui_kit::test]
fn tab_goes_round_the_open_row(cx: &mut TestAppContext) {
    let kept = Kept::open(cx, TEXTS, "linux.open-project = ctrl-r, f5\n");
    let page = &kept.page;
    page.click_cell(ROW, cx);
    page.press("escape", cx);
    page.click_in(ROW, "settings-add", cx);
    page.press("f6", cx);

    let round = ["Cancel", "Reset", "Ctrl+R", "Remove Ctrl+R", "F5", "Remove F5", "F6", "Remove F6", "Add Key", "Save"];
    assert_eq!(page.focused(cx), "Save");
    for stop in round.iter().chain(&round) {
        page.press("tab", cx);
        assert_eq!(page.focused(cx), *stop);
    }
    for stop in ["Add Key", "Remove F6", "F6"] {
        page.press("shift-tab", cx);
        assert_eq!(page.focused(cx), stop);
    }

    page.app.press_enter(cx);
    page.app.frame(cx);
    assert_eq!(page.row(cx), lines(NAME, &format!("Ctrl+R | F5 | {WAITING}")), "Enter on a box");
    page.press("escape", cx);
    for stop in ["Ctrl+R", "Remove Ctrl+R"] {
        page.press("tab", cx);
        assert_eq!(page.focused(cx), stop);
    }
    page.app.press_enter(cx);
    page.app.frame(cx);
    assert_eq!(page.row(cx), lines(NAME, "F5 | F6"), "Enter on an x");
}

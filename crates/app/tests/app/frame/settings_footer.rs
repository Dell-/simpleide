//! The bottom line of Settings: the sentence about boxes, what the last change did, and a write that failed.

use std::fs;

use ::frame::test_support::bottom_line;
use gpui_kit::{AppContext as _, TestAppContext};

use super::settings_change::{Kept, Page, enter};
use super::shortcuts::{TEXTS, WITH_PROBE};
use workbench::shortcuts::System;

const BOXES: &str = "Keys in a box can be changed.";
const PROBE: &str = "settings-row-probe-window";
const PROJECT: &str = "settings-row-open-project";
const FOLDER: &str = "settings-row-open-folder";

impl Page {
    fn footer(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.update_window(self.app.window.into(), |_, window, cx| bottom_line(window, cx)).unwrap()
    }

    fn assert_usual(&self, cx: &mut TestAppContext) {
        let footer = self.footer(cx);
        assert_eq!(footer, [BOXES]);
    }

    fn warned(&self, cx: &mut TestAppContext) -> bool {
        self.app.placed(&["settings-footer".into(), "settings-footer-warning".into()], cx).is_some()
    }
}

// Break (bug): a change says nothing or the wrong thing, or the message outlives the next row.
#[gpui_kit::test]
fn the_bottom_line_says_what_the_last_change_did(cx: &mut TestAppContext) {
    let kept = Kept::open(cx, TEXTS, "");
    let page = &kept.page;
    page.assert_usual(cx);

    page.click_cell(PROJECT, cx);
    page.press("f9", cx);
    page.click_in(PROJECT, "settings-save", cx);
    assert_eq!(page.footer(cx), ["“Open Project…” is now F9."]);
    assert!(!page.warned(cx));

    page.click_cell(FOLDER, cx);
    page.assert_usual(cx);
    page.press("f9", cx);
    page.click_in(FOLDER, "settings-move", cx);
    assert_eq!(page.footer(cx), ["F9 moved from “Open Project…” to “Open Folder…”."]);

    page.click_in(PROJECT, "settings-reset", cx);
    assert_eq!(page.footer(cx), ["“Open Project…” is Ctrl+R again."]);

    page.click_cell(PROJECT, cx);
    page.press("escape", cx);
    page.click_in(PROJECT, ("settings-remove", 0usize), cx);
    page.click_in(PROJECT, "settings-save", cx);
    assert_eq!(page.footer(cx), ["“Open Project…” has no key now."]);
}

// Break (bug): a reset takes a key from another row and says nothing about that row.
#[gpui_kit::test]
fn a_reset_that_takes_a_key_back_names_the_row_that_lost_it(cx: &mut TestAppContext) {
    let kept = Kept::open(cx, TEXTS, "linux.open-project = ctrl-o\nlinux.open-folder = \n");
    let page = &kept.page;
    page.click_in(FOLDER, "settings-reset", cx);
    assert_eq!(page.footer(cx), ["“Open Folder…” is Ctrl+O again. “Open Project…” has no key now."]);

    drop(kept);
    let kept = Kept::open(cx, TEXTS, "linux.close-tab = ctrl-f4\nlinux.open-folder = ctrl-o, ctrl-w\n");
    let page = &kept.page;
    page.click_in("settings-row-close-tab", "settings-reset", cx);
    assert_eq!(page.footer(cx), ["“Close the tab” is Ctrl+W, Ctrl+F4 again. “Open Folder…” keeps Ctrl+O."]);
}

// Break (bug): a window says nothing about boxes, or a narrow one does not say how to leave a waiting row.
#[gpui_kit::test]
fn the_bottom_line_is_one_sentence_and_in_a_narrow_window_says_how_the_waiting_ends(cx: &mut TestAppContext) {
    let page = Page::open(cx);
    for (width, awaiting) in [(640., "Esc stops the recording."), (800., BOXES), (991., BOXES), (1280., BOXES)] {
        page.app.resize(width, 800., cx);
        page.app.frame(cx);
        assert_eq!(page.footer(cx), [BOXES], "{width}");
        page.click_cell(PROJECT, cx);
        assert_eq!(page.footer(cx), [awaiting], "{width}");
        page.press("escape escape", cx);
    }
}

// Break (bug): the signs are told where no sign is drawn, or do not fit the window.
#[gpui_kit::test]
fn the_bottom_line_of_macos_names_its_signs_from_992_on(cx: &mut TestAppContext) {
    let page = Page::with(cx, TEXTS, System::Macos);
    page.settings(cx);
    for (width, texts) in [(640., 1), (991., 1), (992., 8), (1280., 8)] {
        page.app.resize(width, 800., cx);
        page.app.frame(cx);
        let footer = page.footer(cx);
        assert_eq!((footer[0].as_str(), footer.len()), (BOXES, texts), "{width}: {footer:?}");
    }
}

// Break (bug): a change that was not kept is shown as kept, or its notice lies unseen under the dimming.
#[gpui_kit::test]
fn a_write_that_fails_is_told_in_the_bottom_line_and_not_as_a_toast(cx: &mut TestAppContext) {
    let kept = Kept::open(cx, WITH_PROBE, "");
    let page = &kept.page;
    // Nothing can be locked where a folder stands.
    fs::create_dir(kept.state.path().join("keys.lock")).unwrap();
    page.app.typed("a row", cx);
    page.click_cell(PROBE, cx);
    page.press("f9", cx);
    enter(page, cx);
    cx.run_until_parked();
    page.app.frame(cx);

    let footer = page.footer(cx);
    let [told] = &footer[..] else { panic!("{footer:?}") };
    assert!(told.starts_with("Cannot save the keyboard shortcuts "), "{told}");
    assert!(told.contains(". The change is taken back. Check that you can write to "), "{told}");
    assert!(page.warned(cx));
    assert!(page.app.notices(cx).is_empty(), "{:?}", page.app.notices(cx));
    assert!(page.app.line("A row", cx).starts_with("A row | F7, F8 |"), "the file's keys are back");
}

//! What a held key, a second thought about a taken key and a change of the file leave of an open row and a focused one.

use ::frame::test_support::{set_shortcut_levels, settings_focus};
use component_set::Choices;
use gpui_kit::{AppContext as _, KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext, VisualTestContext};
use workbench::shortcuts::{Levels, System};

use super::settings_change::{Kept, WAITING, lines};
use super::settings_page::{DRAWN, opened};
use super::shortcuts::TEXTS;
use super::shortcuts::changes::given;

const ROW: &str = "settings-row-open-project";
const NAME: &str = "Open Project…";

// Break (bug): an Enter that still repeats from the recorded key saves the row.
#[gpui_kit::test]
fn a_held_enter_does_not_save_the_recorded_key(cx: &mut TestAppContext) {
    let kept = Kept::open(cx, TEXTS, "");
    let page = &kept.page;
    page.click_cell(ROW, cx);
    page.press("f9", cx);

    let keystroke = Keystroke::parse("enter").unwrap();
    let mut window = VisualTestContext::from_window(page.app.window.into(), cx);
    window.simulate_event(KeyDownEvent { keystroke: keystroke.clone(), is_held: true, prefer_character_input: false });
    window.simulate_event(KeyUpEvent { keystroke });
    window.run_until_parked();

    assert_eq!(page.row(cx), lines(NAME, "F9"));
    assert!(kept.file_lines(cx).is_empty());
}

// Break (bug): "Press Another Key" brings back the key of the same place in the keys in force, not the one that the
// taken key was pressed over.
#[gpui_kit::test]
fn press_another_key_brings_back_the_key_that_was_there(cx: &mut TestAppContext) {
    let kept = Kept::open(cx, TEXTS, "");
    let page = &kept.page;
    page.click_cell(ROW, cx);
    page.press("f5", cx);
    page.click_in(ROW, ("settings-key", 0usize), cx);
    page.press("ctrl-o", cx);
    page.click_in(ROW, "settings-again", cx);
    assert_eq!(page.row(cx), lines(NAME, WAITING));
    page.press("escape", cx);
    assert_eq!(page.row(cx), lines(NAME, "F5"));
}

// Break (bug): a row that a change of the file adds above the focused one moves the outline to a neighbour.
#[gpui_kit::test]
fn a_change_of_the_file_leaves_the_outline_on_its_row(cx: &mut TestAppContext) {
    let (_home, app) = opened(cx, DRAWN, System::Linux, &Choices::all_on());
    let mut levels = Levels::default();
    levels.global.apply(&given("free", "f5"));
    cx.update(|cx| set_shortcut_levels(cx, levels.clone()));
    app.frame(cx);
    app.clicked("settings-show-changed", cx);
    let focused = |cx: &mut TestAppContext| {
        cx.update_window(app.window.into(), |_, window, cx| settings_focus(window, cx)).unwrap()
    };
    for _ in 0..6 {
        if focused(cx).as_deref() == Some("Free") {
            break;
        }
        app.pressed("tab", cx);
    }
    assert_eq!(focused(cx).as_deref(), Some("Free"));

    levels.global.apply(&given("kept", "f4"));
    cx.update(|cx| set_shortcut_levels(cx, levels.clone()));
    app.frame(cx);

    assert_eq!(focused(cx).as_deref(), Some("Free"));
}

// Break (bug): a row with several keys that the terminal leaves says "works there" once per key.
#[gpui_kit::test]
fn the_keys_that_act_where_others_are_kept_are_told_in_one_sentence(cx: &mut TestAppContext) {
    let kept = Kept::open(cx, DRAWN, "linux.kept = f7, f4, f5, f8\n");
    let line = kept.page.app.line("Kept", cx);
    assert!(line.contains("| F7 goes to the program. F4, F5 and F8 work there. |"), "{line}");
}

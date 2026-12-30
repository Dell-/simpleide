//! The question of the page Components before a part that others need goes off.

use std::fs;

use ::frame::test_support::{settings_focus, switch_question};
use contract::Component;
use gpui_kit::{AppContext as _, SharedString, TestAppContext};

use super::part_rows::part;
use super::settings_components::{PARTS, lines};
use super::settings_switches::{UNTOUCHED, file_in, flip, held, keys, page_of, press, switches};
use super::support::Fixture;

const YES: &str = "components-switch-off-yes";

static CHAIN: &[Component] = &[
    part("a", "A"),
    Component { requires: &["a"], ..part("b", "B") },
    Component { requires: &["b"], ..part("c", "C") },
];

const BOTH: [&str; 4] = [
    "Switch off Terminal?",
    "Background terminals needs Terminal and goes off with it. Both go off after a restart.",
    "Switch Off Both",
    "Cancel",
];

fn question(app: &Fixture, cx: &mut TestAppContext) -> Vec<String> {
    let lines = cx.update_window(app.window.into(), |_, window, cx| switch_question(window, cx)).unwrap();
    lines.unwrap_or_default()
}

fn focused(app: &Fixture, cx: &mut TestAppContext) -> Option<String> {
    cx.update_window(app.window.into(), |_, window, cx| settings_focus(window, cx)).unwrap()
}

fn enter(app: &Fixture, cx: &mut TestAppContext) {
    app.press_enter(cx);
    cx.run_until_parked();
    app.frame(cx);
}

// Break (bug): the choice is saved or the switch moves before the answer, the destructive button has the focus, or a
// way of saying no saves something or closes Settings.
#[gpui_kit::test]
fn switching_off_a_part_others_need_asks_and_every_no_saves_nothing(cx: &mut TestAppContext) {
    let (home, app) = page_of(cx, PARTS, None);
    let file = file_in(home.path());
    for no in ["escape", "enter", "click"] {
        flip(&app, "terminal", cx);
        assert_eq!(question(&app, cx), BOTH);
        assert_eq!(focused(&app, cx).as_deref(), Some("Cancel"));
        assert_eq!(switches(&app, cx), UNTOUCHED);
        match no {
            "click" => press(&app, "components-switch-off-cancel", cx),
            "enter" => enter(&app, cx),
            key => keys(&app, key, cx),
        }
        assert!(question(&app, cx).is_empty(), "{no}");
        assert!(!file.exists(), "{no}");
        assert_eq!(switches(&app, cx), UNTOUCHED, "{no}");
    }
}

// Break (bug): what follows from the choice is saved with it, so it does not come back by itself; or switching on asks.
#[gpui_kit::test]
fn the_yes_saves_the_clicked_part_alone_and_the_others_come_back_with_it(cx: &mut TestAppContext) {
    let (home, app) = page_of(cx, PARTS, None);
    let file = file_in(home.path());
    app.click("settings-search", cx);
    keys(&app, "tab tab end space", cx);
    assert_eq!(question(&app, cx), BOTH);
    keys(&app, "shift-tab", cx);
    enter(&app, cx);
    assert!(question(&app, cx).is_empty());
    assert_eq!(fs::read_to_string(&file).unwrap(), "format = 1\nterminal = off\n");
    assert_eq!(
        switches(&app, cx),
        ["Background terminals on changed", "File tree disabled", "Icons on", "Terminal off changed"]
    );
    assert_eq!(lines(&app, cx)[0], "Background terminals | On now, off after restart");

    keys(&app, "space", cx);
    assert!(question(&app, cx).is_empty());
    assert_eq!(fs::read_to_string(&file).unwrap(), "format = 1\n");
    assert_eq!(switches(&app, cx), UNTOUCHED);
}

// Break (bug): only the parts that need it directly are counted or named.
#[gpui_kit::test]
fn a_chain_is_named_and_counted_whole(cx: &mut TestAppContext) {
    let (home, app) = page_of(cx, CHAIN, None);
    flip(&app, "a", cx);
    assert_eq!(
        question(&app, cx),
        ["Switch off A?", "B and C need A and go off with it. All go off after a restart.", "Switch Off All 3", "Cancel"]
    );
    press(&app, YES, cx);
    assert_eq!(fs::read_to_string(file_in(home.path())).unwrap(), "format = 1\na = off\n");
}

// Break (bug): a part the user switched off is named as going off, or comes back with the one that was needed.
#[gpui_kit::test]
fn the_users_own_off_is_not_named_and_stays(cx: &mut TestAppContext) {
    let (home, app) = page_of(cx, CHAIN, None);
    let file = file_in(home.path());
    flip(&app, "c", cx);
    flip(&app, "a", cx);
    assert_eq!(
        question(&app, cx),
        ["Switch off A?", "B needs A and goes off with it. Both go off after a restart.", "Switch Off Both", "Cancel"]
    );
    press(&app, YES, cx);
    flip(&app, "a", cx);
    assert_eq!(fs::read_to_string(&file).unwrap(), "format = 1\nc = off\n");
    assert_eq!(switches(&app, cx), ["A on", "B on", "C off changed"]);
}

// Break (bug): a click that is not written yet is not counted, so a part the user just switched off is asked about.
#[gpui_kit::test]
fn a_switch_not_yet_written_counts_in_the_question(cx: &mut TestAppContext) {
    let (home, app) = page_of(cx, CHAIN, None);
    cx.update_window(app.window.into(), |_, window, cx| {
        use gpui_kit::test::TestWindowExt as _;
        for part in ["c", "b"] {
            window.click(SharedString::from(format!("components-switch-{part}")), cx);
            window.render_frame(cx);
        }
    })
    .unwrap();
    cx.run_until_parked();
    assert!(question(&app, cx).is_empty());
    assert_eq!(fs::read_to_string(file_in(home.path())).unwrap(), "format = 1\nc = off\nb = off\n");
}

// Break (bug): the Space held from the row goes to Cancel, the one with the focus, and its release closes the question.
#[gpui_kit::test]
fn a_space_still_held_from_the_row_does_not_close_the_question(cx: &mut TestAppContext) {
    let (_home, app) = page_of(cx, PARTS, None);
    app.click("settings-search", cx);
    keys(&app, "tab tab end space", cx);
    assert_eq!(question(&app, cx), BOTH);
    held(&app, "space", cx);
    assert_eq!(question(&app, cx), BOTH);
}

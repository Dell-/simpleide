//! The restart offer in the bottom line of the page Components.

use std::fs;

use ::frame::test_support::{hang_saved_choices, restart_button, settings_focus};
use gpui_kit::{AppContext as _, Pixels, TestAppContext, px, size};

use super::settings_components::{NAV, PARTS};
use super::settings_switches::{AT_REST, click, file_in, flip, keys, page_of, press, said, switches};
use super::support::Fixture;

pub(super) const BUTTON: &str = "settings-restart";

pub(super) fn button(app: &Fixture, cx: &mut TestAppContext) -> Option<String> {
    cx.update_window(app.window.into(), |_, window, cx| restart_button(window, cx)).unwrap()
}

fn assert_placed(app: &Fixture, window_height: Pixels, cx: &mut TestAppContext) {
    let line = app.placed(&["settings-footer".into()], cx).expect("drawn");
    let button = app.placed(&["settings-footer".into(), BUTTON.into()], cx).expect("drawn");
    assert_eq!(line.size.height, px(40.));
    assert_eq!(button.size.height, px(28.));
    assert_eq!(line.right() - button.right(), px(14.));
    assert!(line.bottom() <= window_height, "{line:?}");
}

// Break (bug): the offer is missing while a row differs, counts wrong, stays after the switch back, or its button is
// out of sight or out of place.
#[gpui_kit::test]
fn a_waiting_change_is_counted_and_offered_until_it_is_taken_back(cx: &mut TestAppContext) {
    let (_home, app) = page_of(cx, PARTS, None);
    assert_eq!((said(&app, cx), button(&app, cx)), (vec![AT_REST.to_owned()], None));
    flip(&app, "icons", cx);
    assert_eq!(said(&app, cx), ["1 change waits for a restart."]);
    assert_eq!(button(&app, cx).as_deref(), Some("Restart Now"));
    assert_placed(&app, px(800.), cx);
    flip(&app, "terminal-host", cx);
    assert_eq!(said(&app, cx), ["2 changes wait for a restart."]);
    cx.simulate_window_resize(app.window.into(), size(px(640.), px(400.)));
    app.frame(cx);
    assert_placed(&app, px(400.), cx);
    flip(&app, "icons", cx);
    flip(&app, "terminal-host", cx);
    assert_eq!((said(&app, cx), button(&app, cx)), (vec![AT_REST.to_owned()], None));
}

// Break (bug): a restart is offered for a file that the next launch cannot read.
#[gpui_kit::test]
fn an_unreadable_file_gives_the_reason_and_no_offer(cx: &mut TestAppContext) {
    let (home, app) = page_of(cx, PARTS, None);
    flip(&app, "icons", cx);
    fs::write(file_in(home.path()), "format = 9\n").unwrap();
    press(&app, "settings-nav-page-shortcuts", cx);
    press(&app, NAV, cx);
    assert_eq!(said(&app, cx), ["Cannot read ~/.simple-ide/components: made by a newer version."]);
    assert_eq!(button(&app, cx), None);
}

// Break (bug): the keyboard does not get from the rows to the button.
#[gpui_kit::test]
fn tab_goes_from_the_rows_to_restart_now(cx: &mut TestAppContext) {
    let (_home, app) = page_of(cx, PARTS, None);
    flip(&app, "icons", cx);
    app.click("settings-search", cx);
    let focused = |cx: &mut TestAppContext| {
        cx.update_window(app.window.into(), |_, window, cx| settings_focus(window, cx)).unwrap()
    };
    keys(&app, "tab tab tab", cx);
    assert_eq!(focused(cx).as_deref(), Some("Restart Now"));
    keys(&app, "tab", cx);
    assert_eq!(focused(cx), None, "the x");
    keys(&app, "shift-tab", cx);
    assert_eq!(focused(cx).as_deref(), Some("Restart Now"));
}

// Break (bug): a press during a restart changes what the next launch reads, or the page opened again offers a second
// restart.
#[gpui_kit::test]
fn a_restart_under_way_takes_no_switch_and_is_still_shown_when_settings_opens_again(cx: &mut TestAppContext) {
    let (home, app) = page_of(cx, PARTS, None);
    cx.update(hang_saved_choices);
    click(&app, "icons", cx);
    click_button(&app, cx);
    assert_eq!(button(&app, cx).as_deref(), Some("Restarting…"));
    let before = switches(&app, cx);
    flip(&app, "terminal-host", cx);
    assert_eq!(switches(&app, cx), before);
    assert!(!file_in(home.path()).exists(), "the first write hangs");

    press(&app, "settings-close", cx);
    cx.update_window(app.window.into(), |_, window, cx| ::frame::test_support::open_settings(window, cx)).unwrap();
    app.frame(cx);
    press(&app, NAV, cx);
    assert_eq!(button(&app, cx).as_deref(), Some("Restarting…"));
}

/// A click and its frame, with what it starts not yet run.
pub(super) fn click_button(app: &Fixture, cx: &mut TestAppContext) {
    cx.update_window(app.window.into(), |_, window, cx| {
        use gpui_kit::test::TestWindowExt as _;
        window.click(gpui_kit::SharedString::from(BUTTON), cx);
        window.render_frame(cx);
    })
    .unwrap();
}

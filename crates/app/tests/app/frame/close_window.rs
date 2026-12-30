//! The window's close question and the one way out: the should-close hook
//! (`simulate_close`) and the kit title bar's close button. Scripted items; the shells are in `close_end_to_end`.

use contract::points::Running;

use super::close_support::*;
use super::settings_switches::{click, page_of};
use super::*;

/// The Dialog's box at 1280 x 800: left 420, width 440, the given height exact; the top is 80, or 79.5 when the height is
/// odd (the kit positioner rounds half a pixel up).
fn assert_dialog((left, top, width, height): (f32, f32, f32, f32), expected_height: f32) {
    assert_eq!((left, width, height), (420., 440., expected_height));
    assert!((top - 80.).abs() <= 0.5, "top {top}");
}

/// Three items: two busy, one idle.
fn two_busy_one_idle(cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture) {
    let (guard, _folder, app) = open_items(3, cx);
    script(1).answer(busy("sleep"));
    script(2).answer(background("sleep"));
    (guard, app)
}

const TWO_BUSY: [&str; 6] = [
    "Close window?",
    "sleep is running in script 1.",
    "sleep is running in the background in script 2.",
    "Closing the window ends them and the other terminals of this window.",
    "Close Window",
    "Cancel",
];

// Breaks: the should-close hook is missed (the system's close ends the window with no question), the question
// closes the window at the same time, or its words/rows differ. A bug (the hook refuses, asks, lists the two
// busy terminals in tab order).
#[gpui_kit::test]
fn the_systems_close_asks_with_one_row_per_busy_terminal_and_the_window_stays(cx: &mut TestAppContext) {
    let (_guard, app) = two_busy_one_idle(cx);
    assert!(!app.system_close(cx), "the hook refuses: the question decides");
    assert_eq!(app.wait_window_question(cx), TWO_BUSY);
    assert!(app.alive(cx));
    assert_eq!(app.window_focus(cx).as_deref(), Some("Cancel"));
}

// Breaks (bug): after Enter on the question with no button focused the keyboard is nowhere: the kit gives the focus
// back late and only if nothing took it, and the window's anchor takes it at once.
#[gpui_kit::test]
fn enter_with_no_button_focused_cancels_and_the_terminal_keeps_the_keyboard(cx: &mut TestAppContext) {
    let (_guard, app) = two_busy_one_idle(cx);
    assert!(app.item_has_focus(3, cx), "precondition: a terminal has the keyboard");
    app.system_close(cx);
    app.wait_window_question(cx);
    app.frame(cx);
    // Above the backdrop's dismiss line: the Dialog stays and its container takes the focus.
    VisualTestContext::from_window(app.window.into(), cx).simulate_click(point(px(640.), px(10.)), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(app.window_focus(cx), None, "precondition: the click left no button focused");

    app.keys("enter", cx);
    assert_eq!(app.window_lines(cx), None, "Enter cancels");
    app.advance(Duration::from_millis(500), cx);
    assert!(app.item_has_focus(3, cx), "the terminal has the keyboard again");
}

// Breaks: the Dialog's rectangle: not 440 wide, not centred, top not at a tenth of the height, not the
// measured height of one row (151). A bug of the placement; the height follows the kit's Dialog.
#[gpui_kit::test]
fn the_dialog_is_440_wide_centred_with_its_top_at_a_tenth_of_the_height(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = open_items(1, cx);
    script(1).answer(busy("sleep"));
    app.system_close(cx);
    app.wait_window_question(cx);
    app.frame(cx);
    assert_dialog(app.dialog_rect(cx), 151.);
}

// Breaks: five busy terminals in two panels, one hidden: a hidden panel's terminal missing, a fourth row, the wrong
// count of the rest, the order not the panels' tab order, the measured height (227). A bug.
#[gpui_kit::test]
fn five_busy_terminals_in_two_panels_one_hidden_give_three_rows_then_the_count(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = open_scripts(cx, size(px(1280.), px(800.)), TWO_KINDS);
    // The panels: beta {1, 4} first, script {2, 3, 5} second; the second is hidden.
    app.click("new-script", cx);
    app.click("new-beta", cx);
    app.click("new-script", cx);
    // A sixth, idle terminal (script 6): with one idle terminal the ends line is the long form and wraps to two lines
    // (227 high).
    app.click("new-script", cx);
    for _ in 0..2 {
        if app.shows(app.numbered("tab", "script 2", cx), cx) {
            app.click("kind-script", cx);
            app.frame(cx);
        }
    }
    assert!(!app.shows(app.numbered("tab", "script 2", cx), cx), "the setup: the second panel is hidden");
    for number in 1..=5 {
        script(number).answer(busy("sleep"));
    }
    app.system_close(cx);
    let lines = app.wait_window_question(cx);
    assert_eq!(
        lines,
        [
            "Close window?",
            "sleep is running in script 1.",
            "sleep is running in script 4.",
            "sleep is running in script 2.",
            "and 2 more terminals are busy.",
            "Closing the window ends them and the other terminals of this window.",
            "Close Window",
            "Cancel",
        ]
    );
    app.frame(cx);
    assert_dialog(app.dialog_rect(cx), 227.);
}

// Breaks: the Dialog taller than the room at 640 x 400 (not inside 16 px of every side, the body not scrolling).
// A bug (expected: left 100, top 40, bottom 266).
#[gpui_kit::test]
fn at_640_by_400_the_dialog_stays_inside_16_pixels_of_every_side(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = open_scripts(cx, size(px(640.), px(400.)), TWO_KINDS);
    for _ in 0..2 {
        app.click("new-script", cx);
        app.click("new-beta", cx);
    }
    for number in 1..=6 {
        script(number).answer(busy("sleep"));
    }
    app.system_close(cx);
    app.wait_window_question(cx);
    app.frame(cx);
    let (left, top, width, height) = app.dialog_rect(cx);
    assert!(left >= 16. && left + width <= 640. - 16., "{left} {width}");
    assert!(top >= 16. && top + height <= 400. - 16., "{top} {height}");
}

// Breaks: a window with no busy terminal is asked (an idle window held by a Dialog), or does not close at once.
// An item without a probe holds no program. A bug.
#[gpui_kit::test]
fn a_window_with_no_busy_terminal_closes_with_no_question(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = open_items(2, cx);
    script(2).no_probe();
    script(2).answer(busy("never read"));
    app.system_close(cx);
    app.wait_closed(cx);
}

// Breaks: unknown read as idle (the window closes over a terminal that cannot be read). A bug (unknown asks).
#[gpui_kit::test]
fn a_terminal_that_cannot_be_read_asks_for_the_window_too(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = open_items(1, cx);
    script(1).answer(Running::Unknown);
    app.title_bar_close(cx);
    let lines = app.wait_window_question(cx);
    assert_eq!(lines[1], "Cannot tell whether a program is running in script 1.");
    assert!(app.alive(cx));
}

// Breaks: a probe that never answers lets the window close (read as idle) or freezes it. A bug (Unknown asks).
#[gpui_kit::test]
fn a_probe_that_never_answers_asks_for_the_window_as_unknown(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = open_items(2, cx);
    script(2).hang();
    app.system_close(cx);
    app.advance(Duration::from_millis(600), cx);
    let lines = app.wait_window_question(cx);
    assert_eq!(lines[1], "Cannot tell whether a program is running in script 2.");
    assert!(app.alive(cx));
    script(2).release();
}

// Breaks: a second close request while the Dialog is open opens another question, replaces the open one, or closes
// the window. A bug (it opens nothing; the question stays).
#[gpui_kit::test]
fn a_second_close_request_while_the_dialog_is_open_does_nothing(cx: &mut TestAppContext) {
    let (_guard, app) = two_busy_one_idle(cx);
    app.system_close(cx);
    app.wait_window_question(cx);
    script(1).answer(Running::Idle);
    assert!(!app.system_close(cx));
    app.advance(Duration::from_millis(100), cx);
    assert_eq!(app.window_lines(cx).unwrap(), TWO_BUSY, "the same question, not asked again");
    assert!(app.alive(cx));
}

// Breaks: a window close while the tab's popover is open leaves both open (two questions) or ignores the request.
// A bug (the popover closes as cancelled, the Dialog opens, never two at once).
#[gpui_kit::test]
fn a_window_close_while_the_tab_popover_is_open_replaces_it_with_the_dialog(cx: &mut TestAppContext) {
    let (_guard, app) = two_busy_one_idle(cx);
    app.close_tab("script 1", cx);
    app.wait_tab_question(cx);
    app.system_close(cx);
    app.wait_window_question(cx);
    assert!(app.tab_lines(cx).is_none(), "the popover closed as cancelled");
    assert!(!script(1).was_closed());
    assert_eq!(app.tabs(cx).len(), 3);
}

// Breaks: the Dialog's rows do not follow the programs: a terminal that went idle stays listed, one that became busy
// is missing, "No program is running any more." is not shown, or the Dialog closes by itself. A bug.
#[gpui_kit::test]
fn the_open_dialog_follows_the_terminals_once_a_second_and_never_closes_by_itself(cx: &mut TestAppContext) {
    let (_guard, app) = two_busy_one_idle(cx);
    app.system_close(cx);
    app.wait_window_question(cx);
    script(1).answer(Running::Idle);
    script(3).answer(busy("vim"));
    app.advance(Duration::from_millis(1500), cx);
    assert_eq!(
        app.window_lines(cx).unwrap(),
        [
            "Close window?",
            "sleep is running in the background in script 2.",
            "vim is running in script 3.",
            "Closing the window ends them and the other terminals of this window.",
            "Close Window",
            "Cancel",
        ]
    );
    script(2).answer(Running::Idle);
    script(3).answer(Running::Idle);
    app.advance(Duration::from_millis(1500), cx);
    let lines = app.window_lines(cx).expect("nothing closes by itself");
    assert_eq!(lines[1], "No program is running any more.");
    assert!(app.alive(cx));
    assert_eq!(app.window_focus(cx).as_deref(), Some("Cancel"));
}

// Breaks: a read with no question open, or a recheck faster than once a second for the window's question. A bug.
#[gpui_kit::test]
fn the_windows_question_reads_each_terminal_about_once_a_second_and_none_after_it_closes(cx: &mut TestAppContext) {
    let (_guard, app) = two_busy_one_idle(cx);
    app.advance(Duration::from_secs(10), cx);
    assert_eq!(script(1).calls() + script(2).calls() + script(3).calls(), 0);
    app.system_close(cx);
    app.wait_window_question(cx);
    for _ in 0..3 {
        app.advance(Duration::from_secs(1), cx);
    }
    for n in 1..=3 {
        assert!((3..=4).contains(&script(n).calls()), "script {n}: {}", script(n).calls());
    }
    app.keys("escape", cx);
    let after = script(1).calls();
    app.advance(Duration::from_secs(10), cx);
    assert_eq!(script(1).calls(), after);
}

// Breaks: the Dialog draws a fixed Cancel instead of the word `close_text` gives (AR-6). A bug.
#[gpui_kit::test]
fn the_buttons_of_the_window_question_show_the_words_the_text_gives(cx: &mut TestAppContext) {
    let (_guard, app) = two_busy_one_idle(cx);
    app.system_close(cx);
    let lines = app.wait_window_question(cx);
    app.frame(cx);
    for word in &lines[lines.len() - 2..] {
        assert_eq!(app.drawn_labelled(word, cx), 1, "{word}");
    }
}

// Breaks (bug, a running program ends unasked): the close decides by what ran before it waited for a switch's write.
#[gpui_kit::test]
fn a_program_begun_while_the_close_waits_for_a_switch_is_asked_about(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (_home, app) = page_of(cx, SCRIPT_ONLY, Some(&folder));
    cx.update(::frame::test_support::hang_saved_choices);
    click(&app, "script", cx);
    app.system_close(cx);
    app.advance(Duration::from_millis(100), cx);
    script(1).answer(busy("make"));

    // The bound of the wait for the write.
    app.advance(Duration::from_secs(2), cx);

    assert!(app.wait_window_question(cx).contains(&"make is running in script 1.".to_string()));
}

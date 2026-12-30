//! The tab's close question. Scripted items answer the busy probe as the test says;
//! the test clock (`advance`) moves the 0.5 s bound and the 1 s rhythm. Real shells are in `close_end_to_end`.

use contract::points::Running;

use super::close_support::*;
use super::*;

fn busy_lines(row: &str, detail: &str) -> Vec<String> {
    ["Close terminal?", row, detail, "Close Terminal", "Cancel"].map(String::from).to_vec()
}

fn tab_open(app: &Fixture, cx: &mut TestAppContext) -> bool {
    app.tab_lines(cx).is_some()
}

// Breaks: a busy tab ends silently on the x (the close still goes straight to `close_tab`), the popover's words differ
// for a program in front, a background job or an unknown state (all three forms), or the tab is closed while it asks.
// A bug.
#[gpui_kit::test]
fn the_x_of_a_busy_tab_asks_in_each_of_the_three_forms_and_ends_nothing(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = open_items(3, cx);
    script(1).answer(busy("sleep"));
    script(2).answer(background("sleep"));
    script(3).answer(Running::Unknown);
    let expected = [
        (1, "sleep is running in script 1.", "Close Terminal ends it."),
        (2, "sleep is running in the background in script 2.", "Close Terminal ends it."),
        (3, "Cannot tell whether a program is running in script 3.", "Close Terminal ends what runs there."),
    ];
    for (number, row, detail) in expected {
        app.close_tab(&format!("script {number}"), cx);
        assert_eq!(app.wait_tab_question(cx), busy_lines(row, detail), "script {number}");
        assert!(!script(number).was_closed(), "nothing ends while it asks");
        assert_eq!(app.tabs(cx).len(), 3);
        app.keys("escape", cx);
        assert!(!tab_open(&app, cx));
    }
}

// Breaks: an idle tab asked (the x always opens the popover), or a tab without a probe asked or read as busy (a kind
// that holds no program). A bug ("an idle tab closes at once; an item without probe closes at once").
#[gpui_kit::test]
fn an_idle_tab_and_a_tab_without_a_probe_close_at_once(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = open_items(3, cx);
    script(3).no_probe();
    script(3).answer(busy("never read"));
    app.close_tab("script 1", cx);
    app.wait_until("the idle tab to close", cx, |this, cx| this.tabs(cx) == ["script 2", "script 3"]);
    assert!(!tab_open(&app, cx));
    assert!(script(1).was_closed());
    app.close_tab("script 3", cx);
    app.wait_until("the probe-less tab to close", cx, |this, cx| this.tabs(cx) == ["script 2"]);
    assert!(!tab_open(&app, cx));
    assert_eq!(script(3).calls(), 0);
}

// Breaks (bug): a button inside an item that closes the tab of the panel that has the focus, or ends a program
// without the question.
#[gpui_kit::test]
fn an_item_that_asks_to_be_closed_is_asked_as_by_its_x(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = open_scripts(cx, size(px(1280.), px(800.)), TWO_KINDS);
    script(1).answer(busy("sleep"));
    script(2).answer(busy("vim"));
    app.select_tab("script 2", cx);
    app.item_asks_close(1, cx);
    assert_eq!(app.wait_tab_question(cx), busy_lines("sleep is running in script 1.", "Close Terminal ends it."));
    assert!(!script(1).was_closed() && !script(2).was_closed());
    app.keys("escape", cx);

    script(1).answer(Running::Idle);
    app.select_tab("script 2", cx);
    app.item_asks_close(1, cx);
    app.wait_until("the idle tab to close", cx, |_, _| script(1).was_closed());
    assert!(!script(2).was_closed());
}

// Breaks: the geometry of the popover: not 340 wide, not below the close slot with a 4 px gap, not
// at the clicked tab's left edge, buttons not 28 high and 8 apart, a button less than 60 px below the click point
// (a double click would hit it), Cancel not focused. A bug (a popover under the wrong tab, an Enter after the click
// ending the program).
#[gpui_kit::test]
fn the_popover_sits_under_the_tab_with_the_measured_rectangles_and_cancel_focused(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = open_items(2, cx);
    script(2).answer(busy("sleep"));
    app.select_tab("script 2", cx);
    app.close_tab("script 2", cx);
    app.wait_tab_question(cx);
    app.frame(cx);
    let tab = app.rect(app.numbered("tab", "script 2", cx), cx);
    let slot = app.rect(app.numbered("close", "script 2", cx), cx);
    let (left, top, width, _) = app.rect("close-confirm", cx);
    assert_eq!(width, 340.);
    assert_eq!(left, tab.0, "its left edge is the tab's");
    assert_eq!(top, slot.1 + slot.3 + 4., "4 px below the close slot");
    let accept = app.rect("close-confirm-accept", cx);
    let cancel = app.rect("close-confirm-cancel", cx);
    assert_eq!((accept.3, cancel.3), (28., 28.));
    assert_eq!(accept.1, cancel.1, "one row");
    assert_eq!(cancel.0 - (accept.0 + accept.2), 8., "Close Terminal, 8 px, Cancel");
    assert_eq!(left + width - (cancel.0 + cancel.2), 13., "right-aligned inside 1 px border + 12 padding");
    let click_y = slot.1 + slot.3 / 2.;
    assert!(accept.1 >= click_y + 60., "buttons are at least 60 px below the click point");
    assert_eq!(app.tab_focus(cx).as_deref(), Some("Cancel"));
}

#[gpui_kit::test]
fn the_close_question_grows_to_fit_its_warning_and_wraps_in_a_narrow_window(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = open_items(1, cx);
    script(1).answer(busy(&"build-script-".repeat(5)));
    for (width, wraps) in [(1280., false), (500., true)] {
        app.resize(width, 800., cx);
        app.close_tab("script 1", cx);
        app.wait_tab_question(cx);
        app.frame(cx);
        let popup = app.bounds_of("close-confirm", cx);
        let text = app.bounds_of("close-question-text", cx);
        let cancel = app.bounds_of("close-confirm-cancel", cx);
        assert!(popup.size.width > px(340.), "the dialog expands for the warning");
        assert!(popup.right() <= px(width - 8.), "the dialog stays inside the window");
        assert_eq!(popup.right() - text.right(), px(13.), "one border pixel and the right padding");
        assert_eq!(text.right(), cancel.right(), "the text and buttons share the right inset");
        assert_eq!(text.size.height > px(19.), wraps, "warning wrapping at {width} px");
        app.keys("escape", cx);
    }
}

// Breaks: the popover runs out of the window at the strip's end (no move left), or keeps a margin other than 8 px.
// A bug ("a tab at the strip's right end gives a popover 8 px inside the window's right edge").
#[gpui_kit::test]
fn a_tab_at_the_strips_end_gives_a_popover_eight_pixels_inside_the_window(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = open_scripts(cx, size(px(500.), px(800.)), SCRIPT_ONLY);
    for _ in 1..4 {
        app.click("new-script", cx);
    }
    script(4).answer(busy("sleep"));
    app.close_tab("script 4", cx);
    app.wait_tab_question(cx);
    app.frame(cx);
    let tab = app.rect(app.numbered("tab", "script 4", cx), cx);
    assert!(tab.0 + 340. > 492., "the setup: the unmoved popover would leave the window");
    let (left, _, width, _) = app.rect("close-confirm", cx);
    assert_eq!(left + width, 492.);
}

// Breaks: a middle click on an inactive tab switches to it (or anchors at the active tab, or names the active tab's
// label). A bug.
#[gpui_kit::test]
fn a_middle_click_on_an_inactive_tab_leaves_the_active_one_and_anchors_at_the_clicked_one(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = open_items(3, cx);
    script(3).answer(busy("sleep"));
    app.select_tab("script 1", cx);
    app.middle_click(app.numbered("tab", "script 3", cx), cx);
    let lines = app.wait_tab_question(cx);
    assert_eq!(lines[1], "sleep is running in script 3.");
    assert_eq!(app.active_tab(cx).as_deref(), Some("script 1"));
    app.frame(cx);
    assert_eq!(app.rect("close-confirm", cx).0, app.rect(app.numbered("tab", "script 3", cx), cx).0);
}

// Breaks: Enter straight after the click ends the program (the primary button focused), or a key reaches the item;
// Tab does not move to the other button or leaves the popover; Space on Close Terminal does not end and close.
// A bug.
#[gpui_kit::test]
fn enter_straight_after_opening_cancels_tab_cycles_and_space_on_close_terminal_closes(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = open_items(2, cx);
    script(2).answer(busy("sleep"));
    app.close_tab("script 2", cx);
    app.wait_tab_question(cx);
    app.press_enter(cx);
    assert!(!tab_open(&app, cx), "Enter = Cancel");
    assert!(!script(2).was_closed());
    assert_eq!(app.tabs(cx).len(), 2);

    app.close_tab("script 2", cx);
    app.wait_tab_question(cx);
    app.press_key("tab", cx);
    assert_eq!(app.tab_focus(cx).as_deref(), Some("Close Terminal"));
    app.press_key("tab", cx);
    assert_eq!(app.tab_focus(cx).as_deref(), Some("Cancel"), "the focus stays inside the popover");
    app.press_key("tab", cx);
    app.press_key("space", cx);
    app.wait_until("the tab to close", cx, |this, cx| this.tabs(cx) == ["script 1"]);
    assert!(script(2).was_closed());
    assert!(!tab_open(&app, cx));
}

// Breaks: Close Terminal does not close the tab or the item (the click on the accept button is lost), or the popover
// stays. A bug ("Close Terminal: the popover closes, the terminal ends, the tab goes").
#[gpui_kit::test]
fn close_terminal_ends_the_item_and_closes_the_tab_and_the_popover(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = open_items(2, cx);
    script(1).answer(busy("sleep"));
    app.close_tab("script 1", cx);
    app.wait_tab_question(cx);
    app.click("close-confirm-accept", cx);
    assert_eq!(app.tabs(cx), ["script 2"]);
    assert!(script(1).was_closed());
    assert!(!tab_open(&app, cx));
}

// Breaks: the row is not read again while the question is open (stale), or the question answers itself by closing
// the tab; the new words are wrong. A bug (within 1.5 s the row reads "No program is running in ... any more."
// and the popover stays open; a job that starts changes the row the same way).
#[gpui_kit::test]
fn the_open_question_follows_the_program_once_a_second_and_never_closes_by_itself(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = open_items(1, cx);
    script(1).answer(busy("sleep"));
    app.close_tab("script 1", cx);
    app.wait_tab_question(cx);
    script(1).answer(Running::Idle);
    app.advance(Duration::from_millis(1500), cx);
    assert_eq!(
        app.tab_lines(cx).unwrap(),
        busy_lines("No program is running in script 1 any more.", "Close Terminal closes it.")
    );
    assert_eq!(app.tabs(cx), ["script 1"], "nothing closes by itself");
    script(1).answer(background("sleep"));
    app.advance(Duration::from_millis(1500), cx);
    assert_eq!(
        app.tab_lines(cx).unwrap(),
        busy_lines("sleep is running in the background in script 1.", "Close Terminal ends it.")
    );
}

// Breaks: a probe that never answers freezes the close (no question ever), is read as idle (the tab closes), or is
// given the wrong bound (answers Unknown at once, or never). A bug (no answer within 500 ms = Unknown, which
// asks; the UI stays alive meanwhile). Each probe runs on its own thread under the test clock's timer.
#[gpui_kit::test]
fn a_probe_that_never_answers_asks_as_unknown_after_half_a_second_and_the_close_waits_for_it(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = open_items(2, cx);
    script(2).hang();
    app.close_tab("script 2", cx);
    app.advance(Duration::from_millis(400), cx);
    assert!(!tab_open(&app, cx), "still waiting for the answer");
    assert_eq!(app.tabs(cx).len(), 2, "and the tab is not closed meanwhile");
    app.select_tab("script 1", cx);
    assert_eq!(app.active_tab(cx).as_deref(), Some("script 1"), "the window is not frozen");
    app.advance(Duration::from_millis(200), cx);
    let lines = app.wait_tab_question(cx);
    assert_eq!(lines[1], "Cannot tell whether a program is running in script 2.");
    assert_eq!(app.tabs(cx).len(), 2);
    script(2).release();
}

// Breaks: a polling timer left running: a read with no question open, or a recheck faster than once a second
// while one is open. A bug (no read over 10 s of idle; at most one per terminal per second while open).
#[gpui_kit::test]
fn nothing_is_read_while_no_question_is_open_and_at_most_once_a_second_while_one_is(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = open_items(2, cx);
    script(1).answer(busy("sleep"));
    script(2).answer(busy("sleep"));
    app.advance(Duration::from_secs(10), cx);
    assert_eq!((script(1).calls(), script(2).calls()), (0, 0), "no question open: no read");

    app.close_tab("script 1", cx);
    app.wait_tab_question(cx);
    assert_eq!(script(1).calls(), 1, "one read at the act");
    for _ in 0..3 {
        app.advance(Duration::from_secs(1), cx);
    }
    let calls = script(1).calls();
    assert!((3..=4).contains(&calls), "about one a second while open, got {calls} reads in 3 s");
    assert_eq!(script(2).calls(), 0, "only the question's item is read");

    app.keys("escape", cx);
    let after = script(1).calls();
    app.advance(Duration::from_secs(10), cx);
    assert_eq!(script(1).calls(), after, "the timer ends with the question");
}

// Breaks: an item that ends by itself (`exit`) is asked about, or its open question stays about a dead tab.
// A bug (`ItemEnded` stays unconditional and an open question about that tab goes with it).
#[gpui_kit::test]
fn an_item_that_ends_by_itself_closes_its_tab_and_takes_its_question_with_it(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = open_items(2, cx);
    script(1).answer(busy("sleep"));
    script(2).answer(busy("sleep"));
    app.close_tab("script 1", cx);
    app.wait_tab_question(cx);
    script(1).end_by_itself(cx);
    app.frame(cx);
    assert_eq!(app.tabs(cx), ["script 2"]);
    assert!(!tab_open(&app, cx), "the question went with the tab");
    script(2).end_by_itself(cx);
    app.frame(cx);
    assert!(app.shows_empty_state(cx), "a busy item that ended is closed with no question");
}

// Breaks: the popover draws fixed button words instead of the ones `close_text` gives (AR-6): what the lines say
// is not what the buttons show. A bug.
#[gpui_kit::test]
fn the_buttons_of_the_tab_question_show_the_words_the_text_gives(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = open_items(1, cx);
    script(1).answer(busy("sleep"));
    app.close_tab("script 1", cx);
    let lines = app.wait_tab_question(cx);
    app.frame(cx);
    for word in &lines[3..] {
        assert_eq!(app.drawn_labelled(word, cx), 1, "{word}");
    }
}

// Breaks: a tab whose program ends while its close check runs still opens a question for the gone tab (the pending
// check opens it after the tab is gone), which takes the focus into an undrawn button (keys reach no terminal) and
// blocks every later x until it is dismissed. A bug (the release path; the tab is gone, nothing to ask about).
#[gpui_kit::test]
fn a_tab_that_ends_while_its_check_runs_closes_with_no_question_no_stolen_focus_and_other_xs_still_work(
    cx: &mut TestAppContext,
) {
    let (_guard, _folder, app) = open_items(3, cx);
    script(2).hang();
    script(3).answer(busy("sleep"));
    app.select_tab("script 1", cx);
    app.close_tab("script 2", cx);
    let focused = app.item_has_focus(1, cx);
    script(2).end_by_itself(cx);
    assert_eq!(app.tabs(cx), ["script 1", "script 3"], "the tab went with its program");
    app.advance(Duration::from_millis(700), cx);
    assert!(!tab_open(&app, cx), "no question for a tab that is gone");
    assert_eq!(app.item_has_focus(1, cx), focused, "the focus stays where it was");
    assert_eq!(app.tab_focus(cx), None, "and is not in a question's button");
    app.close_tab("script 3", cx);
    let lines = app.wait_tab_question(cx);
    assert_eq!(lines[1], "sleep is running in script 3.", "another tab's x still asks");
    script(2).release();
}

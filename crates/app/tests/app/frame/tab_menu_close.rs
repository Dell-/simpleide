//! What a closing item of a tab's menu asks before it closes: one question, over exactly
//! the tabs fixed when the item was used.

use contract::Saved;
use contract::points::Running;

use super::close_support::*;
use super::*;

const LOST: &str = "Your changes are lost if you don't save them.";

fn window_of(cx: &mut TestAppContext, plans: Vec<ItemPlan>) -> (tempfile::TempDir, Fixture) {
    let (guard, folder) = dir();
    let app = open_list(cx, TKIND_ALONE, Some(&folder));
    let count = plans.len();
    plan_items(plans);
    app.add_items(count, cx);
    (guard, app)
}

fn saves() -> Vec<u32> {
    opened_items().iter().map(|item| item.saves.get()).collect()
}

fn closes() -> Vec<u32> {
    opened_items().iter().map(|item| item.closes.get()).collect()
}

/// Two edited files, a clean one and the menu's own, and an edited one in another panel.
fn files(cx: &mut TestAppContext, first: Saved) -> (tempfile::TempDir, Fixture, u32) {
    let plans = vec![
        ItemPlan::named("a").unsaved(first),
        ItemPlan::named("b").unsaved(Saved::Done),
        ItemPlan::named("c"),
        ItemPlan::named("d"),
    ];
    let (guard, app) = window_of(cx, plans);
    let panel = app.panel_numbers(cx)[0];
    plan_items(vec![ItemPlan::named("x").unsaved(Saved::Done)]);
    app.split(panel, cx);
    (guard, app, panel)
}

fn close_others_of_d(app: &Fixture, panel: u32, cx: &mut TestAppContext) -> Vec<String> {
    app.right_click_tab(panel, "d", cx);
    app.use_menu("close-others", cx);
    let lines = app.wait_window_question(cx);
    app.frame(cx);
    lines
}

fn tabs_of(app: &Fixture, panel: u32, cx: &mut TestAppContext) -> Vec<String> {
    app.panels(cx).into_iter().find(|p| p.id == panel).map(|p| p.tabs).unwrap_or_default()
}

// Breaks (data loss): tabs close with no question, one question per file, a file of another panel listed or
// written, Cancel closing or writing, Don't Save writing.
#[gpui_kit::test]
fn unsaved_files_of_the_act_are_asked_once_and_only_they_are_written(cx: &mut TestAppContext) {
    let (_guard, app, panel) = files(cx, Saved::Done);
    let question =
        ["Save changes to 2 files?", "/proj/a", "/proj/b", LOST, "Save All", "Don't Save", "Cancel"].map(String::from);
    assert_eq!(close_others_of_d(&app, panel, cx), question);
    assert_eq!(app.window_focus(cx).as_deref(), Some("Save All"));
    app.keys("escape", cx);
    app.frame(cx);
    assert!(app.window_lines(cx).is_none());
    assert_eq!((tabs_of(&app, panel, cx).len(), saves(), closes()), (4, vec![0; 5], vec![0; 5]));

    close_others_of_d(&app, panel, cx);
    app.click("close-dialog-accept", cx);
    app.wait_until("the others to close", cx, |app, cx| tabs_of(app, panel, cx) == ["d"]);
    assert_eq!((saves(), closes()), (vec![1, 1, 0, 0, 0], vec![1, 1, 1, 0, 0]));
}

#[gpui_kit::test]
fn dont_save_closes_the_acts_tabs_and_writes_nothing(cx: &mut TestAppContext) {
    let (_guard, app, panel) = files(cx, Saved::Done);
    close_others_of_d(&app, panel, cx);
    app.click("close-dialog-discard", cx);
    app.wait_until("the others to close", cx, |app, cx| tabs_of(app, panel, cx) == ["d"]);
    assert_eq!((saves(), closes()), (vec![0; 5], vec![1, 1, 1, 0, 0]));
}

// Breaks (data loss): a refused save still closes tabs, or stops the other save.
#[gpui_kit::test]
fn a_refused_save_closes_no_tab(cx: &mut TestAppContext) {
    let (_guard, app, panel) = files(cx, Saved::Refused);
    close_others_of_d(&app, panel, cx);
    app.click("close-dialog-accept", cx);
    app.wait_until("the question to close", cx, |app, cx| app.window_lines(cx).is_none());
    assert_eq!(tabs_of(&app, panel, cx), ["a", "b", "c", "d"]);
    assert_eq!((saves(), closes()), (vec![1, 1, 0, 0, 0], vec![0; 5]));
    assert!(app.notices(cx).contains(&"Cannot save a".to_string()));
}

// Breaks: an act that closes one tab of value asks in the `Dialog`, or closes it unasked.
#[gpui_kit::test]
fn an_act_on_one_tab_asks_at_that_tab(cx: &mut TestAppContext) {
    let plans = vec![
        ItemPlan::named("job").running(Running::Front(Some("sleep".into()))),
        ItemPlan::named("text").unsaved(Saved::Done),
    ];
    let (_guard, app) = window_of(cx, plans);
    // (the menu's tab, the item, what the popover is about)
    let cases = [
        ("job", "close", "sleep is running in job."),
        ("text", "close-others", "sleep is running in job."),
        ("text", "close-to-the-left", "sleep is running in job."),
        ("job", "close-others", LOST),
        ("job", "close-to-the-right", LOST),
    ];
    for (tab, row, about) in cases {
        app.close_from(tab, row, cx);
        let lines = app.wait_tab_question(cx);
        assert_eq!(lines[1], about, "{tab} {row}");
        assert!(app.window_lines(cx).is_none());
        app.keys("escape", cx);
        app.frame(cx);
        assert_eq!(app.tabs(cx), ["job", "text"], "{tab} {row}");
    }
    assert_eq!(closes(), [0, 0]);
}

// Breaks: two tabs, one of value, ask in the popover: the act is not about one tab.
#[gpui_kit::test]
fn an_act_on_several_tabs_asks_in_the_dialog_even_for_one_of_value(cx: &mut TestAppContext) {
    let plans = vec![ItemPlan::named("job").running(Running::Front(Some("sleep".into()))), ItemPlan::named("idle")];
    let (_guard, app) = window_of(cx, plans);
    app.close_from("idle", "close-all", cx);
    assert_eq!(
        app.wait_window_question(cx),
        [
            "Close 2 terminals?",
            "sleep is running in job.",
            "Closing these terminals ends it.",
            "Close Terminals",
            "Cancel"
        ]
    );
    assert!(app.tab_lines(cx).is_none());
    assert_eq!(app.window_focus(cx).as_deref(), Some("Cancel"));
}

fn three_busy(cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture) {
    let (guard, _folder, app) = open_items(3, cx);
    for number in 1..=3 {
        script(number).answer(busy("sleep"));
    }
    (guard, app)
}

// Breaks: a question about tabs that are gone, a panic, or the focused terminal's end takes the keys from the question.
#[gpui_kit::test]
fn a_terminal_of_the_set_that_ends_leaves_the_question_and_the_last_takes_it_away(cx: &mut TestAppContext) {
    let (_guard, app) = three_busy(cx);
    app.close_from("script 1", "close-all", cx);
    app.wait_window_question(cx);
    app.frame(cx);
    script(3).end_by_itself(cx);
    app.advance(Duration::from_millis(1100), cx);
    let lines = app.window_lines(cx).expect("the question stays");
    assert_eq!(lines[..3], ["Close 2 terminals?", "sleep is running in script 1.", "sleep is running in script 2."]);
    assert_eq!(app.window_focus(cx).as_deref(), Some("Cancel"));
    script(1).end_by_itself(cx);
    script(2).end_by_itself(cx);
    app.advance(Duration::from_millis(1100), cx);
    assert!(app.window_lines(cx).is_none());
    assert!(app.alive(cx) && app.tabs(cx).is_empty());
}

/// The check of what runs waits for `release` of this item instead of its half a second.
fn hold_the_check(number: usize, cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(::frame::test_support::ClosingCheckLimit(Duration::from_secs(60))));
    script(number).hang();
}

// Breaks: the set is computed again at the answer: a tab opened after the item was used is ended unasked.
#[gpui_kit::test]
fn a_tab_opened_after_the_item_was_used_stays(cx: &mut TestAppContext) {
    let (_guard, app) = three_busy(cx);
    hold_the_check(2, cx);
    app.close_from("script 1", "close-all", cx);
    app.click("new-script", cx);
    script(2).release();
    let lines = app.wait_window_question(cx);
    assert_eq!(lines[0], "Close 3 terminals?");
    app.frame(cx);
    app.click("close-dialog-accept", cx);
    app.wait_until("the three to close", cx, |app, cx| app.tabs(cx) == ["script 4"]);
    assert!(!script(4).was_closed());
}

// Breaks: a popover opened while the item reads what runs stays under the `Dialog`: two questions at once.
#[gpui_kit::test]
fn there_is_one_question_when_an_x_is_clicked_while_the_item_reads(cx: &mut TestAppContext) {
    let (_guard, app) = three_busy(cx);
    hold_the_check(1, cx);
    app.close_from("script 1", "close-all", cx);
    app.close_tab("script 3", cx);
    app.wait_tab_question(cx);
    script(1).release();
    app.wait_window_question(cx);
    assert!(app.tab_lines(cx).is_none());
}

// Breaks: Cancel leaves the keyboard elsewhere than where it was before the menu.
#[gpui_kit::test]
fn cancel_gives_the_focus_back_to_where_it_was_before_the_menu(cx: &mut TestAppContext) {
    let (_guard, app) = three_busy(cx);
    let first = app.panel_numbers(cx)[0];
    app.split(first, cx);
    assert!(app.item_has_focus(4, cx), "the setup: the new panel has the keys");
    app.right_click_tab(first, "script 1", cx);
    app.use_menu("close-all", cx);
    app.wait_window_question(cx);
    app.frame(cx);
    app.click("close-dialog-cancel", cx);
    app.frame(cx);
    assert!(app.item_has_focus(4, cx));
    assert_eq!(app.panels(cx).len(), 2);
}

// Breaks: with nothing focused before the menu, Cancel leaves the keyboard nowhere until a click.
#[gpui_kit::test]
fn cancel_gives_the_keyboard_to_the_terminal_when_nothing_had_it_before_the_menu(cx: &mut TestAppContext) {
    let (_guard, app) = three_busy(cx);
    cx.update_window(app.window.into(), |_, window, cx| window.blur(cx)).unwrap();
    app.frame(cx);
    assert!(!app.item_has_focus(3, cx), "the setup: nothing has the keys");
    app.close_from("script 1", "close-all", cx);
    app.wait_window_question(cx);
    app.frame(cx);
    app.click("close-dialog-cancel", cx);
    app.frame(cx);
    assert!(app.item_has_focus(3, cx));
}

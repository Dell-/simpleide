//! What the tab's and the window's questions do with unsaved files. The items are the test
//! kind's; a held save ends when the test says.

use contract::Saved;
use contract::points::Running;

use super::restart_port::two_panels;
use super::*;

fn window_of(cx: &mut TestAppContext, plans: Vec<ItemPlan>) -> (tempfile::TempDir, PathBuf, Fixture) {
    let (guard, folder) = dir();
    let app = open_list(cx, TKIND_ALONE, Some(&folder));
    let count = plans.len();
    plan_items(plans);
    app.add_items(count, cx);
    (guard, folder, app)
}

fn saves() -> Vec<u32> {
    opened_items().iter().map(|item| item.saves.get()).collect()
}

fn closes() -> Vec<u32> {
    opened_items().iter().map(|item| item.closes.get()).collect()
}

/// Everything that could cancel or answer a question a second time.
fn poke_window_question(app: &Fixture, cx: &mut TestAppContext) {
    app.keys("escape", cx);
    app.press_enter(cx);
    app.click_overlay(cx);
    app.click("close-dialog-cancel", cx);
    app.click("close-dialog-discard", cx);
    app.click("close-dialog-accept", cx);
    app.system_close(cx);
}

// Breaks (bug): the tab closes before its save ends, closes after a refused save, or a second act during the save
// cancels the question or saves twice; Don't Save writes or keeps the tab.
#[gpui_kit::test]
fn a_tab_stays_while_its_save_runs_and_after_a_refusal(cx: &mut TestAppContext) {
    let plans = vec![ItemPlan::named("t1").held(), ItemPlan::named("t2").unsaved(Saved::Done)];
    let (_guard, _folder, app) = window_of(cx, plans);

    app.close_tab("t2", cx);
    app.click("close-confirm-discard", cx);
    assert_eq!((app.tabs(cx), saves(), closes()), (vec!["t1".to_string()], vec![0, 0], vec![0, 1]));

    app.close_tab("t1", cx);
    app.click("close-confirm-accept", cx);
    app.frame(cx);
    app.keys("escape", cx);
    app.press_enter(cx);
    app.close_tab("t1", cx);
    app.click("close-confirm-cancel", cx);
    app.click("close-confirm-discard", cx);
    app.system_close(cx);
    assert!(app.tab_lines(cx).is_some() && app.window_lines(cx).is_none(), "the question stays as it is");
    assert_eq!((app.tabs(cx), saves()[0]), (vec!["t1".to_string()], 1));

    opened_items()[0].finish_save(Saved::Refused);
    app.wait_until("the question to close", cx, |app, cx| app.tab_lines(cx).is_none());
    assert_eq!((app.tabs(cx), closes()[0]), (vec!["t1".to_string()], 0));
    assert!(app.notices(cx).contains(&"Cannot save t1".to_string()));

    app.close_tab("t1", cx);
    app.click("close-confirm-accept", cx);
    opened_items()[0].finish_save(Saved::Done);
    app.wait_until("the tab to close", cx, |app, cx| app.tabs(cx).is_empty());
}

// Breaks (bug, data loss): the close asked through the restart port skips the question about an unsaved file, or
// asks another one than the window's button.
#[gpui_kit::test]
fn close_window_of_the_restart_port_asks_as_the_windows_button_does(cx: &mut TestAppContext) {
    let (_guard, _folder, app) = window_of(cx, vec![ItemPlan::named("t1").unsaved(Saved::Done)]);
    app.title_bar_close(cx);
    let by_button = app.wait_window_question(cx);
    app.click("close-dialog-cancel", cx);
    let restart = app.window_restart(cx);
    cx.update(|cx| restart.close_window(cx));
    assert_eq!(app.wait_window_question(cx), by_button);
    app.click("close-dialog-cancel", cx);
    assert!(app.alive(cx) && app.window_lines(cx).is_none(), "Cancel keeps the window");
    assert_eq!(saves(), [0]);
}

// Breaks (bug, data loss): the window closes with no question while a hidden panel holds unsaved text, Cancel or
// Escape saves, or the window goes before every save has ended.
#[gpui_kit::test]
fn the_window_names_every_unsaved_file_and_closes_only_after_all_saves(cx: &mut TestAppContext) {
    let app = two_panels(cx, ItemPlan::named("t1").held(), ItemPlan::named("u1").held());

    app.system_close(cx);
    assert_eq!(
        app.wait_window_question(cx),
        [
            "Save changes to 2 files?",
            "/proj/t1",
            "/proj/u1",
            "Your changes are lost if you don't save them.",
            "Save All",
            "Don't Save",
            "Cancel"
        ]
    );
    assert_eq!(app.window_focus(cx).as_deref(), Some("Save All"));
    app.keys("escape", cx);
    assert!(app.alive(cx) && app.window_lines(cx).is_none());
    assert_eq!(saves(), [0, 0]);

    app.system_close(cx);
    app.wait_window_question(cx);
    app.frame(cx);
    app.press_enter(cx);
    app.frame(cx);
    poke_window_question(&app, cx);
    assert!(app.alive(cx) && app.window_lines(cx).is_some(), "the question stays while the saves run");
    assert_eq!(saves(), [1, 1]);

    opened_items()[0].finish_save(Saved::Done);
    app.advance(Duration::from_millis(100), cx);
    assert!(app.alive(cx), "one save is still running");
    opened_items()[1].finish_save(Saved::Done);
    app.wait_closed(cx);
}

// Breaks (bug): a refused Save and Close still ends the programs or the window, or stops the other save; Close Without
// Saving writes.
#[gpui_kit::test]
fn a_refused_save_and_close_ends_nothing_and_without_saving_writes_nothing(cx: &mut TestAppContext) {
    let plans = vec![
        ItemPlan::named("t1").unsaved(Saved::Refused),
        ItemPlan::named("t2").unsaved(Saved::Done),
        ItemPlan::named("job").running(Running::Front(Some("sleep".into()))),
    ];
    let (_guard, _folder, app) = window_of(cx, plans);

    app.system_close(cx);
    let lines = app.wait_window_question(cx);
    assert_eq!(
        lines[lines.len() - 5..],
        [
            "sleep is running in job.",
            "Closing the window ends it.",
            "Save and Close",
            "Close Without Saving",
            "Cancel"
        ]
    );
    assert_eq!(app.window_focus(cx).as_deref(), Some("Cancel"));
    app.frame(cx);
    app.click("close-dialog-accept", cx);
    app.wait_until("the question to close", cx, |app, cx| app.window_lines(cx).is_none());
    assert!(app.alive(cx));
    assert_eq!((saves(), closes()), (vec![1, 1, 0], vec![0, 0, 0]));
    assert!(app.notices(cx).contains(&"Cannot save t1".to_string()));

    app.system_close(cx);
    app.wait_window_question(cx);
    app.frame(cx);
    app.click("close-dialog-discard", cx);
    app.wait_closed(cx);
    assert_eq!(saves(), [1, 1, 0]);
}

// Breaks (bug): the list is frozen at the first read (a file that joins is not offered its Save), a program that starts
// leaves a button that ends it focused, or the question closes by itself once nothing is unsaved.
#[gpui_kit::test]
fn the_open_question_follows_the_set_and_never_closes_by_itself(cx: &mut TestAppContext) {
    let plans = vec![ItemPlan::named("t1").unsaved(Saved::Done), ItemPlan::named("t2")];
    let (_guard, _folder, app) = window_of(cx, plans);
    app.system_close(cx);
    app.wait_window_question(cx);
    let items = opened_items();

    items[1].unsaved.replace(ItemPlan::named("t2").unsaved(Saved::Done).unsaved);
    items[1].running.replace(Some(Running::Front(Some("vim".into()))));
    app.advance(Duration::from_millis(1100), cx);
    let lines = app.window_lines(cx).unwrap();
    assert_eq!(lines[..3], ["Save changes to 2 files?", "/proj/t1", "/proj/t2"]);
    assert_eq!(lines[lines.len() - 3..], ["Save and Close", "Close Without Saving", "Cancel"]);
    assert_eq!(app.window_focus(cx).as_deref(), Some("Cancel"));

    items[0].unsaved.replace(None);
    items[1].unsaved.replace(None);
    items[1].running.replace(Some(Running::Idle));
    app.advance(Duration::from_millis(1100), cx);
    let lines = app.window_lines(cx).expect("the question stays");
    assert_eq!(lines[..2], ["Save changes to 2 files?", "No unsaved changes any more."]);
    app.click("close-dialog-accept", cx);
    app.wait_closed(cx);
    assert_eq!(saves(), [0, 0]);
}

// Breaks (bug, data loss): another project replaces the tabs with no question; Save and Open is offered for a file
// that cannot be saved, or opens before its save ends.
#[gpui_kit::test]
fn opening_a_project_here_asks_and_opens_only_after_the_save(cx: &mut TestAppContext) {
    let (_guard, folder, app) = window_of(cx, vec![ItemPlan::named("t1").held()]);
    let (_other_guard, other) = dir();
    let ask = |cx: &mut TestAppContext| {
        cx.update(|cx| app.app.update(cx, |window, cx| window.open_requested(other.clone(), cx)));
        cx.run_until_parked();
        app.wait_window_question(cx);
        app.frame(cx);
    };

    ask(cx);
    app.click("close-dialog-accept", cx);
    assert_eq!(app.folder(cx), Some(folder.clone()), "the save is still running");
    opened_items()[0].finish_save(Saved::Refused);
    app.wait_until("the question to close", cx, |app, cx| app.window_lines(cx).is_none());
    assert_eq!((app.folder(cx), app.tabs(cx)), (Some(folder.clone()), vec!["t1".to_string()]));

    let gone = folder.join("t1");
    opened_items()[0].unsaved.replace(Some(contract::Unsaved { name: "t1".into(), path: gone, deleted: true, can_save: true }));
    std::fs::remove_dir(&folder).unwrap();
    let ports = app.ports(cx);
    cx.update(|cx| ports.folder_gone.report(cx));
    ask(cx);
    let lines = app.window_lines(cx).unwrap();
    assert!(lines.contains(&"Its folder no longer exists; its text is only in this tab.".to_string()), "{lines:?}");
    assert_eq!(app.window_focus(cx).as_deref(), Some("Cancel"));
    app.click("close-dialog-accept", cx);
    assert!(app.window_lines(cx).is_some(), "Save and Open is disabled");
    assert_eq!(saves(), [1]);
    app.click("close-dialog-discard", cx);
    app.wait_until("the other project", cx, |app, cx| app.folder(cx).as_ref() == Some(&other));
    assert_eq!(saves(), [1]);
}

//! The Restart popover with unsaved files. The item is the test kind's; its save ends when the test
//! says. Unix only (real install folder).
#![cfg(unix)]

use std::ffi::OsStr;

use contract::{Component, Saved};
use update::Install;

use super::update_pill::{install_version, installed, setup};
use super::update_popover::{answers_up, kill, write_script};
use super::*;
use crate::frame::{ItemPlan, TKIND, opened_items, plan_items};

const LIST: &[Component] = &[TKIND, updates_component::COMPONENT];

/// A window with one item of this plan and 0.3.1 installed; the popover is open.
fn asked(cx: &mut TestAppContext, plan: ItemPlan) -> (tempfile::TempDir, Install, tempfile::TempDir, Fixture) {
    let (install_dir, install) = installed();
    install_version(&install, "0.3.1");
    asked_in(cx, install_dir, install, LIST, vec![plan])
}

/// A window of these components with an item for each plan and what `install` holds; the popover is open.
pub(super) fn asked_in(
    cx: &mut TestAppContext,
    install_dir: tempfile::TempDir,
    install: Install,
    list: &[Component],
    plans: Vec<ItemPlan>,
) -> (tempfile::TempDir, Install, tempfile::TempDir, Fixture) {
    asked_with(cx, install_dir, install, list, plans, &[])
}

/// `asked_in` with these variables in the launch's environment.
pub(super) fn asked_with(
    cx: &mut TestAppContext,
    install_dir: tempfile::TempDir,
    install: Install,
    list: &[Component],
    plans: Vec<ItemPlan>,
    variables: &[(&str, &OsStr)],
) -> (tempfile::TempDir, Install, tempfile::TempDir, Fixture) {
    write_script(&install.binary(), &answers_up(""));
    let (guard, folder) = dir();
    cx.executor().allow_parking();
    let window_setup = setup(&install, install.binary()).apply(cx);
    cx.update(|cx| {
        ::frame::test_support::init_with_probe(cx, None, list, &Choices::all_on(), crate::frame::test_facts(variables))
    });
    let items = plans.len();
    plan_items(plans);
    let arg = Some(folder.as_os_str().to_owned());
    let start: StartInstance = Rc::new(|_| Ok(()));
    let mut content = None;
    let window = cx.open_window(size(px(1280.), px(800.)), |window, cx| {
        let app = cx.new(|cx| {
            AppWindow::from_prepared_launch(arg, start, window_setup, ProjectsSetup::none(), window, cx)
        });
        content = Some(app.clone());
        Root::new(app, window, cx)
    });
    cx.run_until_parked();
    let app = Fixture { _home: tempfile::tempdir().unwrap(), window, app: content.unwrap(), launched: Default::default() };
    app.wait_for_shells(cx);
    app.frame(cx);
    app.add_items(items, cx);
    app.wait_for_pill("Restart to Update", cx);
    app.open_popover_when_answered(cx);
    app.frame(cx);
    (install_dir, install, guard, app)
}

pub(super) fn wait_restarted(app: &Fixture, install: &Install, cx: &mut TestAppContext) {
    let started = Instant::now();
    while app.alive(cx) {
        assert!(started.elapsed() < Duration::from_secs(10), "the window did not restart");
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(20));
    }
    let pid = std::fs::read_to_string(install.dir().join("fakepid")).unwrap();
    kill(pid.trim().parse().unwrap());
}

fn buttons(accept: &str, enabled: bool) -> Vec<(String, bool)> {
    [accept, "Restart Without Saving", "Cancel"].map(|label| (label.to_string(), enabled)).to_vec()
}

// Breaks (bug, data loss): the restart drops unsaved text with no row and no save, starts while the save runs or
// after a refused one, or the popover can be closed meanwhile.
#[gpui_kit::test]
fn save_and_restart_restarts_only_after_the_save(cx: &mut TestAppContext) {
    let (_install_dir, install, _guard, app) = asked(cx, ItemPlan::named("t1").held());
    assert_eq!(app.popover(cx).unwrap()[2], "Unsaved changes in t1.");
    assert_eq!(app.popover_buttons(cx), buttons("Save and Restart", true));
    assert_eq!(app.popover_focus(cx).as_deref(), Some("Cancel"));
    // Breaks: Cancel wraps under the other two.
    let (left, _, width, _) = app.rect("update-popover", cx);
    let row = ["update-restart", "update-discard", "update-cancel"].map(|id| app.rect(id, cx));
    assert_eq!(row.map(|button| button.1), [row[0].1; 3], "one row");
    assert!(row[0].0 >= left && row[2].0 + row[2].2 <= left + width, "inside the popover: {row:?}");

    app.click("update-restart", cx);
    app.frame(cx);
    assert_eq!(app.popover_buttons(cx), buttons("Save and Restart", false));
    app.keys("escape", cx);
    app.click("update-cancel", cx);
    app.click("update-discard", cx);
    app.click("update-restart", cx);
    app.keys("ctrl-o", cx);
    app.frame(cx);
    assert!(!cx.did_prompt_for_paths(), "a window key does nothing while the save runs");
    assert!(app.popover(cx).is_some() && app.alive(cx));
    assert_eq!(opened_items()[0].saves.get(), 1);
    assert!(!install.dir().join("args").exists(), "nothing is started while the save runs");

    opened_items()[0].finish_save(Saved::Refused);
    app.wait_until("the popover to close", cx, |app, cx| app.popover(cx).is_none());
    assert!(app.alive(cx) && !install.dir().join("args").exists());
    assert!(app.notices(cx).contains(&"Cannot save t1".to_string()));

    app.open_popover_when_answered(cx);
    app.frame(cx);
    app.click("update-restart", cx);
    opened_items()[0].finish_save(Saved::Done);
    wait_restarted(&app, &install, cx);
}

// Breaks (bug): the row vanishes (and the buttons move) once nothing is unsaved; Restart Without Saving saves.
#[gpui_kit::test]
fn restart_without_saving_writes_nothing_and_a_settled_row_stays(cx: &mut TestAppContext) {
    let (_install_dir, install, _guard, app) = asked(cx, ItemPlan::named("t1").unsaved(Saved::Done));
    let item = opened_items()[0].clone();
    item.unsaved.replace(None);
    app.wait_within(Duration::from_secs(4), "the settled row", cx, |app, cx| {
        app.popover(cx).is_some_and(|lines| lines.iter().any(|line| line == "No unsaved changes any more."))
    });
    assert_eq!(app.popover_buttons(cx), buttons("Save and Restart", true));
    app.frame(cx);
    app.click("update-discard", cx);
    wait_restarted(&app, &install, cx);
    assert_eq!(item.saves.get(), 0);
}

// Breaks (bug, data loss): Save and Restart takes a text that nothing can save for saved.
#[gpui_kit::test]
fn a_text_that_cannot_be_saved_stops_save_and_restart(cx: &mut TestAppContext) {
    let mut plan = ItemPlan::named("t1").unsaved(Saved::Done);
    plan.unsaved.as_mut().unwrap().can_save = false;
    let (_install_dir, install, _guard, app) = asked(cx, plan);
    assert_eq!(app.popover(cx).unwrap()[2], "Unsaved changes in t1.");
    let mut shown = buttons("Save and Restart", true);
    shown[0].1 = false;
    assert_eq!(app.popover_buttons(cx), shown);
    app.click("update-restart", cx);
    app.frame(cx);
    assert!(app.popover(cx).is_some() && app.alive(cx));
    assert!(!install.dir().join("args").exists());
    app.click("update-discard", cx);
    wait_restarted(&app, &install, cx);
}

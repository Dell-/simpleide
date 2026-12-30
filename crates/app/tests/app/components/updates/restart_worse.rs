//! The second look at the press of Restart: it stops only when the restart would now end or lose more than the
//! popover showed. The items are the test kind's. Unix only (real install folder).
#![cfg(unix)]

use contract::points::{RestartImpact, Running, WindowState};
use contract::{
    Adopted, Component, Impact, KeptState, Keeps, Over, Placement, Ports, RestartImpactPart, Saved, WindowParts,
    WindowStatePart,
};
use gpui_kit::{App, Task};
use update::{Install, Manifest};

use super::restart_unsaved::{asked_in, asked_with, wait_restarted};
use super::update_pill::{installed, manifest};
use super::*;
use crate::frame::{ItemPlan, TKIND, opened_items, part};

pub(super) const REASON: &str = "Test programs end because the test says so.";

/// A program of this version would run without the part that keeps the kind.
const OFF_VERSION: u32 = 9;

/// Kept by a program that takes version 1 of the kind, else ended.
fn kept_in_version_1(keeps: &[Keeps], _: &WindowParts, _: &App) -> Impact {
    if keeps.iter().any(|kept| kept.component == "tkind" && kept.version == 1) {
        Impact::Kept
    } else if keeps.iter().any(|kept| kept.component == "tkind" && kept.version == OFF_VERSION) {
        Impact::EndsWithout("zstate")
    } else {
        Impact::EndsBecause(REASON)
    }
}

const IMPACT: Component = part("zimpact", |start| {
    start.contribute::<RestartImpact>(RestartImpactPart { kind: "tkind", impact: kept_in_version_1 })
});
pub(super) const LIST: &[Component] = &[TKIND, IMPACT, updates_component::COMPONENT];

/// As Terminal: there is something to hand over only to a program that keeps the kind.
fn save_if_kept(keeps: &[Keeps], parts: &WindowParts, cx: &App) -> Option<KeptState> {
    let kept = kept_in_version_1(keeps, parts, cx) == Impact::Kept;
    kept.then(|| KeptState { text: "t1".into(), processes: Vec::new() })
}

fn adopt_nothing(_: Adopted, _: &WindowParts, _: &Ports, _: Placement, _: &mut App) -> Task<()> {
    Task::ready(())
}

const STATE: Component = part("zstate", |start| {
    start.contribute::<WindowState>(WindowStatePart {
        component: "zstate",
        kind: "tkind",
        save: save_if_kept,
        takes: |_| true,
        adopt: adopt_nothing,
        taken: |_, _| true,
        over: |_, _: Over, _| {},
        state: |_, _| None,
        left: None,
        unowned: None,
        waits: None,
        kept_running: |_| "kept".into(),
    })
});

/// The installed manifest of 0.3.1, which takes `version` of the test kind.
pub(super) fn install_keeping(install: &Install, version: u32) {
    let mut described = Manifest::parse(&manifest("0.3.1", "simple-ide", 1)).unwrap();
    described.keeps = vec![("tkind".into(), version)];
    std::fs::write(install.manifest(), described.write()).unwrap();
}

pub(super) fn program(name: &str, running: &str) -> ItemPlan {
    ItemPlan::named(name).running(Running::Front(Some(running.into())))
}

pub(super) fn keeping(
    cx: &mut TestAppContext,
    version: u32,
    plans: Vec<ItemPlan>,
) -> (tempfile::TempDir, Install, tempfile::TempDir, Fixture) {
    let (install_dir, install) = installed();
    install_keeping(&install, version);
    asked_in(cx, install_dir, install, LIST, plans)
}

/// Clicks without running any task, so that what changed since the popover was drawn is not shown first.
fn press(app: &Fixture, button: &'static str, cx: &mut TestAppContext) {
    cx.update_window(app.window.into(), |_, window, cx| window.click(button, cx)).unwrap();
}

/// The press ended in the popover: the window goes on, nothing was started and Cancel has the focus.
fn stopped(app: &Fixture, install: &Install, primary: &str, cx: &mut TestAppContext) {
    app.wait_until("the restart to stop", cx, |app, cx| {
        app.popover_buttons(cx).first() == Some(&(primary.to_string(), true))
    });
    app.frame(cx);
    assert!(app.alive(cx));
    assert!(!install.dir().join("args").exists(), "nothing was started");
    assert_eq!(app.pill(cx).as_deref(), Some("Restart to Update"));
    assert_eq!(app.popover_focus(cx).as_deref(), Some("Cancel"));
}

fn says_line(app: &Fixture, line: &str, cx: &mut TestAppContext) -> bool {
    app.popover(cx).unwrap().iter().any(|shown| shown.contains(line))
}

// Breaks (bug): the programs end after the popover said that they stay, or the target's `keeps` are never read.
#[gpui_kit::test]
fn a_kept_kind_that_ends_now_stops_the_restart_once(cx: &mut TestAppContext) {
    let (_install_dir, install, _guard, app) = keeping(cx, 1, vec![program("t1", "vim")]);
    assert!(!says_line(&app, "vim", cx), "a kept program has no row: {:?}", app.popover(cx));
    install_keeping(&install, 2);
    press(&app, "update-restart", cx);
    stopped(&app, &install, "Restart", cx);
    assert!(says_line(&app, "vim is running in t1.", cx), "the new facts: {:?}", app.popover(cx));
    app.click("update-restart", cx);
    wait_restarted(&app, &install, cx);
}

// Breaks (bug, data loss): a file that became unsaved after the popover was drawn is dropped, by either button that
// restarts at once.
#[gpui_kit::test]
fn a_new_unsaved_file_stops_the_restart(cx: &mut TestAppContext) {
    let (_install_dir, install, _guard, app) = keeping(cx, 1, vec![ItemPlan::named("t1")]);
    let item = opened_items()[0].clone();
    item.unsaved.replace(ItemPlan::named("t1").unsaved(Saved::Done).unsaved);
    press(&app, "update-restart", cx);
    stopped(&app, &install, "Save and Restart", cx);
    assert!(says_line(&app, "Unsaved changes in t1.", cx), "{:?}", app.popover(cx));
    app.click("update-discard", cx);
    wait_restarted(&app, &install, cx);
}

// Breaks (bug, data loss): Save and Restart saves what it was shown and drops a file that became unsaved meanwhile.
#[gpui_kit::test]
fn a_file_that_becomes_unsaved_during_the_save_stops_the_restart(cx: &mut TestAppContext) {
    let plans = vec![ItemPlan::named("t1").held(), ItemPlan::named("t2")];
    let (_install_dir, install, _guard, app) = keeping(cx, 1, plans);
    app.click("update-restart", cx);
    let items = opened_items();
    items[1].unsaved.replace(ItemPlan::named("t2").unsaved(Saved::Done).unsaved);
    // The refresh shows the second file while the first is being saved: the press was before it.
    app.wait_within(Duration::from_secs(4), "the second file's row", cx, |app, cx| says_line(app, "t2", cx));
    items[0].finish_save(Saved::Done);
    stopped(&app, &install, "Save and Restart", cx);
}

// Breaks (bug): a Restart that never starts while a program's name keeps changing, kept or not.
#[gpui_kit::test]
fn another_running_program_does_not_stop_the_restart(cx: &mut TestAppContext) {
    for version in [1, 2] {
        let (_install_dir, install, _guard, app) = keeping(cx, version, vec![program("t1", "vim")]);
        opened_items().last().unwrap().running.replace(Some(Running::Front(Some("cargo".into()))));
        press(&app, "update-restart", cx);
        wait_restarted(&app, &install, cx);
    }
}

// Breaks (bug): a window whose folder is gone says that the restart ends the programs, and then cannot restart while
// one lives.
#[gpui_kit::test]
fn a_gone_folder_restarts_and_ends_the_programs_as_told(cx: &mut TestAppContext) {
    let (install_dir, install) = installed();
    install_keeping(&install, 1);
    let list = &[TKIND, IMPACT, STATE, updates_component::COMPONENT];
    let (_install_dir, install, _guard, app) =
        asked_in(cx, install_dir, install, list, vec![program("t1", "vim")]);
    let ports = app.ports(cx);
    cx.update(|cx| ports.folder_gone.report(cx));
    app.wait_within(Duration::from_secs(4), "the program's row", cx, |app, cx| {
        says_line(app, "vim is running in t1.", cx)
    });
    app.click("update-restart", cx);
    wait_restarted(&app, &install, cx);
}

// Breaks (bug): the popover ends the programs without saying which part goes off.
#[gpui_kit::test]
fn the_popover_names_the_part_that_goes_off(cx: &mut TestAppContext) {
    let (install_dir, install) = installed();
    let mut described = Manifest::parse(&manifest("0.3.1", "simple-ide", 1)).unwrap();
    described.keeps = vec![("tkind".into(), OFF_VERSION), ("zstate".into(), 1)];
    std::fs::write(install.manifest(), described.write()).unwrap();
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir(home.path().join(".simple-ide")).unwrap();
    std::fs::write(home.path().join(".simple-ide/components"), "zstate = off\n").unwrap();
    let list = &[TKIND, IMPACT, STATE, updates_component::COMPONENT];
    let variables = [("HOME", home.path().as_os_str())];
    let (_install_dir, _install, _guard, app) =
        asked_with(cx, install_dir, install, list, vec![program("t1", "vim")], &variables);
    assert!(says_line(&app, "because zstate goes off.", cx), "{:?}", app.popover(cx));
}

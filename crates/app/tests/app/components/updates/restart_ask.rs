//! The Restart popover asks the window's restart port off the UI thread: the popover is not
//! shown until the answer; a second click starts no second ask; the popover asks again once a second, never two in
//! flight; a row of the answer is drawn in the popover. The item is the test kind's and hangs its probe (the ask lasts
//! the 500 ms limit), so "pending" is observable. Linux only (real install folder).
#![cfg(target_os = "linux")]

use contract::Component;
use contract::points::Running;

use super::update_pill::{install_version, installed, setup};
use super::update_popover::write_script;
use super::*;
use crate::frame::{ItemPlan, TKIND, opened_items, plan_items};

const LIST: &[Component] = &[TKIND, updates_component::COMPONENT];

// Breaks (bug): a popover that opens empty and shifts its buttons under the pointer (it opens before the answer); a
// double click that starts a second ask (two popovers, two probes); a popover that never asks again, or asks again while
// an ask is in flight; a row of the answer not drawn.
#[gpui_kit::test]
fn the_popover_waits_for_the_answer_asks_once_in_flight_and_again_every_second(cx: &mut TestAppContext) {
    let (_install_dir, install) = installed();
    install_version(&install, "0.3.1");
    write_script(&install.binary(), "exit 0");
    let (_guard, parent) = dir();
    let folder = parent.join("proj");
    std::fs::create_dir(&folder).unwrap();
    cx.executor().allow_parking();
    let window_setup = setup(&install, install.binary()).apply(cx);
    cx.update(|cx| {
        ::frame::test_support::init_with_probe(cx, None, LIST, &Choices::all_on(), crate::frame::test_facts(&[]))
    });
    plan_items(vec![ItemPlan::named("stuck").hanging()]);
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
    app.add_items(1, cx);
    app.wait_for_pill("Restart to Update", cx);
    let asks = || opened_items()[0].probe_threads.lock().unwrap().len();

    app.click("update-pill", cx);
    app.frame(cx);
    assert!(app.popover(cx).is_none(), "the popover is not shown until the answer");
    app.click("update-pill", cx);
    app.frame(cx);
    assert!(app.popover(cx).is_none(), "still waiting");
    app.wait_within(Duration::from_secs(3), "the popover after the answer", cx, |this, cx| this.popover(cx).is_some());
    assert_eq!(asks(), 1, "two clicks, one ask in flight");
    let lines = app.popover(cx).unwrap();
    assert!(lines.iter().any(|line| line.contains("stuck")), "the answer's row is drawn: {lines:?}");

    let opened = Instant::now();
    app.wait_within(Duration::from_secs(4), "a second ask", cx, |_, _| asks() >= 2);
    let seconds = opened.elapsed().as_secs() + 1;
    assert!(asks() as u64 <= seconds + 1, "never two in flight: {} asks in {seconds} s", asks());
}

// Breaks (bug): the popover's frame holds a `Running` that the words map wrongly: here a background program reads as
// idle in the first frame ("in the background" has to reach the Restart popover).
#[gpui_kit::test]
fn a_background_program_is_a_row_in_the_background(cx: &mut TestAppContext) {
    let (_install_dir, install) = installed();
    install_version(&install, "0.3.1");
    write_script(&install.binary(), "exit 0");
    let (_guard, parent) = dir();
    let folder = parent.join("proj");
    std::fs::create_dir(&folder).unwrap();
    cx.executor().allow_parking();
    let window_setup = setup(&install, install.binary()).apply(cx);
    cx.update(|cx| {
        ::frame::test_support::init_with_probe(cx, None, LIST, &Choices::all_on(), crate::frame::test_facts(&[]))
    });
    plan_items(vec![ItemPlan::named("bash 1").running(Running::Background(Some("sleep".into())))]);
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
    app.add_items(1, cx);
    app.wait_for_pill("Restart to Update", cx);
    app.open_popover_when_answered(cx);
    let lines = app.popover(cx).unwrap();
    assert!(lines.iter().any(|line| line == "sleep is running in the background in bash 1."), "{lines:?}");
}

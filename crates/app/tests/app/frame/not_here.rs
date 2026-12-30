//! A part that is not built for this system: said at the launch and at a request for a terminal, with a report.

use ::frame::test_support::ShownNotice;
use contract::points::TerminalService;
use contract::{CannotRun, Component, Contributes, LaunchFacts, Point as _, Tone};
use gpui_kit::SharedString;
use gpui_kit::component::IconName;
use workbench::{TERMINAL_NOT_BUILT, not_here};
use workbench::shortcuts::System;

use super::*;

const TITLE: &str = "Terminal cannot run: its helper is missing.";

fn not_built(_: &dyn LaunchFacts) -> Result<(), CannotRun> {
    Err(CannotRun { reason: "its helper is missing".into(), fix: "Install it.".into(), not_on_this_system: true, said_at_start: true })
}

fn broken(_: &dyn LaunchFacts) -> Result<(), CannotRun> {
    Err(CannotRun { reason: "its helper is missing".into(), fix: "Install it.".into(), not_on_this_system: false, said_at_start: true })
}

const NOT_BUILT: Component = Component {
    id: "fixture-terminal",
    name: "Terminal",
    icon: IconName::FolderOpen,
    written_for: contract::VERSION,
    can_run: Some(not_built),
    keeps: None,
    requires: &[],
    replaces: None,
    contributes: &[Contributes { point: TerminalService::ID, what: "Terminal routes for a test fixture" }],
    start: |start| (super::test_kind::TKIND.start)(start),
};
const BROKEN: Component = Component { can_run: Some(broken), ..NOT_BUILT };

fn words() -> String {
    not_here(TERMINAL_NOT_BUILT, System::HERE, env!("CARGO_PKG_VERSION")).title
}

fn assert_said(app: &Fixture, cx: &mut TestAppContext) -> u64 {
    let shown = app.shown_notices(cx);
    let [ShownNotice { id, title, tone, actions }] = shown.as_slice() else { panic!("one notice, not {shown:?}") };
    assert_eq!(*title, format!("Cannot open a terminal or an agent: simple-ide has no terminals on {} yet.", System::HERE.name()));
    assert_eq!(*title, words());
    let detail = "The rest of simple-ide works without them. Please report it on GitHub, so that we know it is needed.";
    assert_eq!(cx.update(|cx| app.app.read(cx).notice_details()), [detail]);
    assert_eq!(*tone, Tone::Error);
    assert_eq!(actions, &["Report on GitHub"]);
    *id
}

fn ask(folder: &Path, line: Option<&str>, app: &Fixture, cx: &mut TestAppContext) {
    cx.update(|cx| contract::renames::open_terminal_in(folder.to_path_buf(), line.map(String::from), cx));
    cx.run_until_parked();
    app.frame(cx);
}

fn close(id: u64, app: &Fixture, cx: &mut TestAppContext) {
    cx.update(|cx| app.app.update(cx, |app, cx| app.dismiss_notice(id, cx)));
    cx.run_until_parked();
}

// Breaks (bug): silence at the launch, or the old words with no way to report.
#[gpui_kit::test]
fn a_part_not_built_here_is_said_at_the_launch_with_a_report(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, &[NOT_BUILT], Some(&folder));
    assert_said(&app, cx);
    assert!(!app.shows("kind-tkind", cx), "the part is not started");
}

// Breaks (bug): Windows is told at every launch that the host of its terminals cannot run.
#[gpui_kit::test]
fn a_part_not_built_here_that_serves_no_terminal_is_not_told(cx: &mut TestAppContext) {
    const QUIET: Component = Component { id: "fixture-host", contributes: &[], start: |_| {}, ..NOT_BUILT };
    let (_guard, folder) = dir();
    let app = open_list(cx, &[QUIET], Some(&folder));
    assert_eq!(app.shown_notices(cx), []);
}

// Breaks (bug): a part that really is broken is called "not built", or goes silent.
#[gpui_kit::test]
fn a_part_broken_for_another_reason_is_told_as_before(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, &[BROKEN], Some(&folder));
    let shown = app.shown_notices(cx);
    let [notice] = shown.as_slice() else { panic!("one notice, not {shown:?}") };
    assert_eq!((notice.title.as_str(), notice.tone), (TITLE, Tone::Error));
    assert!(notice.actions.is_empty());
    // A request adds nothing.
    ask(&folder, Some("agent"), &app, cx);
    assert_eq!(app.shown_notices(cx), shown);
    close(notice.id, &app, cx);
    ask(&folder, None, &app, cx);
    assert_eq!(app.shown_notices(cx), []);
}

// Breaks (bug): the click does nothing once the notice is closed; two notices for one cause.
#[gpui_kit::test]
fn a_request_for_a_terminal_says_it_again_once(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, &[NOT_BUILT], Some(&folder));
    let first = assert_said(&app, cx);
    ask(&folder, None, &app, cx);
    assert_eq!(assert_said(&app, cx), first);
    close(first, &app, cx);
    ask(&folder, None, &app, cx);
    let again = assert_said(&app, cx);
    close(again, &app, cx);
    // An agent's row asks with a line to type.
    ask(&folder, Some("agent"), &app, cx);
    assert_said(&app, cx);
}

// Breaks (bug): a page that opens by itself, or the wrong repository.
#[gpui_kit::test]
fn the_button_opens_the_new_issue_and_closes_the_notice(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open_list(cx, &[NOT_BUILT], Some(&folder));
    let id = assert_said(&app, cx);
    assert_eq!(cx.opened_url(), None);
    app.frame(cx);
    app.click(SharedString::from(format!("toast-action-{id}-Report on GitHub")), cx);
    let system = System::HERE.name();
    let body = format!("Feature: Terminal\nSystem: {system}\nsimple-ide: {}", env!("CARGO_PKG_VERSION"));
    let page = update::new_issue_page(&format!("[Terminal] Not built for {system}"), &body);
    assert_eq!(cx.opened_url(), Some(page));
    assert_eq!(app.shown_notices(cx), []);
}

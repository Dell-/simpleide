//! Terminals before or without their shells and their places: a kept layout and a dragged order.

use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};

use contract::{Component, Opening, TerminalInput, TerminalOpening, dispatch_pair};

use super::layout_keep::ALL;
use super::layout_keep_labels::{kept_text, open_in, open_shell};
use super::tab_drag::Half;
use super::*;

const FILES_TERMINALS_AND_A_KIND: &[Component] =
    &[terminal_component::COMPONENT, editor_component::COMPONENT, RKIND];

// Breaks: a tree that waits for a shell, so the files and the other kinds of a kept layout come with the last shell.
#[gpui_kit::test]
fn a_kept_layout_stands_while_its_terminal_waits_for_its_shell(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (tempfile::tempdir().unwrap(), dir());
    std::fs::write(folder.join("a.txt"), "A").unwrap();
    let first = open_in(cx, FILES_TERMINALS_AND_A_KIND, state.path(), &folder);
    first.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    first.wait_until("the file's tab", cx, |app, cx| app.all_tabs(cx).len() == 2);
    first.add("rkind", cx);
    let (tabs, rects) = (first.tabs_by_panel(cx), first.rects(cx));

    let (release, held) = channel::<()>();
    let held = Mutex::new(held);
    cx.update(|cx| {
        terminal_component::test_support::before_start(cx, move |_| {
            let _ = held.lock().unwrap().recv();
        });
    });
    let second = open_in(cx, FILES_TERMINALS_AND_A_KIND, state.path(), &folder);
    second.wait_until("the kept tabs", cx, |app, cx| {
        cx.executor().advance_clock(Duration::from_millis(100));
        app.all_tabs(cx).len() == 3
    });
    assert_eq!((second.tabs_by_panel(cx), second.rects(cx)), (tabs, rects));
    assert_eq!(cx.update(|cx| terminal_component::test_support::starting(second.app.read(cx).parts(), cx)), 1);
    drop(release);
}

// Breaks: a right that outlives the launch.
#[gpui_kit::test]
fn a_kept_terminal_an_agent_opened_comes_back_as_the_users(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (tempfile::tempdir().unwrap(), dir());
    let first = open_in(cx, ALL, state.path(), &folder);
    let terminals = first.ports(cx).terminals;
    let (_issuer, permit) = dispatch_pair();
    let input = TerminalInput::Typed("true".into());
    let opening = TerminalOpening { folder: folder.clone(), input, by: Some("codex".into()) };
    cx.update(|cx| terminals.open(opening, permit, cx)).unwrap();
    first.settle_layout(cx);
    first.wait_for_shells(cx);

    let second = open_in(cx, ALL, state.path(), &folder);
    let terminals = second.ports(cx).terminals;
    let rows = cx.update(|cx| terminals.list(cx).unwrap());
    let opened: Vec<_> = rows.iter().map(|row| (row.label.as_str(), row.opened_by.as_deref())).collect();
    assert_eq!(opened, [("sh 1", None), ("sh 2", None)]);
    let panel = second.panels(cx)[0].id;
    assert!(second.strip(panel, cx).tabs.iter().all(|tab| tab.tooltip.1.is_none()), "no mark");
}

/// Named as the shell that made the kept tabs, so they come back under their own names.
const MISSING_SH: &str = "/no/such/sh";
const SH_NOT_FOUND: &str = "Cannot start the shell /no/such/sh: no such file.";
const FISH: &str = "/no/such/fish";
const NOT_FOUND: &str = "Cannot start the shell /no/such/fish: no such file.";

// Breaks: a notice per tab; a button that starts one of the failed tabs or restarts a working one; a kept terminal that
// is dropped from the kept file or stays dead after the next launch.
#[gpui_kit::test]
fn kept_terminals_that_cannot_start_stay_and_try_again_starts_them(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (tempfile::tempdir().unwrap(), dir());
    let first = open_in(cx, ALL, state.path(), &folder);
    first.click("new-terminal", cx);
    first.click("new-terminal", cx);
    first.settle_layout(cx);

    let second = open_shell(cx, ALL, state.path(), MISSING_SH, &folder);
    assert_eq!(second.tabs(cx), ["sh 1", "sh 2", "sh 3"]);
    assert_eq!(second.notices(cx), [SH_NOT_FOUND]);
    second.close_tab("sh 2", cx);
    second.settle_layout(cx);
    assert_eq!(second.notices(cx), [SH_NOT_FOUND]);
    assert!(!kept_text(state.path()).contains("sh 2"), "the kept file is written as usual");

    second.change_shell("/bin/sh", cx);
    second.click("new-terminal", cx);
    second.run("echo working", cx);
    second.wait_for_line("working", cx);
    second.try_again(SH_NOT_FOUND, cx);
    second.wait_for_shells(cx);
    assert!(second.notices(cx).is_empty());
    assert_eq!(second.active_tab(cx).as_deref(), Some("sh 2"), "no tab is brought to the front");
    assert!(second.terminal_text(cx).contains("working"), "a working shell is not ended");
    for tab in ["sh 1", "sh 3"] {
        second.select_tab(tab, cx);
        assert!(cx.update(|cx| second.shell(cx)).is_some(), "{tab}");
    }
    second.settle_layout(cx);

    let third = open_in(cx, ALL, state.path(), &folder);
    for tab in third.tabs(cx) {
        third.select_tab(&tab, cx);
        assert!(cx.update(|cx| third.shell(cx)).is_some(), "{tab}");
    }
}

// Breaks: an order that needs what an item does not know, or that changes from press to press.
#[gpui_kit::test]
fn try_again_starts_the_tabs_in_the_order_they_were_made(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (a, b) = (folder.join("a"), folder.join("b"));
    std::fs::create_dir(&a).unwrap();
    std::fs::create_dir(&b).unwrap();
    let asked: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
    let record = asked.clone();
    cx.update(|cx| {
        terminal_component::test_support::before_start(cx, move |folder| record.lock().unwrap().push(folder.into()));
    });
    let app = open_with(cx, Some(&folder), FISH, None);
    let started = |app: &Fixture, count: usize, cx: &mut TestAppContext| {
        app.wait_until("the starts", cx, |app, cx| {
            let waiting = cx.update(|cx| terminal_component::test_support::starting(app.app.read(cx).parts(), cx));
            asked.lock().unwrap().len() == count && waiting == 0
        });
    };
    for (count, sub) in [(2, &a), (3, &b)] {
        let terminals = app.ports(cx).terminals;
        let (_issuer, permit) = dispatch_pair();
        let input = TerminalInput::Typed("true".into());
        let opening = TerminalOpening { folder: sub.clone(), input, by: Some("codex".into()) };
        cx.update(|cx| terminals.open(opening, permit, cx)).unwrap();
        started(&app, count, cx);
    }

    let to = app.over("fish 1", Half::Left, cx);
    app.drag_hold("fish 3", to, cx);
    app.drag_release(to, cx);
    app.slides_end(cx);
    assert_eq!(app.tabs(cx), ["fish 3", "fish 1", "fish 2"]);
    let panel = app.panels(cx)[0].id;
    app.split(panel, cx);
    started(&app, 4, cx);
    // The first tab fails once more, after the others.
    app.select_tab("fish 1", cx);
    app.frame(cx);
    app.click_in(panel, "restart-terminal", cx);
    started(&app, 5, cx);

    asked.lock().unwrap().clear();
    app.change_shell("/bin/sh", cx);
    app.try_again(NOT_FOUND, cx);
    started(&app, 4, cx);
    assert_eq!(*asked.lock().unwrap(), [folder.clone(), a, b, folder]);
}

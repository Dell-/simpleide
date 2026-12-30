//! The Restart popover when the build it starts keeps the terminals, or says why they end. The items are the test
//! kind's. Unix only (real install folder).
#![cfg(unix)]

use contract::Saved;

use super::restart_worse::{REASON, install_keeping, keeping, program};
use super::*;
use crate::frame::ItemPlan;

const KEPT: &str = "Your terminals keep running; their panels and tabs come back.";

/// The popover's lines under its title and facts.
fn block(app: &Fixture, cx: &mut TestAppContext) -> Vec<String> {
    app.popover(cx).unwrap().split_off(2)
}

// Breaks (bug): a popover that names programs which stay, or a Restart that needs a second key though nothing ends.
#[gpui_kit::test]
fn kept_programs_are_one_line_and_restart_has_the_focus(cx: &mut TestAppContext) {
    let (_install_dir, _install, _guard, app) = keeping(cx, 1, vec![program("t1", "vim")]);
    assert_eq!(block(&app, cx), [KEPT]);
    assert!(!app.popover_warning(cx));
    assert_eq!(app.popover_focus(cx).as_deref(), Some("Restart"));
}

// Breaks (bug): programs end with no reason given, or Enter straight after the click ends them.
#[gpui_kit::test]
fn a_kinds_sentence_is_a_warning_over_the_rows_and_cancel_has_the_focus(cx: &mut TestAppContext) {
    let (_install_dir, _install, _guard, app) = keeping(cx, 2, vec![program("t1", "vim")]);
    let lines = block(&app, cx);
    assert_eq!(lines[..2], [REASON, "vim is running in t1."], "{lines:?}");
    assert!(app.popover_warning(cx));
    assert_eq!(app.popover_focus(cx).as_deref(), Some("Cancel"));
}

// Breaks (bug, data loss): the unsaved files' row lost beside the kept line, or an Enter that drops the edit.
#[gpui_kit::test]
fn unsaved_files_beside_kept_programs_focus_save_and_restart(cx: &mut TestAppContext) {
    let unsaved = program("t1", "vim").unsaved(Saved::Done);
    let (_install_dir, _install, _guard, app) = keeping(cx, 1, vec![unsaved]);
    assert_eq!(block(&app, cx), ["Unsaved changes in t1.", KEPT]);
    let buttons = ["Save and Restart", "Restart Without Saving", "Cancel"].map(|label| (label.to_string(), true));
    assert_eq!(app.popover_buttons(cx), buttons);
    assert_eq!(app.popover_focus(cx).as_deref(), Some("Save and Restart"));
}

// Breaks (bug): the programs stop being kept while the popover is open and Enter, still on Restart, ends them.
#[gpui_kit::test]
fn the_focus_leaves_restart_when_the_programs_are_kept_no_more(cx: &mut TestAppContext) {
    let (_install_dir, install, _guard, app) = keeping(cx, 1, vec![program("t1", "vim"), ItemPlan::named("t2")]);
    assert_eq!(app.popover_focus(cx).as_deref(), Some("Restart"));
    install_keeping(&install, 2);
    app.wait_within(Duration::from_secs(4), "the reason", cx, |app, cx| {
        app.popover(cx).unwrap().iter().any(|line| line == REASON)
    });
    app.frame(cx);
    assert_eq!(app.popover_focus(cx).as_deref(), Some("Cancel"));
}

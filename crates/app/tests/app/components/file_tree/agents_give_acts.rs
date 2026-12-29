//! What the page "Agents" does with acts that meet: an answer that comes late, a search, another window, a failure.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;

use gpui_kit::{Keystroke, ScrollDelta, ScrollEvent, VisualTestContext, point, px, size};

use super::agents::Side;
use super::agents_give::{HEADER, given_side, marking, page, paths_file, row};
use super::*;

const UNSEEN: &str = "This path has a character that cannot be typed in a terminal.";

/// Acts without the executor: the check and the write of an earlier act have not run yet.
impl Fixture {
    fn held_key(&self, key: &'static str, cx: &mut TestAppContext) {
        let key = Keystroke::parse(key).unwrap();
        cx.update_window(self.window.into(), |_, window, cx| window.dispatch_keystroke(key, cx)).unwrap();
        self.frame(cx);
    }

    fn held_input(&self, text: &str, cx: &mut TestAppContext) {
        cx.update_window(self.window.into(), |_, window, cx| window.input(text, cx)).unwrap();
        self.frame(cx);
    }

    fn held_click(&self, agent: &str, part: &'static str, cx: &mut TestAppContext) {
        cx.update_window(self.window.into(), |_, window, cx| window.within(row(agent)).click(part, cx)).unwrap();
        self.frame(cx);
    }

    /// A click on a part of the window that is in no row.
    fn held_click_in_window(&self, part: &'static str, cx: &mut TestAppContext) {
        cx.update_window(self.window.into(), |_, window, cx| window.click(part, cx)).unwrap();
        self.frame(cx);
    }

    fn answer(&self, cx: &mut TestAppContext) {
        cx.run_until_parked();
        self.frame(cx);
    }

    fn press_undo(&self, cx: &mut TestAppContext) {
        self.click("settings-undo", cx);
        self.answer(cx);
    }

    fn offers_undo(&self, cx: &mut TestAppContext) -> bool {
        self.page_bounds("settings-undo", cx).is_some()
    }

    /// The window is left and come back to, so the page looks again.
    fn look_again(&self, cx: &mut TestAppContext) {
        cx.update_window(self.window.into(), |_, window, _| window.activate_window()).unwrap();
        VisualTestContext::from_window(self.window.into(), cx).deactivate_window();
        cx.update_window(self.window.into(), |_, window, _| window.activate_window()).unwrap();
        self.answer(cx);
    }
}

fn file(side: &Side) -> String {
    std::fs::read_to_string(paths_file(side)).unwrap()
}

fn write_file(home: &Path, lines: &str) {
    std::fs::create_dir_all(home.join(".simple-ide")).unwrap();
    std::fs::write(home.join(".simple-ide/agent-paths"), format!("{HEADER}{lines}")).unwrap();
}

fn tools(home: &Path) {
    marking(&home.join("wrap"), "tool", "given");
    marking(&home.join("wrap"), "tool2", "given");
    marking(&home.join("wrap"), "tool3", "given");
}

/// No write can take the file's lock.
fn shut(side: &Side) {
    let lock = side.home.join(".simple-ide/agent-paths.lock");
    let _ = std::fs::remove_file(&lock);
    std::os::unix::fs::symlink("nowhere", lock).unwrap();
}

fn unshut(side: &Side) {
    std::fs::remove_file(side.home.join(".simple-ide/agent-paths.lock")).unwrap();
}

// Breaks (bug): the error of one text stands under another; what was typed during a check is thrown away.
#[gpui_kit::test(iterations = 20)]
fn an_answer_is_for_the_text_it_was_asked_for(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], tools);
    let app = &side.app;
    page(&side, cx);
    app.open_row_of("codex", cx);

    app.type_in_field("~/wrap/missing", cx);
    app.held_key("enter", cx);
    app.held_input("x", cx);
    app.answer(cx);
    assert_eq!(app.part("codex", "agents-error", cx), None);
    assert!(!paths_file(&side).exists());

    app.refill_field("~/wrap/tool", cx);
    app.held_key("enter", cx);
    app.held_input("2", cx);
    app.answer(cx);
    assert!(app.is_open("codex", cx), "what was typed meanwhile is kept");
    assert_eq!(app.field_text(cx), "~/wrap/tool2");
    assert_eq!(app.bottom(cx)[0], "“Codex” is now ~/wrap/tool.");

    app.refill_field("~/wrap/tool2", cx);
    app.held_key("enter", cx);
    app.held_key("ctrl-a", cx);
    app.held_input("~/wrap/tool3", cx);
    app.held_key("enter", cx);
    app.answer(cx);
    assert_eq!(file(&side), format!("{HEADER}codex = ~/wrap/tool3\n"));
    assert!(!app.is_open("codex", cx));
}

// Breaks (bug): the answer to a cancelled save closes the row that was opened again, or puts its error there.
#[gpui_kit::test]
fn an_answer_to_a_cancelled_row_leaves_the_reopened_one(cx: &mut TestAppContext) {
    for typed in ["~/wrap/missing", "~/wrap/tool"] {
        let side = Side::open(cx, &[], tools);
        let app = &side.app;
        page(&side, cx);
        app.open_row_of("codex", cx);
        app.type_in_field(typed, cx);
        app.held_key("enter", cx);
        app.held_click("codex", "agents-cancel", cx);
        app.held_click("codex", "agents-name", cx);
        app.answer(cx);
        assert!(app.is_open("codex", cx), "{typed}");
        assert_eq!(app.part("codex", "agents-error", cx), None, "{typed}");
    }
}

// Breaks (bug): the second click replaces the Undo with one of nothing, and the user's path is lost.
#[gpui_kit::test]
fn a_second_reset_before_the_first_answer_keeps_the_undo(cx: &mut TestAppContext) {
    let side = given_side(cx);
    let app = &side.app;
    page(&side, cx);
    app.held_click("codex", "agents-reset", cx);
    app.held_click("codex", "agents-reset", cx);
    app.answer(cx);
    app.press_undo(cx);
    let restored = std::fs::read(paths_file(&side)).unwrap();
    let line = b"codex = ~/wrap/codex\n";
    assert!(restored.windows(line.len()).any(|part| part == line), "{}", String::from_utf8_lossy(&restored));
}

// Breaks (bug): two writes side by side, and the lock decides whether the path or the reset stays.
#[gpui_kit::test(iterations = 20)]
fn a_reset_during_a_save_comes_after_it(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |home| {
        tools(home);
        write_file(home, "codex = ~/wrap/tool\n");
    });
    let app = &side.app;
    page(&side, cx);
    app.open_row_of("codex", cx);
    app.refill_field("~/wrap/tool2", cx);
    app.held_key("enter", cx);
    app.held_click("codex", "agents-reset-default", cx);
    app.answer(cx);
    assert_eq!(file(&side), HEADER);
    app.press_undo(cx);
    assert_eq!(file(&side), format!("{HEADER}codex = ~/wrap/tool2\n"));
}

// Breaks (bug): the refusal of the older Undo takes away the newer act's Undo, and the last path is lost.
#[gpui_kit::test]
fn an_older_undos_refusal_leaves_the_newer_acts_sentence_and_undo(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |home| {
        tools(home);
        write_file(home, "codex = ~/wrap/tool\n");
    });
    let app = &side.app;
    page(&side, cx);
    app.save_in_row("codex", "~/wrap/tool2", cx);
    app.answer(cx);
    app.held_click("codex", "agents-reset", cx);
    app.held_click_in_window("settings-undo", cx);
    app.answer(cx);
    assert_eq!(app.bottom(cx)[0], "“Codex” is not found now.");
    app.press_undo(cx);
    assert_eq!(file(&side), format!("{HEADER}codex = ~/wrap/tool2\n"));
}

// Breaks (bug): the failure of the older Undo stands in place of what the newer act said.
#[gpui_kit::test]
fn an_older_undos_failure_leaves_the_newer_acts_sentence(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], tools);
    let app = &side.app;
    page(&side, cx);
    app.save_in_row("codex", "~/wrap/tool", cx);
    app.answer(cx);
    app.open_row_of("codex", cx);
    app.refill_field("~/wrap/missing", cx);
    app.held_key("enter", cx);
    app.held_click("codex", "agents-cancel", cx);
    shut(&side);
    app.held_click_in_window("settings-undo", cx);
    app.answer(cx);
    assert_eq!(app.bottom(cx)[0], "“Codex”: There is no file here.");
    unshut(&side);
    app.press_undo(cx);
    assert_eq!(file(&side), HEADER, "what the failed Undo would have taken back still can be");
}

// Breaks (bug): "undone" of the older Undo stands in place of the newer act's sentence, and its Undo is lost.
#[gpui_kit::test]
fn an_older_undo_that_worked_leaves_the_newer_acts_sentence_and_undo(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |home| {
        tools(home);
        write_file(home, "amp = ~/wrap/tool\n");
    });
    let app = &side.app;
    page(&side, cx);
    app.save_in_row("codex", "~/wrap/tool2", cx);
    app.answer(cx);
    app.held_click("amp", "agents-reset", cx);
    app.held_click_in_window("settings-undo", cx);
    app.answer(cx);
    assert_eq!(app.bottom(cx)[0], "“Amp” is not found now.");
    assert_eq!(file(&side), HEADER, "both ran");
    app.press_undo(cx);
    assert_eq!(file(&side), format!("{HEADER}amp = ~/wrap/tool\n"));
}

// Breaks (bug): a sentence with no agent in it, about a row that is no longer open.
#[gpui_kit::test]
fn a_refused_save_of_a_closed_row_names_the_agent(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |_| {});
    let app = &side.app;
    page(&side, cx);
    app.open_row_of("codex", cx);
    app.type_in_field("~/wrap/missing", cx);
    app.held_key("enter", cx);
    app.held_click("codex", "agents-cancel", cx);
    app.answer(cx);
    assert_eq!(app.bottom(cx), ["“Codex”: There is no file here."]);
}

// Breaks (bug): the save's answer takes the focus from the search, and what is typed there is lost.
#[gpui_kit::test]
fn a_saves_answer_leaves_the_focus_in_the_search(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], tools);
    let app = &side.app;
    page(&side, cx);
    app.open_row_of("codex", cx);
    app.type_in_field("~/wrap/tool", cx);
    app.held_key("enter", cx);
    app.held_click_in_window("settings-search", cx);
    app.answer(cx);
    assert!(!app.is_open("codex", cx), "saved, so closed");
    app.held_input("amp", cx);
    app.answer(cx);
    assert_eq!(app.rows_drawn(cx), ["amp"]);
}

// Breaks (bug): a row that is open and not seen takes Escape and the focus from the search.
#[gpui_kit::test]
fn a_search_that_hides_the_open_row_closes_it(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |_| {});
    let app = &side.app;
    page(&side, cx);
    app.open_row_of("codex", cx);
    app.search_agents("amp", cx);
    assert_eq!(app.rows_drawn(cx), ["amp"]);
    app.tap_key("escape", cx);
    assert_eq!(app.rows_drawn(cx).len(), 9, "Escape cleared the search");
    assert!(!app.is_open("codex", cx));
}

// Breaks (bug): the field vanishes while the user types, because a look changed the path the search matched.
#[gpui_kit::test]
fn a_look_that_changes_the_searched_path_keeps_the_open_row(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |home| marking(&home.join(".local/bin"), "codex", "found"));
    let app = &side.app;
    page(&side, cx);
    app.search_agents(".local", cx);
    app.open_row_of("codex", cx);
    app.type_in_field("~/half", cx);
    std::fs::remove_file(side.home.join(".local/bin/codex")).unwrap();
    app.look_again(cx);
    assert!(app.is_open("codex", cx));
    assert_eq!(app.part("codex", "agents-field", cx).as_deref(), Some("The whole path of codex"));
    app.type_in_field("-typed", cx);
    assert_eq!(app.field_text(cx), "~/half-typed");
}

// Breaks (bug): the field shows another path than the file has, and Enter tries that one.
#[gpui_kit::test]
fn a_stored_path_that_cannot_be_typed_leaves_the_field_empty_and_save_off(cx: &mut TestAppContext) {
    let lines = "codex = ~/a\\nb\namp = ~/x\u{202e}y\nopencode = ~/a\tb\n";
    let side = Side::open(cx, &[], |home| write_file(home, lines));
    let app = &side.app;
    page(&side, cx);
    for agent in ["codex", "opencode", "amp"] {
        app.open_row_of(agent, cx);
        assert!(app.off(agent, "agents-save", cx), "{agent}");
        app.tap_key("enter", cx);
        app.answer(cx);
        app.type_in_field("z", cx);
        assert_eq!(app.field_text(cx), "z", "{agent}");
        app.tap_key("escape", cx);
    }
    assert_eq!(file(&side), format!("{HEADER}{lines}"));
}

// Breaks (bug): Enter in a field nobody typed in takes away the path another window gave.
#[gpui_kit::test]
fn a_path_given_by_another_window_is_not_reset_by_an_untouched_field(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], tools);
    let app = &side.app;
    page(&side, cx);
    app.open_row_of("codex", cx);
    write_file(&side.home, "codex = ~/wrap/tool\n");
    app.look_again(cx);
    assert!(app.part("codex", "agents-changed", cx).is_some(), "the look saw it");
    assert!(app.off("codex", "agents-save", cx));
    app.tap_key("enter", cx);
    app.answer(cx);
    assert_eq!(file(&side), format!("{HEADER}codex = ~/wrap/tool\n"));
}

// Breaks (bug): "There is no file here." for a file the user has just chosen.
#[gpui_kit::test]
fn a_chosen_file_with_a_name_that_cannot_be_typed_is_said_so(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |_| {});
    let app = &side.app;
    page(&side, cx);
    app.open_row_of("codex", cx);
    app.type_in_field("~/half", cx);
    for name in [&b"caf\xff"[..], b"a\nb"] {
        app.click_part("codex", "agents-browse", cx);
        app.choose(&side.home.join(OsStr::from_bytes(name)), cx);
        app.frame(cx);
        assert_eq!(app.part("codex", "agents-error", cx).as_deref(), Some(UNSEEN), "{name:?}");
        assert_eq!(app.field_text(cx), "~/half");
    }
    assert!(!paths_file(&side).exists());
}

// Breaks (bug): a lock that is busy once, and the earlier path cannot come back.
#[gpui_kit::test]
fn a_write_that_fails_keeps_the_undo(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], tools);
    let app = &side.app;
    let saved = format!("{HEADER}codex = ~/wrap/tool\n");
    page(&side, cx);

    app.save_in_row("codex", "~/wrap/tool", cx);
    app.answer(cx);
    shut(&side);
    app.press_undo(cx);
    assert!(app.bottom(cx)[0].starts_with("Cannot save "), "{:?}", app.bottom(cx));
    assert!(app.offers_undo(cx), "after a failed Undo");

    // The arrow's reset fails too.
    app.click_part("codex", "agents-reset", cx);
    assert!(app.bottom(cx)[0].starts_with("Cannot save "), "{:?}", app.bottom(cx));
    assert!(app.offers_undo(cx), "after a failed reset");
    assert_eq!(file(&side), saved);

    unshut(&side);
    app.press_undo(cx);
    assert_eq!(file(&side), HEADER);
}

// Breaks (bug): Undo takes away a path that was given after the act it undoes.
#[gpui_kit::test]
fn undo_does_nothing_over_a_newer_change(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], tools);
    let app = &side.app;
    page(&side, cx);
    app.save_in_row("codex", "~/wrap/tool", cx);
    app.answer(cx);
    write_file(&side.home, "codex = ~/wrap/tool2\n");
    app.press_undo(cx);
    assert_eq!(file(&side), format!("{HEADER}codex = ~/wrap/tool2\n"));
    assert_eq!(app.bottom(cx), ["“Codex” has changed since then, so nothing is undone."]);
    assert!(!app.offers_undo(cx));
    assert_eq!(app.says("codex", cx).0, "~/wrap/tool2");
}

// Breaks (bug): a given path opens with the caret before it, so typing goes to its start.
#[gpui_kit::test]
fn a_given_path_opens_with_the_caret_at_its_end(cx: &mut TestAppContext) {
    let side = given_side(cx);
    let app = &side.app;
    page(&side, cx);
    app.open_row_of("codex", cx);
    app.type_in_field("x", cx);
    assert_eq!(app.field_text(cx), "~/wrap/codexx");
}

// Breaks (bug): the outline of the keyboard's row touches the agent's name.
#[gpui_kit::test]
fn the_outline_of_a_row_stands_off_its_text(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |_| {});
    let app = &side.app;
    page(&side, cx);
    app.open_row_of("codex", cx);
    app.tap_key("escape", cx);
    let name = app.row_part("codex", "agents-name", cx).1;
    let outline = cx
        .update_window(app.window.into(), |_, window, _| window.within(row("codex")).find("agents-row-focus").bounds())
        .unwrap();
    assert!(name.left() - outline.left() >= px(4.), "{:?} {:?}", outline.left(), name.left());
}

// Breaks (bug): with a search on, the keyboard goes to the row that took its row's place.
#[gpui_kit::test]
fn a_search_leaves_the_keyboard_on_its_agent(cx: &mut TestAppContext) {
    let side = Side::open_sized(cx, size(px(640.), px(400.)), &[], |_| {});
    let app = &side.app;
    page(&side, cx);
    app.search_agents("code", cx);
    app.open_row_of("opencode", cx);
    app.tap_key("escape", cx);
    app.click("settings-search", cx);
    for key in ["ctrl-a", "backspace", "tab", "tab"] {
        app.tap_key(key, cx);
    }
    assert_eq!(app.rows_drawn(cx).len(), 9, "the search is cleared");
    assert_eq!(app.focused_row(cx), Some("opencode"));
}

// Breaks (bug): the error of a row that was scrolled away comes where nobody sees it.
#[gpui_kit::test]
fn an_error_brings_its_row_into_sight(cx: &mut TestAppContext) {
    let side = Side::open_sized(cx, size(px(640.), px(400.)), &[], |_| {});
    let app = &side.app;
    page(&side, cx);
    app.open_row_of("codex", cx);
    app.type_in_field("relative", cx);
    let view = app.page_bounds("agents-rows", cx).expect("the rows");
    let wheel = ScrollEvent {
        position: view.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-2000.))),
        ..Default::default()
    };
    VisualTestContext::from_window(app.window.into(), cx).simulate_event(wheel);
    app.answer(cx);
    let field = app.in_agent_row("codex", cx, |window, row, _| window.within(row).find("agents-field").bounds());
    assert!(field.top() < view.top(), "the wheel took the field away");
    app.tap_key("enter", cx);
    app.answer(cx);
    for part in ["agents-field", "agents-error"] {
        let at = app.in_agent_row("codex", cx, |window, row, _| window.within(row).find(part).bounds());
        assert!(at.top() >= view.top() && at.bottom() <= view.bottom(), "{part}");
    }
}

// Breaks (bug): a link at the file, and the app writes where it points.
#[gpui_kit::test]
fn a_link_at_the_file_is_replaced_and_its_target_left(cx: &mut TestAppContext) {
    let target = format!("{HEADER}amp = ~/a\n");
    let side = Side::open(cx, &[], |home| {
        tools(home);
        std::fs::create_dir(home.join(".simple-ide")).unwrap();
        std::fs::write(home.join("elsewhere"), &target).unwrap();
        std::os::unix::fs::symlink(home.join("elsewhere"), home.join(".simple-ide/agent-paths")).unwrap();
    });
    let app = &side.app;
    page(&side, cx);
    app.save_in_row("codex", "~/wrap/tool", cx);
    app.answer(cx);
    assert!(!paths_file(&side).symlink_metadata().unwrap().is_symlink());
    assert!(file(&side).contains("codex = ~/wrap/tool\n"));
    assert_eq!(std::fs::read_to_string(side.home.join("elsewhere")).unwrap(), target);
}

//! Giving a path on the page "Agents". Stand-ins and homes as in `agents`.

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use file_tree_component::test_support::{known, shown_places};
use gpui_kit::{ClipboardItem, ElementId, ScrollDelta, ScrollEvent, SharedString, VisualTestContext, point, px, rgb, size};
use ::terminal::lookup::{Env, System, search, usual};

use super::agents::{Side, stand_in};
use super::agents_page::said;
use super::*;

pub(super) const HEADER: &str = "# simple-ide: agent paths\nformat = 1\n";

pub(super) fn row(agent: &str) -> ElementId {
    SharedString::from(format!("agents-row-{agent}")).into()
}

pub(super) fn marking(folder: &Path, name: &str, mark: &str) {
    stand_in(folder, name, &format!("touch {mark}"));
}

pub(super) fn paths_file(side: &Side) -> PathBuf {
    side.home.join(".simple-ide/agent-paths")
}

/// The page "Agents" after the shell's answer.
pub(super) fn page(side: &Side, cx: &mut TestAppContext) {
    side.app.wait_for_shell("NoAnswer", cx);
    side.app.open_agents_page(cx);
    cx.run_until_parked();
    side.app.frame(cx);
}

impl Fixture {
    pub(super) fn in_agent_row<R>(&self, agent: &str, cx: &mut TestAppContext, act: impl FnOnce(&mut gpui_kit::Window, ElementId, &mut gpui_kit::App) -> R) -> R {
        cx.update_window(self.window.into(), |_, window, cx| act(window, row(agent), cx)).unwrap()
    }

    pub(super) fn part(&self, agent: &str, part: &'static str, cx: &mut TestAppContext) -> Option<String> {
        self.in_agent_row(agent, cx, |window, row, _| {
            window.within(row).try_find(part).map(|found| found.label().unwrap_or_default().to_owned())
        })
    }

    pub(super) fn is_open(&self, agent: &str, cx: &mut TestAppContext) -> bool {
        self.part(agent, "agents-field", cx).is_some()
    }

    pub(super) fn click_part(&self, agent: &str, part: &'static str, cx: &mut TestAppContext) {
        self.in_agent_row(agent, cx, |window, row, cx| window.within(row).click(part, cx));
        cx.run_until_parked();
        self.frame(cx);
    }

    pub(super) fn tap_key(&self, key: &'static str, cx: &mut TestAppContext) {
        self.tap(key, cx);
        self.frame(cx);
    }

    pub(super) fn type_in_field(&self, text: &str, cx: &mut TestAppContext) {
        cx.update_window(self.window.into(), |_, window, cx| window.input(text, cx)).unwrap();
        cx.run_until_parked();
        self.frame(cx);
    }

    /// Replaces all of the focused field; empty `text` leaves it empty.
    pub(super) fn refill_field(&self, text: &str, cx: &mut TestAppContext) {
        self.tap_key("ctrl-a", cx);
        if text.is_empty() {
            self.tap_key("backspace", cx);
        } else {
            self.type_in_field(text, cx);
        }
    }

    /// All the text of the focused field.
    pub(super) fn field_text(&self, cx: &mut TestAppContext) -> String {
        cx.write_to_clipboard(ClipboardItem::new_string("no field has the focus".into()));
        self.tap_key("ctrl-a", cx);
        self.tap_key("ctrl-c", cx);
        cx.read_from_clipboard().and_then(|item| item.text()).expect("a text")
    }

    pub(super) fn open_row_of(&self, agent: &str, cx: &mut TestAppContext) {
        self.click_part(agent, "agents-name", cx);
        assert!(self.is_open(agent, cx), "{agent} opens");
    }

    pub(super) fn save_in_row(&self, agent: &str, text: &str, cx: &mut TestAppContext) {
        self.open_row_of(agent, cx);
        self.refill_field(text, cx);
        self.tap_key("enter", cx);
    }

    pub(super) fn off(&self, agent: &str, part: &'static str, cx: &mut TestAppContext) -> bool {
        self.in_agent_row(agent, cx, |window, row, _| window.within(row).find(part).disabled() == Some(true))
    }

    /// The text of the tooltip that the pointer brings over `part`.
    fn why_off(&self, agent: &str, part: &'static str, cx: &mut TestAppContext) -> Option<String> {
        let place = self.in_agent_row(agent, cx, |window, row, _| window.within(row).find(part).bounds());
        let mut visual = VisualTestContext::from_window(self.window.into(), cx);
        visual.simulate_mouse_move(point(px(1.), px(1.)), None, Default::default());
        visual.simulate_mouse_move(place.center(), None, Default::default());
        cx.executor().advance_clock(std::time::Duration::from_millis(700));
        self.frame(cx);
        self.label_of("agents-off", cx)
    }

    /// The button of the open row that has the keyboard's outline.
    fn outlined_button(&self, agent: &str, cx: &mut TestAppContext) -> Option<&'static str> {
        self.in_agent_row(agent, cx, |window, row, _| {
            let outline = window.within(row.clone()).try_find("page-button-focus")?.bounds();
            ["agents-browse", "agents-save", "agents-cancel", "agents-reset-default"]
                .into_iter()
                .find(|part| outline.contains(&window.within(row.clone()).find(*part).bounds().center()))
        })
    }

    fn wait_row_closed(&self, agent: &str, cx: &mut TestAppContext) {
        self.wait_until("the row closed", cx, |app, cx| {
            app.frame(cx);
            !app.is_open(agent, cx)
        });
    }

    fn wait_bottom(&self, expected: &str, cx: &mut TestAppContext) {
        self.wait_until("the bottom line", cx, |app, cx| {
            app.frame(cx);
            app.bottom(cx) == [expected]
        });
    }

    pub(super) fn error_of(&self, agent: &str, cx: &mut TestAppContext) -> String {
        self.wait_until("the error", cx, |app, cx| {
            app.frame(cx);
            app.part(agent, "agents-error", cx).is_some()
        });
        self.part(agent, "agents-error", cx).unwrap()
    }
}

// Breaks (bug): a row that only the mouse opens; two open rows; Escape closes Settings over a half-typed path.
#[gpui_kit::test]
fn a_row_opens_in_place_by_the_pointer_and_by_the_keys(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |home| marking(&home.join(".local/bin"), "codex", "found"));
    let app = &side.app;
    page(&side, cx);

    assert!(app.part("codex", "agents-pencil", cx).is_none());
    app.hover(row("codex"), cx);
    app.frame(cx);
    assert!(app.part("codex", "agents-pencil", cx).is_some());
    assert!(app.part("amp", "agents-pencil", cx).is_none());

    app.click_part("codex", "agents-box", cx);
    assert!(app.is_open("codex", cx));
    assert_eq!(app.part("codex", "agents-field", cx).as_deref(), Some("Found: ~/.local/bin/codex"));
    app.type_in_field("x", cx);
    assert_eq!(app.field_text(cx), "x", "the field had the focus and was empty");

    // A row above: the open one pushes those below it out of the window.
    app.open_row_of("claude-code", cx);
    assert!(!app.is_open("codex", cx), "one open row");
    assert_eq!(app.part("claude-code", "agents-field", cx).as_deref(), Some("The whole path of claude"));

    app.click_part("claude-code", "agents-cancel", cx);
    assert!(!app.is_open("claude-code", cx));

    for key in ["enter", "space"] {
        // The rows have the focus again, on the row that was open.
        app.tap_key(key, cx);
        assert!(app.is_open("claude-code", cx), "{key}");
        app.type_in_field("x", cx);
        assert_eq!(app.field_text(cx), "x", "{key}");
        app.tap_key("escape", cx);
        assert!(!app.is_open("claude-code", cx), "{key}");
    }

    app.search_agents("codex", cx);
    app.open_row_of("codex", cx);
    app.tap_key("escape", cx);
    assert!(!app.is_open("codex", cx));
    assert_eq!(app.rows_drawn(cx), ["codex"]);
    app.tap_key("escape", cx);
    assert_eq!(app.rows_drawn(cx).len(), 9);
    app.tap_key("escape", cx);
    assert!(app.page_bounds("agents-page", cx).is_none(), "Settings closed");
    assert!(!paths_file(&side).exists());
}

// Breaks (bug): the user's typing lost when a look ends.
#[gpui_kit::test]
fn a_look_that_ends_meanwhile_leaves_the_open_row(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |_| {});
    let app = &side.app;
    page(&side, cx);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.open_row_of("codex", cx);
    app.type_in_field("~/half", cx);

    VisualTestContext::from_window(app.window.into(), cx).deactivate_window();
    stand_in(&side.home.join(".local/bin"), "codex", ":");
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.wait_until("the found program", cx, |app, cx| {
        app.frame(cx);
        app.part("codex", "agents-field", cx).as_deref() == Some("Found: ~/.local/bin/codex")
    });
    app.type_in_field("-typed", cx);
    assert_eq!(app.field_text(cx), "~/half-typed");
}

// Breaks (bug): the menu still starts the old program; Undo leaves the path; the folder of the agent tools is touched.
#[gpui_kit::test]
fn a_saved_path_starts_the_agent_and_undo_takes_it_back(cx: &mut TestAppContext) {
    let (_tools, tools) = dir();
    marking(&tools, "codex", "plain");
    let side = Side::open(cx, &[("PATH", tools.as_os_str())], |home| {
        marking(&home.join("wrap"), "codex", "given");
        stand_in(&home.join(".simple-ide/agents"), "window", ":");
    });
    let app = &side.app;
    let announced = side.home.join(".simple-ide/agents");
    let file = || std::fs::read_to_string(paths_file(&side)).unwrap();
    page(&side, cx);

    app.save_in_row("codex", "~/wrap/codex", cx);
    app.wait_row_closed("codex", cx);
    app.wait_bottom("“Codex” is now ~/wrap/codex.", cx);
    assert_eq!(file(), format!("{HEADER}codex = ~/wrap/codex\n"));

    app.click("settings-undo", cx);
    let default = tools.join("codex").display().to_string();
    app.wait_until("the default", cx, |app, cx| {
        app.frame(cx);
        app.says("codex", cx) == said(&default, "On the PATH")
    });
    app.wait_bottom("The last change is undone.", cx);
    assert_eq!(file(), HEADER);
    assert_eq!(std::fs::read_to_string(announced.join("window")).unwrap(), "#!/bin/sh\n:\n");
    assert_eq!(std::fs::read_dir(&announced).unwrap().count(), 1);
    assert!(app.page_bounds("settings-undo", cx).is_none());

    app.open_row_of("codex", cx);
    app.refill_field("~/wrap/codex", cx);
    app.click_part("codex", "agents-save", cx);
    app.wait_row_closed("codex", cx);
    app.wait_bottom("“Codex” is now ~/wrap/codex.", cx);
    app.tap_key("escape", cx);
    assert!(!side.folder.join("src/given").exists(), "nothing was run by saving");
    assert!(!side.folder.join(".side").exists());
    app.open_agents(cx);
    app.tap("enter", cx);
    let started = side.folder.join("src");
    app.wait_until("an agent", cx, |_, _| started.join("given").exists() || started.join("plain").exists());
    assert!(!started.join("plain").exists(), "the program on the path was started");
    // The new terminal keeps the window's layout there.
    assert!(!side.folder.join(".side/agent-paths").exists());
}

// Breaks (bug): a wrong path saved; an error that never goes.
#[gpui_kit::test]
fn a_wrong_path_is_said_under_the_field_and_not_saved(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |home| {
        marking(&home.join("wrap"), "tool", "given");
        std::fs::write(home.join("wrap/plain"), "").unwrap();
        std::fs::create_dir(home.join("shut")).unwrap();
        std::fs::set_permissions(home.join("shut"), std::fs::Permissions::from_mode(0o000)).unwrap();
    });
    let app = &side.app;
    page(&side, cx);
    app.open_row_of("codex", cx);
    let cases = [
        ("wrap/tool", "Give the whole path, from / or ~ on."),
        ("~/wrap/missing", "There is no file here."),
        ("~/wrap/tool --fast", "There is no file here."),
        ("~/wrap", "This is a folder. Give the program in it, codex."),
        ("~/wrap/plain", "This file is not a program: it has no permission to run."),
        ("~/shut/tool", "Cannot look here: permission denied."),
        ("~/wrap/tool\u{202e}", "This path has a character that cannot be typed in a terminal."),
        ("~/wrap/tool\u{1b}", "This path has a character that cannot be typed in a terminal."),
    ];
    for (typed, error) in cases {
        app.refill_field(typed, cx);
        app.tap_key("enter", cx);
        assert_eq!(app.error_of("codex", cx), error, "{typed}");
        assert!(app.is_open("codex", cx), "{typed}");
        assert!(!paths_file(&side).exists(), "{typed}");
        app.type_in_field("x", cx);
        assert_eq!(app.part("codex", "agents-error", cx), None, "{typed}");
    }
    std::fs::set_permissions(side.home.join("shut"), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!side.folder.join("src/given").exists());
}

// Breaks (bug): a path that seems saved and is gone at the next start.
#[gpui_kit::test]
fn a_path_that_cannot_be_written_is_said_and_the_row_stays_open(cx: &mut TestAppContext) {
    let (_tools, tools) = dir();
    marking(&tools, "codex", "plain");
    let side = Side::open(cx, &[("PATH", tools.as_os_str())], |home| {
        marking(&home.join("wrap"), "codex", "given");
    });
    let app = &side.app;
    page(&side, cx);
    // A file where the state folder was.
    std::fs::remove_dir_all(side.home.join(".simple-ide")).unwrap();
    std::fs::write(side.home.join(".simple-ide"), "").unwrap();
    app.save_in_row("codex", "~/wrap/codex", cx);
    let error = app.error_of("codex", cx);
    assert!(error.starts_with("Cannot save ~/.simple-ide: "), "{error}");
    assert!(error.ends_with('.'), "{error}");
    assert!(app.is_open("codex", cx));
    assert!(app.page_bounds("settings-undo", cx).is_none());
    app.tap_key("escape", cx);
    app.tap_key("escape", cx);
    app.open_agents(cx);
    app.tap("enter", cx);
    // The terminal's PATH is not the app's, so the typed line is what tells which program it is.
    let typed = format!("$ {}", tools.join("codex").display());
    app.wait_until("the typed line", cx, |app, cx| app.terminal_text(cx).contains(&typed));
    assert!(!app.terminal_text(cx).contains("wrap"));
    assert!(!side.folder.join("src/given").exists());
}

// Breaks (bug): a newer build's lines lost.
#[gpui_kit::test]
fn lines_of_other_ids_survive_a_save_and_a_reset_byte_for_byte(cx: &mut TestAppContext) {
    let others: &[u8] = b"future-agent = /opt/a\\nb\nclaude-code = ~/caf\\xff  x\n";
    let side = Side::open(cx, &[], |home| {
        marking(&home.join("wrap"), "tool", "given");
        std::fs::create_dir(home.join(".simple-ide")).unwrap();
        // Two lines of one id: the first counts, and none may come back.
        let lines = [HEADER.as_bytes(), b"codex = ~/first\n", others, b"codex = ~/second\n"].concat();
        std::fs::write(home.join(".simple-ide/agent-paths"), lines).unwrap();
    });
    let app = &side.app;
    let file = || std::fs::read(paths_file(&side)).unwrap();
    page(&side, cx);

    app.save_in_row("codex", "~/wrap/tool", cx);
    app.wait_row_closed("codex", cx);
    assert_eq!(file(), [HEADER.as_bytes(), b"codex = ~/wrap/tool\n", others].concat());

    app.save_in_row("codex", "", cx);
    app.wait_row_closed("codex", cx);
    app.wait_bottom("“Codex” is not found now.", cx);
    assert_eq!(file(), [HEADER.as_bytes(), others].concat());
}

// Breaks (bug): a save over a file this build cannot use destroys it.
#[gpui_kit::test]
fn a_file_that_cannot_be_used_is_kept_aside_at_a_save(cx: &mut TestAppContext) {
    let newer: &[u8] = b"# simple-ide: agent paths\nformat = 2\nfuture-agent = /opt/a\n";
    let broken: &[u8] = b"# simple-ide: agent paths\nnot a line\n";
    for old in [newer, broken] {
        let side = Side::open(cx, &[], |home| {
            marking(&home.join("wrap"), "tool", "given");
            std::fs::create_dir(home.join(".simple-ide")).unwrap();
            std::fs::write(home.join(".simple-ide/agent-paths"), old).unwrap();
        });
        let app = &side.app;
        page(&side, cx);

        app.save_in_row("codex", "~/wrap/tool", cx);
        app.wait_row_closed("codex", cx);
        assert_eq!(std::fs::read(paths_file(&side)).unwrap(), format!("{HEADER}codex = ~/wrap/tool\n").into_bytes());
        let names = std::fs::read_dir(side.home.join(".simple-ide")).unwrap().map(|entry| entry.unwrap().path());
        let aside: Vec<_> = names.filter(|path| path.to_string_lossy().contains("agent-paths.unreadable-")).collect();
        assert_eq!(aside.len(), 1, "{aside:?}");
        assert_eq!(std::fs::read(&aside[0]).unwrap(), old);
    }
}

pub(super) const GIVEN: &[u8] = b"codex = ~/wrap/codex\namp = ~/wrap/codex\ngemini-cli = ~/caf\\xff\n";

/// Codex has a program of its own and a given one; Amp only a given one; Gemini's given path is no text.
pub(super) fn given_side(cx: &mut TestAppContext) -> Side {
    Side::open(cx, &[], |home| {
        marking(&home.join(".local/bin"), "codex", "found");
        marking(&home.join("wrap"), "codex", "given");
        std::fs::create_dir(home.join(".simple-ide")).unwrap();
        std::fs::write(home.join(".simple-ide/agent-paths"), [HEADER.as_bytes(), GIVEN].concat()).unwrap();
    })
}

// Breaks (bug): a reset that cannot be taken back.
#[gpui_kit::test]
fn reset_by_the_arrow_the_button_and_an_empty_field_can_be_undone(cx: &mut TestAppContext) {
    let side = given_side(cx);
    let app = &side.app;
    let before = [HEADER.as_bytes(), GIVEN].concat();
    let file = || std::fs::read(paths_file(&side)).unwrap();
    let found = "“Codex” is ~/.local/bin/codex again.";
    page(&side, cx);
    let undo = |cx: &mut TestAppContext| {
        app.click("settings-undo", cx);
        app.wait_until("the given path", cx, |app, cx| {
            app.frame(cx);
            app.part("codex", "agents-changed", cx).is_some() && app.part("amp", "agents-changed", cx).is_some()
        });
        // The lines keep their key and value; their order is not promised.
        let lines = |text: &[u8]| {
            let mut lines: Vec<_> = text.split(|byte| *byte == b'\n').map(<[u8]>::to_vec).collect();
            lines.sort();
            lines
        };
        assert_eq!(lines(&file()), lines(&before));
    };

    assert!(app.part("claude-code", "agents-reset", cx).is_none());
    assert_eq!(app.part("codex", "agents-reset", cx).as_deref(), Some("Reset to Default"));
    app.click_part("codex", "agents-reset", cx);
    app.wait_bottom(found, cx);
    assert!(!app.is_open("codex", cx), "the arrow does not open the row");
    assert_eq!(app.says("codex", cx).0, "~/.local/bin/codex");
    app.tap_key("down", cx);
    app.tap_key("up", cx);
    assert_eq!(app.focused_row(cx), Some("codex"));
    undo(cx);

    app.open_row_of("amp", cx);
    app.click_part("amp", "agents-reset-default", cx);
    app.wait_row_closed("amp", cx);
    app.wait_bottom("“Amp” is not found now.", cx);
    undo(cx);

    app.save_in_row("codex", "", cx);
    app.wait_row_closed("codex", cx);
    app.wait_bottom(found, cx);
    undo(cx);
}

// Breaks (bug): a button that does nothing without saying why; Enter on a path that cannot be shown takes it away.
#[gpui_kit::test]
fn with_nothing_changed_the_buttons_are_off_and_say_why(cx: &mut TestAppContext) {
    let side = given_side(cx);
    let app = &side.app;
    page(&side, cx);
    let (save, reset) = ("agents-save", "agents-reset-default");

    app.open_row_of("claude-code", cx);
    assert!(app.off("claude-code", save, cx) && app.off("claude-code", reset, cx));
    assert_eq!(app.why_off("claude-code", save, cx).as_deref(), Some("Save: nothing is changed"));
    assert_eq!(app.why_off("claude-code", reset, cx).as_deref(), Some("Reset to Default: nothing is changed"));
    app.tap_key("escape", cx);

    app.open_row_of("codex", cx);
    assert!(app.off("codex", save, cx) && !app.off("codex", reset, cx));
    app.type_in_field("x", cx);
    assert!(!app.off("codex", save, cx));
    app.refill_field("~/wrap/codex", cx);
    assert!(app.off("codex", save, cx));
    app.tap_key("escape", cx);

    app.open_row_of("gemini-cli", cx);
    assert!(app.off("gemini-cli", save, cx) && !app.off("gemini-cli", reset, cx));
    app.tap_key("enter", cx);
    cx.run_until_parked();
    app.frame(cx);
    assert!(app.is_open("gemini-cli", cx));
    assert!(app.page_bounds("settings-undo", cx).is_none());
    assert_eq!(std::fs::read(paths_file(&side)).unwrap(), [HEADER.as_bytes(), GIVEN].concat());
    app.type_in_field("x", cx);
    app.refill_field("", cx);
    assert!(!app.off("gemini-cli", save, cx), "the user emptied the field");
}

// Breaks (bug): a control the keyboard cannot reach; a row that a screen reader cannot tell from another.
#[gpui_kit::test]
fn tab_goes_round_the_open_row(cx: &mut TestAppContext) {
    let side = given_side(cx);
    let app = &side.app;
    page(&side, cx);
    let spoken = app.in_agent_row("codex", cx, |window, row, _| window.find(row).label().map(str::to_owned));
    assert_eq!(spoken.as_deref(), Some("Codex, ~/wrap/codex, Default: ~/.local/bin/codex"));

    app.open_row_of("codex", cx);
    // Every button is on.
    app.type_in_field("x", cx);
    let buttons = ["agents-browse", "agents-save", "agents-cancel", "agents-reset-default"];
    for button in buttons {
        app.tap_key("tab", cx);
        assert_eq!(app.outlined_button("codex", cx), Some(button));
    }
    app.tap_key("tab", cx);
    assert_eq!(app.outlined_button("codex", cx), None);
    app.type_in_field("y", cx);
    assert!(app.field_text(cx).contains('y'), "the field again");
    app.tap_key("shift-tab", cx);
    assert_eq!(app.outlined_button("codex", cx), Some("agents-reset-default"));
    app.tap_key("shift-tab", cx);
    app.tap_key("enter", cx);
    assert!(!app.is_open("codex", cx), "Enter on Cancel");
}

// Breaks (bug): the dialog's file saved without the check, or a cancelled dialog that empties the field.
#[gpui_kit::test]
fn browse_puts_the_chosen_file_into_the_field_and_saves_nothing(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |home| marking(&home.join("wrap"), "tool", "given"));
    let app = &side.app;
    let chosen = side.home.join("wrap/tool");
    page(&side, cx);
    app.open_row_of("codex", cx);
    app.type_in_field("~/half", cx);

    app.click_part("codex", "agents-browse", cx);
    assert!(cx.did_prompt_for_paths(), "the file dialog");
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        None
    });
    cx.run_until_parked();
    app.frame(cx);
    assert_eq!(app.field_text(cx), "~/half");

    app.click_part("codex", "agents-browse", cx);
    app.choose(&chosen, cx);
    app.frame(cx);
    assert!(app.is_open("codex", cx));
    assert!(!paths_file(&side).exists(), "saved without Save");
    // The keyboard is on Save.
    app.tap_key("enter", cx);
    app.wait_row_closed("codex", cx);
    let line = format!("{HEADER}codex = {}\n", chosen.display());
    assert_eq!(std::fs::read_to_string(paths_file(&side)).unwrap(), line);
    assert!(!side.folder.join("src/given").exists());
}

// Breaks (bug): the user is told the shell's PATH is not used while the earlier one still is.
#[gpui_kit::test]
fn a_shell_that_answered_before_keeps_its_answer(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[("SHELL", std::ffi::OsStr::new("/bin/bash"))], |home| {
        marking(&home.join("tools"), "codex", "shell");
        std::fs::write(home.join(".bashrc"), "PATH=\"$HOME/tools\"; export PATH\n").unwrap();
    });
    let app = &side.app;
    app.wait_for_shell("Answered", cx);
    std::fs::write(side.home.join(".bashrc"), "sleep 30\n").unwrap();
    app.open_agents_page(cx);
    app.wait_for_shell("NoAnswer", cx);
    app.frame(cx);
    app.wait_bottom("Your shell did not answer in 3 s, so the PATH it gave before is used.", cx);
    assert_eq!(app.says("codex", cx), said("~/tools/codex", "On your shell's PATH"));
}

// Breaks (bug): the keys come to a row that is out of sight; a row opens with its field or Save below the window.
#[gpui_kit::test]
fn in_a_low_window_the_keyboards_row_and_the_open_row_are_in_sight(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |_| {});
    let app = &side.app;
    page(&side, cx);
    VisualTestContext::from_window(app.window.into(), cx).simulate_resize(size(px(1280.), px(400.)));
    cx.run_until_parked();
    app.frame(cx);
    let view = app.page_bounds("agents-rows", cx).expect("the rows");
    let in_sight = |row: &str, cx: &mut TestAppContext| {
        let row = app.row_part(row, "agents-name", cx).0;
        row.top() >= view.top() && row.bottom() <= view.bottom()
    };

    let last_seen = ["claude-code", "codex", "gemini-cli", "github-copilot", "cursor", "opencode"]
        .into_iter()
        .take_while(|row| app.row_part(row, "agents-name", cx).1.bottom() <= view.bottom())
        .last()
        .expect("a row in sight");
    app.open_row_of(last_seen, cx);
    app.frame(cx);
    for part in ["agents-field", "agents-save"] {
        let at = app.in_agent_row(last_seen, cx, |window, row, _| window.within(row).find(part).bounds());
        assert!(at.top() >= view.top() && at.bottom() <= view.bottom(), "{last_seen} opened: {part}");
    }
    app.tap_key("escape", cx);

    // Only an active window hears where its focus goes.
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.tap_key("end", cx);
    app.tap_key("tab", cx);
    let wheel = ScrollEvent {
        position: view.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(2000.))),
        ..Default::default()
    };
    VisualTestContext::from_window(app.window.into(), cx).simulate_event(wheel);
    cx.run_until_parked();
    app.frame(cx);
    assert!(!in_sight("aider", cx), "the wheel took it away");
    app.tap_key("shift-tab", cx);
    app.frame(cx);
    assert_eq!(app.focused_row(cx), Some("aider"));
    assert!(in_sight("aider", cx));
}

/// Where `pattern` of the page's list is in the made-up `home`; `*` is a version.
fn place_file(home: &Path, pattern: &str) -> PathBuf {
    let pattern = pattern.replace('\\', "/").replace('*', "v24.1.0");
    let bases = [("~", ""), ("%USERPROFILE%", ""), ("%APPDATA%", "AppData/Roaming"), ("%LOCALAPPDATA%", "AppData/Local")];
    let below = bases.iter().find_map(|(name, folder)| Some(home.join(folder).join(pattern.strip_prefix(name)?.strip_prefix('/')?)));
    below.unwrap_or_else(|| PathBuf::from(pattern))
}

// Breaks (bug): the page names a place the search never looks at, or names them in another order than it looks.
#[test]
fn every_place_shown_is_one_the_search_looks_at() {
    for system in [System::Linux, System::Macos, System::Windows] {
        let (_guard, home) = dir();
        let var = |name: &str| match name {
            "HOME" | "USERPROFILE" => Some(home.clone().into_os_string()),
            "APPDATA" => Some(home.join("AppData/Roaming").into_os_string()),
            "LOCALAPPDATA" => Some(home.join("AppData/Local").into_os_string()),
            _ => None,
        };
        let shown = shown_places(system);
        assert_eq!(shown.len(), known().len());
        for ((id, _, programs), places) in known().into_iter().zip(shown) {
            assert!(!places.is_empty(), "{system:?} {id} has places");
            let files: Vec<PathBuf> = places.iter().map(|place| place_file(&home, place)).collect();
            for file in files.iter().filter(|file| file.starts_with(&home)) {
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            }
            let folders = usual(system, &var);
            let mut order = Vec::new();
            for file in &files {
                let folder = folders.iter().position(|folder| Some(folder.as_path()) == file.parent());
                let folder = folder.unwrap_or_else(|| panic!("{system:?} {id}: {} is not searched", file.display()));
                let name = file.file_stem().unwrap();
                order.push((programs.iter().position(|program| name == program.name).expect("a program of the agent"), folder));
                if file.starts_with(&home) {
                    stand_in(file.parent().unwrap(), file.file_name().unwrap().to_str().unwrap(), ":");
                    let env = Env { system, var: &var, shell_path: None };
                    let found = search(&[programs], &env).remove(0).map(|found| found.file);
                    assert_eq!(found.as_ref(), Some(file), "{system:?} {id}");
                    std::fs::remove_file(file).unwrap();
                }
            }
            assert!(order.is_sorted_by(|a, b| a < b), "{system:?} {id}: {order:?}");
        }
    }
}

impl Fixture {
    /// The lines of the places in the open row, as assistive tools hear them.
    fn places(&self, agent: &str, cx: &mut TestAppContext) -> Vec<String> {
        self.in_agent_row(agent, cx, |window, row, _| {
            let row = window.within(row);
            let said = |id: ElementId| row.try_find(id).map(|found| found.label().unwrap_or_default().to_owned());
            let mut lines: Vec<String> = ["agents-places-head", "agents-places-path"].into_iter().filter_map(|id| said(id.into())).collect();
            lines.extend((0..).map_while(|at| said(("agents-place", at as usize).into())));
            lines.extend(said("agents-places-rest".into()));
            lines
        })
    }
}

// Breaks (bug): the places of another agent or none; the mark at a place that is not the one in use.
#[gpui_kit::test]
fn the_open_row_names_the_places_searched_and_marks_the_one_in_use(cx: &mut TestAppContext) {
    const NOT_FOUND: &str = "Not found. Looked for on Linux, in this order:";
    const FOUND: &str = "Looked for on Linux, in this order:";
    let lines = |head: &str, used: Option<usize>| {
        let mut lines: Vec<String> = [
            "on your shell's PATH, then on the app's PATH",
            "~/.local/bin/codex, its own installer",
            "~/.npm-global/bin/codex, npm",
            "~/.nvs/default/bin/codex, npm with nvs",
            "~/.nvm/versions/node/*/bin/codex, npm with nvm",
            "also in the folders of pnpm, Bun, Yarn, Volta, fnm, asdf, mise, n and others",
        ]
        .map(str::to_owned)
        .into();
        if let Some(used) = used {
            lines[used].push_str(", used");
        }
        lines.insert(0, head.to_owned());
        lines
    };
    // Where the program is, the heading, the line with the mark.
    let cases = [
        (None, NOT_FOUND, None),
        (Some(".nvm/versions/node/v24.1.0/bin"), FOUND, Some(4)),
        (Some(".bun/bin"), FOUND, Some(5)),
        (Some("on-path"), FOUND, Some(0)),
    ];
    for (folder, head, used) in cases {
        let (_on_path, on_path) = dir();
        let path = if folder == Some("on-path") { on_path.clone() } else { PathBuf::new() };
        let side = Side::open(cx, &[("PATH", path.as_os_str())], |home| {
            if let Some(folder) = folder {
                marking(&if folder == "on-path" { on_path.clone() } else { home.join(folder) }, "codex", "ran");
            }
        });
        page(&side, cx);
        side.app.open_row_of("codex", cx);
        assert_eq!(side.app.places("codex", cx), lines(head, used), "{folder:?}");
    }

    // The shell is still asked: the closed row says "Looking…", not yet "Not found".
    let side = Side::open(cx, &[("SHELL", std::ffi::OsStr::new("/bin/bash"))], |home| {
        std::fs::write(home.join(".bashrc"), "sleep 30\n").unwrap();
    });
    side.app.open_agents_page(cx);
    side.app.frame(cx);
    side.app.open_row_of("codex", cx);
    assert_eq!(side.app.agent_shell(cx), "Asking");
    assert_eq!(side.app.places("codex", cx), lines(FOUND, None));

    // A given path: none of the places is in use.
    let side = Side::open(cx, &[], |home| {
        marking(&home.join("tools"), "codex", "ran");
        std::fs::create_dir_all(home.join(".simple-ide")).unwrap();
        std::fs::write(home.join(".simple-ide/agent-paths"), format!("{HEADER}codex = ~/tools/codex\n")).unwrap();
    });
    page(&side, cx);
    side.app.open_row_of("codex", cx);
    assert_eq!(side.app.places("codex", cx), lines(FOUND, None));
}

// Breaks (bug): with the places under it the row is taller than the window, and its field or Save is scrolled away.
#[gpui_kit::test]
fn in_a_small_window_the_field_the_error_and_save_are_in_sight(cx: &mut TestAppContext) {
    let side = Side::open_sized(cx, size(px(640.), px(400.)), &[], |_| {});
    let app = &side.app;
    page(&side, cx);
    app.save_in_row("codex", "relative/path", cx);
    app.error_of("codex", cx);
    app.frame(cx);
    let view = app.page_bounds("agents-rows", cx).expect("the rows");
    let open = app.page_bounds(row("codex"), cx).expect("the open row");
    assert!(open.size.height > view.size.height, "the places make the row taller than the view");
    for part in ["agents-field", "agents-error", "agents-save"] {
        let at = app.in_agent_row("codex", cx, |window, row, _| window.within(row).find(part).bounds());
        assert!(at.top() >= view.top() && at.bottom() <= view.bottom(), "{part}");
    }
}

// Breaks (bug): the mark of the place in use takes a line of its own.
#[gpui_kit::test]
fn the_mark_of_the_place_in_use_adds_no_line(cx: &mut TestAppContext) {
    for window in [size(px(1280.), px(800.)), size(px(640.), px(400.))] {
        let side = Side::open_sized(cx, window, &[], |home| {
            marking(&home.join(".npm-global/bin"), "codex", "ran")
        });
        let app = &side.app;
        page(&side, cx);
        app.open_row_of("codex", cx);
        let heights = app.in_agent_row("codex", cx, |window, row, _| {
            let row = window.within(row);
            // Not the last line: with the test's font its words alone are wider than the row.
            let mut ids: Vec<ElementId> = vec!["agents-places-head".into(), "agents-places-path".into()];
            ids.extend((0..).map(|at| ElementId::from(("agents-place", at as usize))).take_while(|id| row.try_find(id.clone()).is_some()));
            ids.into_iter().map(|id| (id.clone(), row.find(id).bounds().size.height)).collect::<Vec<_>>()
        });
        assert!(heights.iter().all(|(_, height)| *height == px(19.)), "{window:?} {heights:?}");
    }
}

// Breaks (bug): in a small window the field is too short for a path; it is higher than the button beside it.
#[gpui_kit::test]
fn in_a_small_window_the_open_row_is_one_column(cx: &mut TestAppContext) {
    for window in [size(px(640.), px(400.)), size(px(800.), px(600.))] {
        let side = Side::open_sized(cx, window, &[], |_| {});
        let app = &side.app;
        page(&side, cx);
        app.open_row_of("codex", cx);
        let name = app.row_part("codex", "agents-name", cx).1;
        let field = app.row_part("codex", "agents-field", cx).1;
        assert_eq!(field.left(), name.left(), "{window:?}");
        assert!(field.top() >= name.bottom(), "{window:?} {field:?} {name:?}");
        assert!(field.size.width >= px(300.), "{window:?} {field:?}");
        assert_eq!(field.size.height, px(28.), "{window:?}");
    }
}

// Breaks (bug): under the pointer nothing but the far pencil shows that the box can be changed.
#[gpui_kit::test]
fn a_row_under_the_pointer_and_its_box_light_up(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |_| {});
    let app = &side.app;
    page(&side, cx);
    let lit = |cx: &mut TestAppContext| {
        let (place, boxed, _) = app.row_part("codex", "agents-box", cx);
        cx.update_window(app.window.into(), |_, window, _| {
            let scale = window.scale_factor();
            let quads = window.painted_quads();
            let row = quads.iter().any(|quad| quad.bounds == place.scale(scale) && quad.background == rgb(theme::LIST_HOVER).into());
            let border = quads.iter().any(|quad| quad.bounds == boxed.scale(scale) && quad.border_color == rgb(theme::ACCENT).into());
            (row, border)
        })
        .unwrap()
    };
    assert_eq!(lit(cx), (false, false));
    let name = app.row_part("codex", "agents-name", cx).1.center();
    VisualTestContext::from_window(app.window.into(), cx).simulate_mouse_move(name, None, Default::default());
    cx.run_until_parked();
    app.frame(cx);
    assert_eq!(lit(cx), (true, true));
}

// Breaks (bug): the reason a given path is not used goes away when the row is opened to put it right.
#[gpui_kit::test]
fn an_open_row_says_why_its_path_is_not_usable_until_it_is_changed(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |home| {
        std::fs::create_dir(home.join(".simple-ide")).unwrap();
        std::fs::write(home.join(".simple-ide/agent-paths"), format!("{HEADER}codex = ~/gone/codex\n")).unwrap();
    });
    let app = &side.app;
    page(&side, cx);
    app.open_row_of("codex", cx);
    assert_eq!(app.part("codex", "agents-fault", cx).as_deref(), Some("There is no file here any more."));
    app.type_in_field("x", cx);
    assert_eq!(app.part("codex", "agents-fault", cx), None);
}

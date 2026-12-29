//! The page "Agents" of Settings, over the same stand-ins and shell as the menu's tests.

use std::ffi::OsStr;
use std::time::Duration;

use ::frame::test_support::{bottom_line, open_settings, settings_focus, settings_side};
use gpui_kit::{Bounds, ElementId, Pixels, ScrollDelta, ScrollEvent, SharedString, VisualTestContext, point, rgb};

use super::agents::{Side, stand_in};
use super::*;

const PAGE: &str = "settings-nav-page-agents";
const IDS: [&str; 9] =
    ["claude-code", "codex", "gemini-cli", "github-copilot", "cursor", "opencode", "qwen-code", "amp", "aider"];

impl Fixture {
    pub(super) fn open_the_settings(&self, cx: &mut TestAppContext) {
        cx.update_window(self.window.into(), |_, window, cx| open_settings(window, cx)).unwrap();
        self.frame(cx);
    }

    pub(super) fn open_agents_page(&self, cx: &mut TestAppContext) {
        self.open_the_settings(cx);
        self.click(PAGE, cx);
        self.frame(cx);
    }

    pub(super) fn page_bounds(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) -> Option<Bounds<Pixels>> {
        let id = id.into();
        cx.update_window(self.window.into(), |_, window, _| window.try_find(id).map(|found| found.bounds())).unwrap()
    }

    pub(super) fn label_of(&self, id: &'static str, cx: &mut TestAppContext) -> Option<String> {
        cx.update_window(self.window.into(), |_, window, _| {
            window.try_find(id).map(|found| found.label().unwrap_or_default().to_owned())
        })
        .unwrap()
    }

    /// The row's place, and the bounds and the text of its `part`.
    pub(super) fn row_part(&self, agent: &str, part: &'static str, cx: &mut TestAppContext) -> (Bounds<Pixels>, Bounds<Pixels>, String) {
        let row = ElementId::from(SharedString::from(format!("agents-row-{agent}")));
        cx.update_window(self.window.into(), |_, window, _| {
            let place = window.find(row.clone()).bounds();
            let found = window.within(row.clone()).find(part);
            (place, found.bounds(), found.label().unwrap_or_default().to_owned())
        })
        .unwrap()
    }

    /// The program of the row and the line under it.
    pub(super) fn says(&self, agent: &str, cx: &mut TestAppContext) -> (String, String) {
        (self.row_part(agent, "agents-box", cx).2, self.row_part(agent, "agents-under", cx).2)
    }
}

pub(super) fn said(boxed: &str, under: &str) -> (String, String) {
    (boxed.to_owned(), under.to_owned())
}

pub(super) fn absent(programs: &str) -> (String, String) {
    said("Not found", &format!("No {programs} on the PATH or in the usual places."))
}

fn absent_in_usual_places(programs: &str) -> (String, String) {
    said("Not found", &format!("No {programs} in the usual places."))
}

// Breaks (bug): the page stands under the ten groups, out of sight in a small window; a Project side is offered for
// programs; the page does not say that a path can be changed.
#[gpui_kit::test]
fn the_page_stands_above_the_shortcuts_and_has_no_switch(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[("SHELL", OsStr::new("/bin/bash"))], |home| {
        std::fs::write(home.join(".bashrc"), "export PATH\n").unwrap();
    });
    let app = &side.app;
    app.wait_for_shell("Answered", cx);
    app.open_the_settings(cx);
    let entry = app.page_bounds(PAGE, cx).expect("the entry");
    let shortcuts = app.page_bounds("settings-nav-page-shortcuts", cx).expect("the shortcuts");
    assert!(entry.top() < shortcuts.top());
    assert!(app.page_bounds("agents-page", cx).is_none(), "the gear opens Keyboard Shortcuts");

    app.click(PAGE, cx);
    app.frame(cx);
    assert!(app.page_bounds("agents-page", cx).is_some());
    assert!(app.page_bounds("settings-side-global", cx).is_none() && app.page_bounds("settings-side-project", cx).is_none());
    let heads = ["agents-head-name", "agents-head-program", "agents-head-computer"].map(|id| app.label_of(id, cx));
    assert_eq!(heads.map(Option::unwrap_or_default), ["Agents", "Program", "on this computer"]);
    let lines = cx.update_window(app.window.into(), |_, window, cx| (settings_side(window, cx), bottom_line(window, cx)));
    let (side_lines, bottom) = lines.unwrap();
    let usual = "Coding agents that “Open with Agent” in the file tree starts. For this computer, in every project.";
    assert_eq!(side_lines.last().map(String::as_str), Some(usual));
    assert_eq!(bottom, ["A path in a box can be changed.", "The agents are looked for again each time this page is shown."]);
}

// Breaks (bug): a row jumps when its agent appears, or names another program than the one that is typed.
#[gpui_kit::test]
fn nine_rows_say_where_each_program_was_found(cx: &mut TestAppContext) {
    let (_apps, apps) = dir();
    let more = [("SHELL", OsStr::new("/bin/bash")), ("PATH", apps.as_os_str())];
    let side = Side::open(cx, &more, |home| {
        stand_in(&apps, "claude", ":");
        stand_in(&home.join(".nvs/default/bin"), "codex", ":");
        stand_in(&home.join("tools"), "gemini", ":");
        std::fs::write(home.join(".bashrc"), "PATH=\"$HOME/tools\"; export PATH\n").unwrap();
    });
    let app = &side.app;
    app.wait_for_shell("Answered", cx);
    app.open_agents_page(cx);
    app.wait_for_shell("Answered", cx);
    app.frame(cx);

    let on_path = apps.join("claude").display().to_string();
    let expected = [
        said(&on_path, "On the PATH"),
        said("~/.nvs/default/bin/codex", "In a usual place"),
        said("~/tools/gemini", "On your shell's PATH"),
        absent("copilot"),
        absent("grok, agent or cursor-agent"),
        absent("opencode"),
        absent("qwen"),
        absent("amp"),
        absent("aider"),
    ];
    assert_eq!(IDS.map(|agent| app.says(agent, cx)), expected);

    let names: Vec<_> = IDS.iter().map(|agent| app.row_part(agent, "agents-name", cx)).collect();
    let spoken: Vec<_> = names.iter().map(|(_, _, name)| name.as_str()).collect();
    let table = ["Claude Code", "Codex", "Gemini CLI", "GitHub Copilot", "Cursor", "OpenCode", "Qwen Code", "Amp", "Aider"];
    assert_eq!(spoken, table);
    assert!(names.windows(2).all(|pair| pair[0].0.bottom() <= pair[1].0.top()), "in the table's order");
    assert!(names.iter().all(|(row, ..)| row.size.height == names[0].0.size.height), "found or not");
    assert_eq!(names[0].1.left(), px(401.));
    assert_eq!(app.row_part("claude-code", "agents-box", cx).1.left(), px(649.));
    let page = app.page_bounds("agents-page", cx).expect("the page");
    assert!(names[8].0.bottom() <= page.bottom(), "all nine without scrolling");
}

impl Fixture {
    fn widen_to(&self, width: f32, cx: &mut TestAppContext) {
        VisualTestContext::from_window(self.window.into(), cx).simulate_resize(size(px(width), px(800.)));
        cx.run_until_parked();
        self.frame(cx);
    }

    /// The text of the tooltip `id` that the pointer brings over `place`.
    fn tooltip_over(&self, place: Bounds<Pixels>, id: &'static str, cx: &mut TestAppContext) -> Option<String> {
        VisualTestContext::from_window(self.window.into(), cx).simulate_mouse_move(place.center(), None, Default::default());
        cx.executor().advance_clock(Duration::from_millis(700));
        self.frame(cx);
        self.label_of(id, cx)
    }

    /// How far the program's column starts from the name's.
    fn name_column(&self, cx: &mut TestAppContext) -> Pixels {
        self.row_part("codex", "agents-box", cx).1.left() - self.row_part("codex", "agents-name", cx).1.left()
    }

    pub(super) fn grey_line(&self, cx: &mut TestAppContext) -> String {
        let lines = cx.update_window(self.window.into(), |_, window, cx| settings_side(window, cx)).unwrap();
        lines.last().cloned().unwrap_or_default()
    }
}

// Breaks (bug): a narrow window cuts off why an agent is not found; a long path loses the program's name for good, or
// shows the user's home name.
#[gpui_kit::test]
fn a_narrow_window_takes_the_short_sentences_and_a_long_path_is_whole_in_its_tooltip(cx: &mut TestAppContext) {
    let below = "a-folder-with-a-rather-long-name/and-another-one-inside-it/and-one-more-below-that/bin";
    let side = Side::open(cx, &[("SHELL", OsStr::new("/bin/bash"))], |home| {
        stand_in(&home.join(below), "codex", ":");
        std::fs::write(home.join(".bashrc"), format!("PATH=\"$HOME/{below}\"; export PATH\n")).unwrap();
    });
    let app = &side.app;
    app.wait_for_shell("Answered", cx);
    app.open_agents_page(cx);
    app.wait_for_shell("Answered", cx);
    app.frame(cx);
    let whole = format!("~/{below}/codex");
    assert_eq!(app.says("codex", cx).0, whole);
    let short = absent_in_usual_places("copilot");

    app.widen_to(1000., cx);
    assert_eq!(app.says("github-copilot", cx), absent("copilot"));
    assert_eq!(app.grey_line(cx), "Coding agents that “Open with Agent” in the file tree starts. For this computer, in every project.");
    app.widen_to(999., cx);
    assert_eq!(app.says("github-copilot", cx), short);
    assert_eq!(app.name_column(cx), px(248.));
    assert_eq!(app.grey_line(cx), "Started by “Open with Agent” in the file tree. For every project.");

    app.widen_to(799., cx);
    assert_eq!(app.says("github-copilot", cx), short);
    assert_eq!(app.name_column(cx), px(134.));
    assert_eq!(app.grey_line(cx), "Started by “Open with Agent” in the file tree. For every project.");

    app.widen_to(640., cx);
    let (row, boxed, _) = app.row_part("codex", "agents-box", cx);
    assert!(boxed.right() <= row.right(), "the path is cut to its column");
    assert_eq!(boxed.size.height, px(19.), "in one line");
    assert_eq!(app.tooltip_over(boxed, "agents-path-tooltip", cx), Some(whole));
    let under = app.row_part("cursor", "agents-under", cx).1;
    assert_eq!(app.tooltip_over(under, "agents-under-tooltip", cx), Some(absent_in_usual_places("grok, agent or cursor-agent").1));
}

const HELD: &str = "while [ ! -e \"$HOME/answer\" ]; do sleep 0.05; done\n";
const NO_ANSWER: &str = "Your shell did not answer in 3 s, so its PATH is not used.";

fn looking() -> (String, String) {
    said("Looking…", "Asking your shell for its PATH.")
}

impl Fixture {
    fn rows_placed(&self, cx: &mut TestAppContext) -> Vec<Bounds<Pixels>> {
        IDS.iter().map(|agent| self.row_part(agent, "agents-box", cx).0).collect()
    }

    pub(super) fn bottom(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.update_window(self.window.into(), |_, window, cx| bottom_line(window, cx)).unwrap()
    }

    fn wait_for_under(&self, agent: &str, under: &str, cx: &mut TestAppContext) {
        self.wait_until(under, cx, |app, cx| {
            app.frame(cx);
            app.says(agent, cx).1 == under
        });
    }
}

// Breaks (bug): rows jump under the pointer when the shell answers, or the usual place stays over the shell's.
#[gpui_kit::test]
fn rows_say_looking_until_the_shell_answers_and_do_not_move(cx: &mut TestAppContext) {
    let side = Side::open_without_project(cx, &[("SHELL", OsStr::new("/bin/bash"))], |home| {
        stand_in(&home.join(".nvs/default/bin"), "codex", ":");
        stand_in(&home.join("tools"), "gemini", ":");
        let path = "PATH=\"$HOME/tools:$HOME/.nvs/default/bin\"; export PATH\n";
        std::fs::write(home.join(".bashrc"), format!("{HELD}{path}")).unwrap();
    });
    let app = &side.app;
    app.open_agents_page(cx);
    cx.run_until_parked();
    app.frame(cx);
    assert_eq!(app.says("codex", cx), said("~/.nvs/default/bin/codex", "In a usual place"));
    assert_eq!(app.says("gemini-cli", cx), looking());
    assert_eq!(app.says("aider", cx), looking());
    let held = app.rows_placed(cx);

    std::fs::write(side.home.join("answer"), "").unwrap();
    app.wait_for_under("codex", "On your shell's PATH", cx);
    assert_eq!(app.says("codex", cx), said("~/.nvs/default/bin/codex", "On your shell's PATH"));
    assert_eq!(app.says("gemini-cli", cx), said("~/tools/gemini", "On your shell's PATH"));
    assert_eq!(app.says("aider", cx), absent("aider"));
    assert_eq!(app.rows_placed(cx), held);
}

// Breaks (bug): "Looking…" for ever, or a start from the desktop differs silently from a start from a shell.
#[gpui_kit::test]
fn a_shell_that_does_not_answer_is_said_in_the_bottom_line(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[("SHELL", OsStr::new("/bin/bash"))], |home| {
        stand_in(&home.join(".nvs/default/bin"), "codex", ":");
        std::fs::write(home.join(".bashrc"), HELD).unwrap();
    });
    let app = &side.app;
    app.open_agents_page(cx);
    assert_eq!(app.says("gemini-cli", cx), looking());
    app.wait_for_shell("NoAnswer", cx);
    app.frame(cx);
    assert_eq!(app.bottom(cx), [NO_ANSWER]);
    assert!(app.page_bounds("settings-undo", cx).is_none());
    assert_eq!(app.says("codex", cx), said("~/.nvs/default/bin/codex", "In a usual place"));
    assert_eq!(app.says("gemini-cli", cx), absent("gemini"));
}

// Breaks (bug): the user's start files run when Settings opens, or the shell is never asked without a project.
#[gpui_kit::test]
fn the_shell_is_asked_each_time_the_page_is_shown_and_not_before(cx: &mut TestAppContext) {
    let side = Side::open_without_project(cx, &[("SHELL", OsStr::new("/bin/bash"))], |home| {
        stand_in(&home.join("tools"), "gemini", ":");
        let start = "echo started >> \"$HOME/starts\"; PATH=\"$HOME/tools\"; export PATH\n";
        std::fs::write(home.join(".bashrc"), start).unwrap();
    });
    let app = &side.app;
    let starts = || std::fs::read_to_string(side.home.join("starts")).unwrap_or_default();
    app.open_the_settings(cx);
    // A question would be on its way for a moment.
    std::thread::sleep(Duration::from_millis(300));
    cx.run_until_parked();
    assert_eq!(starts(), "");

    app.click(PAGE, cx);
    app.frame(cx);
    app.wait_for_under("gemini-cli", "On your shell's PATH", cx);
    assert_eq!(starts(), "started\n");

    app.click("settings-nav-page-shortcuts", cx);
    app.frame(cx);
    app.click(PAGE, cx);
    app.wait_until("the second question", cx, |_, _| starts() == "started\nstarted\n");
}

// Breaks (bug): a program installed meanwhile stays "Not found" until the page is chosen again.
#[gpui_kit::test]
fn a_program_installed_while_the_window_was_away_is_found(cx: &mut TestAppContext) {
    let side = Side::open_without_project(cx, &[], |_| {});
    let app = &side.app;
    app.open_agents_page(cx);
    // The default stand-in shell cannot be started; the look after its answer is done before the install.
    app.wait_until("no answer", cx, |app, cx| {
        app.frame(cx);
        app.bottom(cx) == [NO_ANSWER]
    });
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.frame(cx);
    VisualTestContext::from_window(app.window.into(), cx).deactivate_window();
    stand_in(&side.home.join(".local/bin"), "codex", ":");
    cx.run_until_parked();
    app.frame(cx);
    assert_eq!(app.says("codex", cx), absent("codex"));

    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.frame(cx);
    cx.run_until_parked();
    app.frame(cx);
    assert_eq!(app.says("codex", cx), said("~/.local/bin/codex", "In a usual place"));
}

impl Fixture {
    pub(super) fn rows_drawn(&self, cx: &mut TestAppContext) -> Vec<&'static str> {
        let rows = |agent: &&str| self.page_bounds(SharedString::from(format!("agents-row-{agent}")), cx).is_some();
        IDS.into_iter().filter(rows).collect()
    }

    pub(super) fn search_agents(&self, text: &str, cx: &mut TestAppContext) {
        self.click("settings-search", cx);
        cx.update_window(self.window.into(), |_, window, cx| window.input(text, cx)).unwrap();
        self.frame(cx);
    }

    pub(super) fn focused_row(&self, cx: &mut TestAppContext) -> Option<&'static str> {
        cx.update_window(self.window.into(), |_, window, _| {
            IDS.into_iter().find(|agent| {
                let row = ElementId::from(SharedString::from(format!("agents-row-{agent}")));
                window.try_find(row.clone()).is_some() && window.within(row).try_find("agents-row-focus").is_some()
            })
        })
        .unwrap()
    }

    fn after_key(&self, key: &'static str, cx: &mut TestAppContext) -> Option<&'static str> {
        self.tap(key, cx);
        self.frame(cx);
        self.focused_row(cx)
    }

    fn focused_part(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.update_window(self.window.into(), |_, window, cx| settings_focus(window, cx)).unwrap()
    }
}

// Breaks (bug): a row cannot be found by what it shows.
#[gpui_kit::test]
fn the_search_keeps_the_rows_that_show_what_is_typed(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |home| stand_in(&home.join(".nvs/default/bin"), "codex", ":"));
    let app = &side.app;
    app.open_agents_page(cx);
    app.wait_for_shell("NoAnswer", cx);
    app.frame(cx);

    let cases: [(&str, &[&str]); 4] = [
        ("CLAUDE c", &["claude-code"]),
        ("cursor-agent", &["cursor"]),
        ("nvs/def", &["codex"]),
        ("agent", &IDS),
    ];
    for (typed, kept) in cases {
        app.search_agents(typed, cx);
        assert_eq!(app.rows_drawn(cx), kept, "{typed}");
        assert!(app.page_bounds("settings-not-found", cx).is_none(), "{typed}");
        app.after_key("escape", cx);
    }

    let pasted = side.home.join(".nvs/default/bin/codex").display().to_string();
    app.search_agents(&pasted, cx);
    assert_eq!(app.rows_drawn(cx), ["codex"], "the path with the home folder written out");
    app.after_key("escape", cx);

    app.search_agents("no such thing", cx);
    assert_eq!(app.rows_drawn(cx), Vec::<&str>::new());
    assert_eq!(app.label_of("settings-not-found", cx).as_deref(), Some("No setting matches the search."));
    assert!(app.page_bounds(PAGE, cx).is_some(), "the chosen page stays listed");
    assert!(app.page_bounds("settings-nav-page-shortcuts", cx).is_none());
}

// Breaks (bug): rows the keyboard cannot reach, a Tab stop for each row, or a key that changes something.
#[gpui_kit::test]
fn the_rows_are_one_tab_stop_and_the_arrows_move_between_them(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |_| {});
    let app = &side.app;
    app.open_agents_page(cx);
    app.wait_for_shell("NoAnswer", cx);
    app.click("settings-search", cx);
    app.frame(cx);
    assert_eq!(app.after_key("tab", cx), None);
    assert_eq!(app.focused_part(cx).as_deref(), Some("Left list"));
    assert_eq!(app.after_key("tab", cx), Some("claude-code"));
    for (key, row) in [
        ("down", "codex"),
        ("down", "gemini-cli"),
        ("up", "codex"),
        ("end", "aider"),
        ("down", "aider"),
        ("pageup", "claude-code"),
        ("up", "claude-code"),
        ("pagedown", "aider"),
        ("home", "claude-code"),
    ] {
        assert_eq!(app.after_key(key, cx), Some(row), "{key}");
    }
    let says = app.says("claude-code", cx);
    for key in ["enter", "space"] {
        assert_eq!(app.after_key(key, cx), None, "{key} opens the row");
        assert_eq!(app.after_key("escape", cx), Some("claude-code"), "{key}");
    }
    assert_eq!(app.says("claude-code", cx), says);

    assert_eq!(app.after_key("tab", cx), None, "one stop for all rows");
    assert_eq!(app.after_key("shift-tab", cx), Some("claude-code"));
    assert_eq!(app.after_key("shift-tab", cx), None);
    assert_eq!(app.focused_part(cx).as_deref(), Some("Left list"));

    // A low window: a page is fewer rows, and the focused one is brought into sight.
    VisualTestContext::from_window(app.window.into(), cx).simulate_resize(size(px(1280.), px(400.)));
    cx.run_until_parked();
    app.frame(cx);
    app.after_key("tab", cx);
    let in_sight = |row: &str, cx: &mut TestAppContext| {
        let view = app.page_bounds("agents-rows", cx).expect("the rows");
        let row = app.row_part(row, "agents-name", cx).0;
        row.top() >= view.top() && row.bottom() <= view.bottom()
    };
    let paged = app.after_key("pagedown", cx).expect("a row");
    assert!(!["claude-code", "aider"].contains(&paged), "{paged}");
    assert!(in_sight(paged, cx));
    assert_eq!(app.after_key("end", cx), Some("aider"));
    assert!(in_sight("aider", cx));
}

// Breaks (bug): a path or a line that is read in full gets a tooltip that says it again.
#[gpui_kit::test]
fn a_text_that_is_not_cut_has_no_tooltip(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |home| {
        stand_in(&home.join(".local/bin"), "codex", ":");
        std::fs::create_dir(home.join(".simple-ide")).unwrap();
        let given = "# simple-ide: agent paths\nformat = 1\namp = ~/gone\n";
        std::fs::write(home.join(".simple-ide/agent-paths"), given).unwrap();
    });
    let app = &side.app;
    app.open_agents_page(cx);
    app.wait_for_shell("NoAnswer", cx);
    app.frame(cx);
    for (agent, part, tooltip) in [
        ("codex", "agents-box", "agents-path-tooltip"),
        ("codex", "agents-under", "agents-under-tooltip"),
        ("amp", "agents-fault", "agents-under-tooltip"),
    ] {
        let place = app.row_part(agent, part, cx).1;
        assert_eq!(app.tooltip_over(place, tooltip, cx), None, "{agent} {part}");
    }
}

// Breaks (bug): scrolled rows run into the heads with no line between them.
#[gpui_kit::test]
fn a_line_under_the_heads_stays_while_the_rows_scroll(cx: &mut TestAppContext) {
    let side = Side::open_sized(cx, size(px(640.), px(400.)), &[], |_| {});
    let app = &side.app;
    app.open_agents_page(cx);
    app.wait_for_shell("NoAnswer", cx);
    app.frame(cx);
    let lined = |id: &str, cx: &mut TestAppContext| {
        let place = app.page_bounds(SharedString::from(id.to_owned()), cx).expect("drawn");
        cx.update_window(app.window.into(), |_, window, _| {
            let scale = window.scale_factor();
            // A plain border is painted as the whole quad in the border's colour, masked to the border's strip.
            window.painted_quads().iter().any(|quad| {
                let strip = quad.content_mask.bounds;
                quad.bounds == place.scale(scale)
                    && quad.background == rgb(theme::BORDER).into()
                    && strip.origin.y == quad.bounds.origin.y
                    && strip.size.height.0 == scale
            })
        })
        .unwrap()
    };
    assert!(lined("agents-page", cx));
    assert!(!lined("agents-row-claude-code", cx), "no second line beside it");
    assert!(lined("agents-row-codex", cx));

    let wheel = ScrollEvent {
        position: app.page_bounds("agents-rows", cx).expect("the rows").center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-60.))),
        ..Default::default()
    };
    VisualTestContext::from_window(app.window.into(), cx).simulate_event(wheel);
    cx.run_until_parked();
    app.frame(cx);
    assert!(lined("agents-page", cx));
}

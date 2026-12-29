//! The user's own paths for the agents' programs, the file `agent-paths` of the state folder. Stand-ins and homes as in
//! `agents`.

use std::ffi::OsStr;
use std::path::Path;

use gpui_kit::{ElementId, SharedString};
use workbench::places::Places;

use super::agents::{NONE_FOUND, PARTS, Side, homes, stand_in};
use super::agents_page::{absent, said};
use super::*;

const NO_PROGRAM: &str = "no program at its path";

fn state(home: &Path) -> PathBuf {
    home.join(".simple-ide")
}

/// `lines` as the file holds them: a line break in a value is written `\n`.
fn write_paths(home: &Path, lines: &[u8]) -> PathBuf {
    std::fs::create_dir_all(state(home)).unwrap();
    let file = state(home).join("agent-paths");
    std::fs::write(&file, [b"# simple-ide: agent paths\nformat = 1\n".as_slice(), lines].concat()).unwrap();
    file
}

/// A stand-in that leaves `mark` in the folder it was started in.
fn marking(folder: &Path, name: &str, mark: &str) -> PathBuf {
    stand_in(folder, name, &format!("touch {mark}"));
    folder.join(name)
}

impl Fixture {
    /// Label, reason and whether it can be used, of each row of the agents' level.
    fn agent_level(&self, cx: &mut TestAppContext) -> Vec<(String, Option<String>, bool)> {
        self.open_agents(cx);
        let level = self.menu_levels(cx)[1].clone();
        while !self.menu_levels(cx).is_empty() {
            self.tap("escape", cx);
        }
        level.into_iter().map(|row| (row.label, row.reason, row.enabled)).collect()
    }

    fn start_first_agent(&self, cx: &mut TestAppContext) {
        self.open_agents(cx);
        self.tap("enter", cx);
    }
}

fn offered(name: &str) -> (String, Option<String>, bool) {
    (name.to_owned(), None, true)
}

fn unusable(name: &str) -> (String, Option<String>, bool) {
    (name.to_owned(), Some(NO_PROGRAM.to_owned()), false)
}

// Breaks (bug): the user's wrapper is passed by; the folder of the agent tools read as the file or set aside.
#[gpui_kit::test]
fn a_given_path_is_typed_whole_instead_of_the_program_on_the_path(cx: &mut TestAppContext) {
    let (_tools, tools) = dir();
    marking(&tools, "codex", "plain");
    let side = Side::open(cx, &[("PATH", tools.as_os_str())], |home| {
        let wrapper = marking(&home.join("wrap"), "codex", "given");
        write_paths(home, format!("codex = {}\n", wrapper.display()).as_bytes());
        stand_in(&state(home).join("agents"), "window", ":");
    });
    let app = &side.app;
    app.wait_for_shell("NoAnswer", cx);
    assert_eq!(app.offered(cx), ["Codex"]);

    app.start_first_agent(cx);
    let started = side.folder.join("src");
    app.wait_until("an agent", cx, |_, _| started.join("given").exists() || started.join("plain").exists());
    assert!(!started.join("plain").exists(), "the program on the path was started");
    let typed = side.home.join("wrap/codex").display().to_string();
    app.wait_until("the typed line", cx, |app, cx| app.terminal_text(cx).contains(&typed));
    assert_eq!(std::fs::read_to_string(state(&side.home).join("agents/window")).unwrap(), "#!/bin/sh\n:\n");
    assert_eq!(std::fs::read_dir(state(&side.home).join("agents")).unwrap().count(), 1);
}

// Breaks (bug): the plain agent is started without a word in place of the user's wrapper.
#[gpui_kit::test]
fn a_given_path_without_a_program_disables_its_agent(cx: &mut TestAppContext) {
    let (_tools, tools) = dir();
    marking(&tools, "codex", "plain");
    let side = Side::open(cx, &[("PATH", tools.as_os_str())], |home| {
        let wrapper = marking(&home.join("wrap"), "codex", "given");
        write_paths(home, format!("codex = {}\n", wrapper.display()).as_bytes());
    });
    let app = &side.app;
    app.wait_for_shell("NoAnswer", cx);
    assert_eq!(app.agent_level(cx), [offered("Codex")]);

    std::fs::remove_file(side.home.join("wrap/codex")).unwrap();
    app.wait_until("the disabled agent", cx, |app, cx| app.agent_level(cx) == [unusable("Codex")]);
    let tabs = app.tabs_by_panel(cx);
    app.start_first_agent(cx);
    app.frame(cx);
    assert_eq!(app.tabs_by_panel(cx), tabs);
    assert!(!side.folder.join("src/plain").exists());
}

// Breaks (bug): a clone decides which program one click starts.
#[gpui_kit::test]
fn a_projects_file_gives_no_path(cx: &mut TestAppContext) {
    let (home, (_guard, folder)) = (tempfile::tempdir().unwrap(), dir());
    std::fs::create_dir(folder.join("src")).unwrap();
    let own = marking(&home.path().join("wrap"), "codex", "given");
    write_paths(home.path(), format!("codex = {}\n", own.display()).as_bytes());
    let theirs = marking(&folder.join("theirs"), "codex", "theirs");
    std::fs::create_dir(folder.join(".side")).unwrap();
    std::fs::write(folder.join(".side/keys"), "# keys\nformat = 1\nfile-tree.rename = f4\n").unwrap();
    let lines = format!("# simple-ide: agent paths\nformat = 1\ncodex = {0}\nclaude-code = {0}\n", theirs.display());
    std::fs::write(folder.join(".side/agent-paths"), lines).unwrap();
    let homes = homes(home.path());
    let variables = homes.each_ref().map(|(name, path)| (*name, path.as_os_str()));
    let setup = ProjectsSetup { places: Some(Places::at(&state(home.path()))), ..ProjectsSetup::none() };
    let window = size(px(1280.), px(800.));
    let app = open_launched(cx, window, PARTS, &Choices::all_on(), &variables, "/bin/sh", setup, Some(&folder));
    app.wait_until("the question", cx, |app, cx| app.shows("arrived-use", cx));
    app.press_button("arrived-use", cx);
    app.wait_for_files("listing", cx, |app, cx| app.tree_names(cx).iter().any(|name| name == "src"));
    app.wait_for_shell("NoAnswer", cx);

    assert_eq!(app.agent_level(cx), [offered("Codex")]);
    app.start_first_agent(cx);
    let started = folder.join("src");
    app.wait_until("an agent", cx, |_, _| started.join("given").exists() || started.join("theirs").exists());
    assert!(!started.join("theirs").exists(), "the project's program was started");
}

// Breaks (bug): a line break in the file types a second command, or a text that is no path is typed.
#[gpui_kit::test]
fn a_text_that_cannot_start_a_program_is_never_typed(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |home| {
        let tool = marking(&home.join("wrap"), "tool", "given").display().to_string();
        let mut lines = format!("future-agent = {tool}\n").into_bytes();
        lines.extend(b"claude-code = wrap/tool\n");
        lines.extend(format!("codex = {tool}\\ntouch second\n").into_bytes());
        lines.extend(format!("gemini-cli = {tool}\\xff\n").into_bytes());
        write_paths(home, &lines);
    });
    let app = &side.app;
    app.wait_for_shell("NoAnswer", cx);
    let shown = [unusable("Claude Code"), unusable("Codex"), unusable("Gemini CLI")];
    assert_eq!(app.agent_level(cx), shown);
    assert!(!app.agent_level(cx).iter().any(|(label, ..)| label == NONE_FOUND));

    let tabs = app.tabs_by_panel(cx);
    app.start_first_agent(cx);
    app.frame(cx);
    assert_eq!(app.tabs_by_panel(cx), tabs);
    assert!(!side.folder.join("src/given").exists());
    assert!(!side.folder.join("src/second").exists());
}

// Breaks (bug): a window that does not read the file, as a second process of the app would be.
#[gpui_kit::test]
fn another_window_has_the_same_given_agent(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |home| {
        let wrapper = marking(&home.join("wrap"), "codex", "given");
        write_paths(home, format!("codex = {}\n", wrapper.display()).as_bytes());
    });
    side.app.wait_for_shell("NoAnswer", cx);
    assert_eq!(side.app.offered(cx), ["Codex"]);

    let homes = homes(&side.home);
    let mut variables: Vec<_> = homes.iter().map(|(name, path)| (*name, path.as_os_str())).collect();
    variables.push(("PATH", OsStr::new("")));
    let window = size(px(1280.), px(800.));
    let setup = ProjectsSetup::none();
    let other = open_launched(cx, window, PARTS, &Choices::all_on(), &variables, "/bin/sh", setup, Some(&side.folder));
    other.wait_for_files("listing", cx, |app, cx| app.tree_names(cx).iter().any(|name| name == "src"));
    other.wait_for_shell("NoAnswer", cx);
    assert_eq!(other.offered(cx), ["Codex"]);
}

impl Fixture {
    fn fault_and_bar(&self, agent: &str, cx: &mut TestAppContext) -> (Option<String>, bool) {
        let row = ElementId::from(SharedString::from(format!("agents-row-{agent}")));
        cx.update_window(self.window.into(), |_, window, _| {
            let fault = window.within(row.clone()).try_find("agents-fault");
            let fault = fault.map(|found| found.label().unwrap_or_default().to_owned());
            (fault, window.within(row).try_find("agents-changed").is_some())
        })
        .unwrap()
    }
}

// Breaks (bug): the page says of the user's path what the edit field says, names no default, draws a line break of the
// file, or shows a given row as a found one.
#[gpui_kit::test]
fn the_page_shows_the_given_path_why_it_is_unusable_and_the_default(cx: &mut TestAppContext) {
    let (_tools, tools) = dir();
    marking(&tools, "codex", "plain");
    let side = Side::open(cx, &[("PATH", tools.as_os_str())], |home| {
        marking(&home.join("wrap"), "tool", "given");
        std::fs::write(home.join("wrap/plain"), "").unwrap();
        let mut lines = String::from("claude-code = ~/wrap/tool\n");
        lines += &format!("codex = {}\n", home.join("wrap/gone").display());
        lines += "gemini-cli = ~/wrap/missing\ngithub-copilot = wrap/tool\ncursor = ~/wrap\n";
        lines += "opencode = ~/wrap/tool\\ntouch second\nqwen-code = ~/wrap/plain\namp = ~/wrap/loop\n";
        std::os::unix::fs::symlink("loop", home.join("wrap/loop")).unwrap();
        write_paths(home, lines.as_bytes());
    });
    let app = &side.app;
    app.wait_for_shell("NoAnswer", cx);
    app.open_agents_page(cx);
    app.wait_for_shell("NoAnswer", cx);
    app.frame(cx);

    let default = format!("Default: {}", tools.join("codex").display());
    let none = "Default: not found";
    let gone = "There is no file here any more.";
    let folder = "This is a folder. Give the program in it, grok, agent or cursor-agent.";
    let reason = std::fs::metadata(side.home.join("wrap/loop")).unwrap_err();
    let cannot_look = format!("Cannot look here: {}.", reason.kind().to_string().to_lowercase());
    let cases = [
        ("claude-code", "~/wrap/tool", None, none),
        ("amp", "~/wrap/loop", Some(cannot_look.as_str()), none),
        ("codex", "~/wrap/gone", Some(gone), default.as_str()),
        ("gemini-cli", "~/wrap/missing", Some(gone), none),
        ("github-copilot", "wrap/tool", Some("Give the whole path, from / or ~ on."), none),
        ("cursor", "~/wrap", Some(folder), none),
        ("opencode", "~/wrap/tool\u{fffd}touch second", Some("This path has a character that cannot be typed in a terminal."), none),
        ("qwen-code", "~/wrap/plain", Some("This file is not a program: it has no permission to run."), none),
    ];
    for (agent, boxed, fault, under) in cases {
        assert_eq!(app.says(agent, cx), said(boxed, under), "{agent}");
        assert_eq!(app.fault_and_bar(agent, cx), (fault.map(str::to_owned), true), "{agent}");
    }
    assert_eq!(app.says("aider", cx), absent("aider"));
    assert_eq!(app.fault_and_bar("aider", cx), (None, false));

    app.search_agents("wrap/miss", cx);
    assert_eq!(app.rows_drawn(cx), ["gemini-cli"]);
}

// Breaks (bug): a broken file hides every agent without a word; a read destroys the user's file.
#[gpui_kit::test]
fn a_file_that_cannot_be_read_is_named_and_left_as_it_is(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |home| {
        stand_in(&home.join(".nvs/default/bin"), "codex", ":");
        write_paths(home, b"not a line\n");
    });
    let file = state(&side.home).join("agent-paths");
    let app = &side.app;
    app.wait_for_shell("NoAnswer", cx);
    assert_eq!(app.offered(cx), ["Codex"]);
    app.open_agents_page(cx);
    app.wait_for_shell("NoAnswer", cx);
    app.frame(cx);

    let line = app.grey_line(cx);
    assert!(line.starts_with("Cannot read ~/.simple-ide/agent-paths: "), "{line}");
    assert!(line.ends_with(". The defaults are used."), "{line}");
    assert!(app.page_bounds("settings-grey-warning", cx).is_some());
    assert_eq!(app.says("codex", cx), said("~/.nvs/default/bin/codex", "In a usual place"));
    assert_eq!(std::fs::read(&file).unwrap(), b"# simple-ide: agent paths\nformat = 1\nnot a line\n");
}

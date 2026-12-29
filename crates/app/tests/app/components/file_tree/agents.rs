//! "Open with Agent" in the tree's menu. The agents are stand-ins in a temporary home, and a shell that is asked for
//! its `PATH` is `/bin/bash` with the start file the test wrote there.

use std::ffi::OsStr;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::time::Duration;

use contract::Component;
use gpui_kit::{Pixels, Size, VisualTestContext};
use ::terminal::lookup::{ProgramName, Step};

use super::folder_menu::OWN;
use super::*;

pub(super) const PARTS: &[Component] = &[file_tree_component::COMPONENT, terminal_component::COMPONENT];
pub(super) const NONE_FOUND: &str = "No agent found";
/// A variable of every window's facts here: a real agent of this computer would join the exact lists the tests expect.
const NO_SYSTEM_FOLDERS: (&str, &str) = ("SIMPLE_IDE_NO_SYSTEM_FOLDERS", "1");

pub(super) fn stand_in(folder: &Path, name: &str, script: &str) {
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(folder.join(name), format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(folder.join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// `HOME` and the four `XDG_*_HOME`, all inside `home`, and no folder of the real system.
pub(super) fn homes(home: &Path) -> [(&'static str, PathBuf); 6] {
    let xdg = |kind: &str| home.join("xdg").join(kind);
    [
        ("HOME", home.to_path_buf()),
        ("XDG_CONFIG_HOME", xdg("config")),
        ("XDG_DATA_HOME", xdg("data")),
        ("XDG_STATE_HOME", xdg("state")),
        ("XDG_CACHE_HOME", xdg("cache")),
        (NO_SYSTEM_FOLDERS.0, NO_SYSTEM_FOLDERS.1.into()),
    ]
}

/// A window on a project with the folder `src`, its facts holding a temporary home, the four XDG homes and `more`.
pub(super) struct Side {
    pub(super) app: Fixture,
    pub(super) folder: PathBuf,
    pub(super) home: PathBuf,
    _dirs: [tempfile::TempDir; 2],
}

impl Side {
    pub(super) fn open(cx: &mut TestAppContext, more: &[(&str, &OsStr)], prepare: impl FnOnce(&Path)) -> Side {
        Side::open_sized(cx, size(px(1280.), px(800.)), more, prepare)
    }

    pub(super) fn open_sized(
        cx: &mut TestAppContext,
        window: Size<Pixels>,
        more: &[(&str, &OsStr)],
        prepare: impl FnOnce(&Path),
    ) -> Side {
        let side = Side::launched(cx, window, more, prepare, true);
        side.app.wait_for_files("listing", cx, |app, cx| app.tree(cx, TreeView::lines).iter().any(|line| line == "src"));
        side
    }

    /// The start screen: no project, so no tree and no question to the shell yet.
    pub(super) fn open_without_project(cx: &mut TestAppContext, more: &[(&str, &OsStr)], prepare: impl FnOnce(&Path)) -> Side {
        Side::launched(cx, size(px(1280.), px(800.)), more, prepare, false)
    }

    fn launched(
        cx: &mut TestAppContext,
        window: Size<Pixels>,
        more: &[(&str, &OsStr)],
        prepare: impl FnOnce(&Path),
        with_project: bool,
    ) -> Side {
        let ((guard, folder), (home_guard, home)) = (dir(), dir());
        std::fs::create_dir(folder.join("src")).unwrap();
        prepare(&home);
        let homes = homes(&home);
        let mut variables: Vec<_> = homes.iter().map(|(name, path)| (*name, path.as_os_str())).collect();
        variables.extend_from_slice(more);
        let project = with_project.then_some(folder.as_path());
        let app = open_launched(cx, window, PARTS, &Choices::all_on(), &variables, "/bin/sh", ProjectsSetup::none(), project);
        Side { app, folder, home, _dirs: [guard, home_guard] }
    }

    /// The same without `HOME` in the facts.
    fn open_homeless(cx: &mut TestAppContext, variables: &[(&str, &OsStr)]) -> (tempfile::TempDir, Fixture) {
        let (guard, folder) = dir();
        std::fs::create_dir(folder.join("src")).unwrap();
        let window = size(px(1280.), px(800.));
        let app = open_launched(cx, window, PARTS, &Choices::all_on(), variables, "/bin/sh", ProjectsSetup::none(), Some(&folder));
        app.wait_for_files("listing", cx, |app, cx| app.tree(cx, TreeView::lines).iter().any(|line| line == "src"));
        (guard, app)
    }
}

impl Fixture {
    fn with_tree<R>(&self, cx: &mut TestAppContext, read: impl FnOnce(&TreeView, &gpui_kit::App) -> R) -> R {
        cx.update(|cx| read(self.tree_view(cx).expect("a tree").read(cx), cx))
    }

    /// The agents of the next menu of `src`; the menu is closed again.
    pub(super) fn offered(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.open_agents(cx);
        let offered = self.menu_labels(1, cx);
        while !self.menu_levels(cx).is_empty() {
            self.tap("escape", cx);
        }
        offered
    }

    pub(super) fn open_agents(&self, cx: &mut TestAppContext) {
        self.right_click_row("src", cx);
        for key in ["down", "down", "down", "down", "right"] {
            self.tap(key, cx);
        }
    }

    pub(super) fn agent_shell(&self, cx: &mut TestAppContext) -> String {
        self.with_tree(cx, TreeView::agent_shell)
    }

    pub(super) fn wait_for_shell(&self, state: &str, cx: &mut TestAppContext) {
        self.wait_until("the shell's answer", cx, |app, cx| app.agent_shell(cx) == state);
        cx.run_until_parked();
    }
}

// Breaks (bug): the row is missing with no agent, its level is empty or usable, or the acts of the rows under it move.
#[gpui_kit::test]
fn with_no_agent_the_row_says_so_and_cannot_be_used(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |_| {});
    let app = &side.app;
    app.right_click_row("src", cx);
    assert_eq!(app.menu_labels(0, cx), OWN);
    assert_eq!(OWN[2..5], ["Open in Terminal", "Open with Agent", "Copy"]);
    app.tap("escape", cx);
    app.open_agents(cx);
    let level = app.menu_levels(cx)[1].clone();
    assert_eq!(level.iter().map(|row| (row.label.as_str(), row.enabled)).collect::<Vec<_>>(), [(NONE_FOUND, false)]);
    while !app.menu_levels(cx).is_empty() {
        app.tap("escape", cx);
    }

    app.right_click_row("src", cx);
    for _ in 0..7 {
        app.tap("down", cx);
    }
    app.tap("enter", cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("src"), "Copy Name, below the agents' row, acts as it says");
}

// Breaks (bug): the usual folders do not reach the menu, it offers one that is not installed, or the agent starts in
// another folder or not at all.
#[gpui_kit::test]
fn an_installed_agent_starts_in_a_terminal_of_the_folder(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |_| {});
    let app = &side.app;
    assert_eq!(app.offered(cx), [NONE_FOUND]);

    stand_in(&side.home.join(".nvs/default/bin"), "codex", "pwd > started");
    app.wait_until("the agent in the next menu", cx, |app, cx| app.offered(cx) != [NONE_FOUND]);
    app.open_agents(cx);
    assert_eq!(app.menu_labels(1, cx), ["Codex"]);
    app.tap("enter", cx);
    app.wait_until("the agent", cx, |_, _| side.folder.join("src/started").exists());

    // A folder made meanwhile adds a row above.
    std::fs::create_dir(side.folder.join("a-new")).unwrap();
    app.wait_until("the new folder in the tree", cx, |app, cx| {
        app.frame(cx);
        app.tree(cx, TreeView::lines).iter().any(|line| line == "a-new")
    });
    app.right_click_row("src", cx);
    for _ in 0..7 {
        app.tap("down", cx);
    }
    app.tap("enter", cx);
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("src"), "the rows below act as they say");
}

// Breaks (bug): the shell's answer is not used, so a start from the desktop differs from a start from a shell.
#[gpui_kit::test]
fn an_agent_on_the_path_of_the_shell_is_typed_by_its_name(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[("SHELL", OsStr::new("/bin/bash"))], |home| {
        stand_in(&home.join("tools"), "gemini", ":");
        std::fs::write(home.join(".bashrc"), "PATH=\"$HOME/tools\"; export PATH\n").unwrap();
    });
    let app = &side.app;
    app.wait_for_shell("Answered", cx);
    assert_eq!(app.with_tree(cx, TreeView::agent_rows), [("gemini-cli", Step::ShellPath, "gemini".to_string())]);
    assert_eq!(app.offered(cx), ["Gemini CLI"]);
}

// Breaks (bug): the user's start files run at every click or at every project.
#[gpui_kit::test]
fn the_shell_is_started_once_for_a_window(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[("SHELL", OsStr::new("/bin/bash"))], |home| {
        std::fs::write(home.join(".bashrc"), "echo started >> \"$HOME/starts\"; export PATH\n").unwrap();
    });
    let app = &side.app;
    app.wait_for_shell("Answered", cx);
    for _ in 0..3 {
        app.offered(cx);
    }
    let (_other, other) = dir();
    std::fs::create_dir(other.join("src")).unwrap();
    app.take(&other, ::frame::test_support::Origin::ByUser, cx);
    app.wait_for_files("the other project", cx, |app, cx| app.tree(cx, TreeView::lines) == ["src"]);
    app.offered(cx);
    // A second question would be on its way for a moment.
    std::thread::sleep(Duration::from_millis(300));
    cx.run_until_parked();
    assert_eq!(app.agent_shell(cx), "Answered");
    assert_eq!(std::fs::read_to_string(side.home.join("starts")).unwrap(), "started\n");
}

// Breaks (bug): a shell is started in the real home, or without a shell nothing is found.
#[gpui_kit::test]
fn without_a_home_no_shell_is_started(cx: &mut TestAppContext) {
    let (_tools, tools) = dir();
    stand_in(&tools, "codex", ":");
    stand_in(&tools, "stand-in-shell", &format!("touch '{}'", tools.join("asked").display()));
    let shell = tools.join("stand-in-shell");
    let variables = [("SHELL", shell.as_os_str()), ("PATH", tools.as_os_str()), (NO_SYSTEM_FOLDERS.0, OsStr::new(NO_SYSTEM_FOLDERS.1))];
    let (_guard, app) = Side::open_homeless(cx, &variables);
    app.wait_for_shell("NotAsked", cx);
    assert_eq!(app.offered(cx), ["Codex"]);
    assert!(!tools.join("asked").exists());
}

// Breaks (bug): the menu waits for the shell, or the question holds a worker of the executor.
#[gpui_kit::test]
fn the_menu_opens_while_the_shell_is_still_asked(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[("SHELL", OsStr::new("/bin/bash"))], |home| {
        stand_in(&home.join(".local/bin"), "codex", ":");
        stand_in(&home.join("tools"), "gemini", ":");
        let held = "for _ in {1..100}; do [ -e \"$HOME/answer\" ] && break; sleep 0.05; done";
        std::fs::write(home.join(".bashrc"), format!("{held}\nPATH=\"$HOME/tools\"; export PATH\n")).unwrap();
    });
    let app = &side.app;
    assert_eq!(app.offered(cx), ["Codex"]);
    assert_eq!(app.agent_shell(cx), "Asking");
    std::fs::write(side.home.join("answer"), "").unwrap();
    app.wait_for_shell("Answered", cx);
    assert_eq!(app.offered(cx), ["Codex", "Gemini CLI"]);
}

struct Facts {
    home: Option<PathBuf>,
    readable: bool,
}

impl contract::LaunchFacts for Facts {
    fn helper(&self, _name: &str) -> PathBuf {
        PathBuf::new()
    }

    fn var(&self, name: &str) -> Option<std::ffi::OsString> {
        match name {
            "HOME" => self.home.clone().map(PathBuf::into_os_string),
            "SHELL" => Some("/bin/bash".into()),
            _ => None,
        }
    }

    fn vars(&self) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
        assert!(self.readable, "the thread that asks ends without an answer");
        self.var("HOME").map(|home| ("HOME".into(), home)).into_iter().collect()
    }
}

/// What a holder of its own shows of the question: at once, and at each change until it has ended.
fn asked(facts: Facts, cx: &mut TestAppContext) -> Vec<(String, Vec<&'static str>)> {
    // The thread that asks is not the scheduler's.
    cx.executor().allow_parking();
    let seen = cx.update(|cx| file_tree_component::test_support::asked_shell(std::sync::Arc::new(facts), cx));
    let started = std::time::Instant::now();
    while seen().last().is_some_and(|(state, _)| state == "Asking") && started.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(10));
        cx.run_until_parked();
    }
    cx.run_until_parked();
    seen()
}

// Breaks (bug): a question whose thread ends early stays "asked" for the rest of the run.
#[gpui_kit::test]
fn a_question_that_ends_without_an_answer_is_no_answer(cx: &mut TestAppContext) {
    let (_home, home) = dir();
    let seen = asked(Facts { home: Some(home), readable: false }, cx);
    assert_eq!(seen.last().expect("a note").0, "NoAnswer");
}

// Breaks (bug): a row says "Not found" for a moment between "Looking…" and the program that the shell's `PATH` has.
#[gpui_kit::test]
fn the_question_ends_together_with_the_rows_its_answer_gives(cx: &mut TestAppContext) {
    let (_home, home) = dir();
    stand_in(&home.join("tools"), "gemini", ":");
    std::fs::write(home.join(".bashrc"), "PATH=\"$HOME/tools\"; export PATH\n").unwrap();
    let seen = asked(Facts { home: Some(home), readable: true }, cx);
    assert_eq!(seen.last().expect("a note").0, "Answered");
    let ended = seen.iter().filter(|(state, _)| state != "Asking");
    assert!(ended.clone().all(|(_, found)| found.contains(&"gemini-cli")), "{seen:?}");
}

// Breaks (bug): the page says that the shell is asked where none is.
#[gpui_kit::test]
fn where_no_shell_is_asked_no_question_is_entered(cx: &mut TestAppContext) {
    let seen = asked(Facts { home: None, readable: true }, cx);
    assert!(seen.iter().all(|(state, _)| state == "NotAsked"), "{seen:?}");
}

// Breaks: a name that breaks the typed line, a row that moved, or a name anybody's program may have that counts
// everywhere.
#[test]
fn the_table_holds_nine_agents_in_their_order() {
    let known = file_tree_component::test_support::known();
    let ids: Vec<_> = known.iter().map(|(id, ..)| *id).collect();
    assert_eq!(ids, ["claude-code", "codex", "gemini-cli", "github-copilot", "cursor", "opencode", "qwen-code", "amp", "aider"]);
    for (_, _, programs) in &known {
        assert!(!programs.is_empty());
        for program in *programs {
            assert!(ProgramName::parse(program.name).is_some(), "{}", program.name);
            assert_eq!(!program.only_in.is_empty(), program.name == "agent", "{}", program.name);
        }
    }
}

// Breaks (bug): anybody's `agent` is offered as Cursor, or Cursor is missed or started under an older name.
#[gpui_kit::test]
fn cursor_is_found_under_its_names(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |home| stand_in(&home.join(".local/bin"), "agent", ":"));
    let app = &side.app;
    app.wait_for_shell("NoAnswer", cx);
    assert_eq!(app.offered(cx), [NONE_FOUND]);

    let found = |folder: &str, name: &str| ("cursor", Step::Usual, side.home.join(folder).join(name).display().to_string());
    let wait_for = |folder: &str, name: &str, cx: &mut TestAppContext| {
        stand_in(&side.home.join(folder), name, ":");
        app.wait_until(name, cx, |app, cx| {
            app.offered(cx);
            app.with_tree(cx, TreeView::agent_rows) == [found(folder, name)]
        });
    };
    wait_for(".grok/bin", "agent", cx);
    std::fs::remove_file(side.home.join(".grok/bin/agent")).unwrap();
    wait_for(".local/bin", "cursor-agent", cx);
    wait_for(".local/bin", "grok", cx);
}

// Breaks (bug): a program installed from another window's terminal is missing until the second menu.
#[gpui_kit::test]
fn an_agent_installed_while_the_window_was_away_is_in_the_first_menu(cx: &mut TestAppContext) {
    let side = Side::open(cx, &[], |_| {});
    let app = &side.app;
    // The default stand-in shell of the tests cannot be started.
    app.wait_for_shell("NoAnswer", cx);
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.frame(cx);
    VisualTestContext::from_window(app.window.into(), cx).deactivate_window();
    stand_in(&side.home.join(".local/bin"), "codex", ":");
    cx.update_window(app.window.into(), |_, window, _| window.activate_window()).unwrap();
    app.frame(cx);
    cx.run_until_parked();
    assert_eq!(app.offered(cx), ["Codex"]);
}

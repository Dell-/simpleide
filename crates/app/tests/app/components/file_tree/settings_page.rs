//! The page "File Tree" of Settings: the two lists as the user edits them, and what the tree makes of it.

use ::frame::test_support::{bottom_line, open_settings};
use file_tree_component::test_support::page_lines;

use super::kept::{close, window};
use super::*;

const PROJECT: &str = "settings-side-project";
const GLOBAL: &str = "settings-side-global";
const INITIAL: [&str; 14] = [
    ".cursor",
    ".DS_Store",
    ".fleet",
    ".git",
    ".hg",
    ".idea",
    ".jj",
    ".side",
    ".svn",
    ".vs",
    ".vscode",
    ".windsurf",
    ".zed",
    "Thumbs.db",
];

struct Edited {
    app: Fixture,
    home: tempfile::TempDir,
    folder: PathBuf,
    _guard: tempfile::TempDir,
}

fn lines(file: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    text.lines().filter(|line| !line.starts_with('#') && !line.starts_with("format")).map(str::to_string).collect()
}

fn show_page(app: &Fixture, cx: &mut TestAppContext) {
    cx.update_window(app.window.into(), |_, window, cx| open_settings(window, cx)).unwrap();
    app.frame(cx);
    app.click("settings-nav-page-file-tree", cx);
    app.frame(cx);
}

impl Edited {
    fn open(cx: &mut TestAppContext) -> Self {
        let (_guard, folder) = dir();
        std::fs::create_dir_all(folder.join(".git")).unwrap();
        std::fs::create_dir_all(folder.join("target")).unwrap();
        std::fs::write(folder.join("a.log"), "").unwrap();
        let home = tempfile::tempdir().unwrap();
        let app = window(cx, home.path(), &folder);
        app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == ["target", "a.log"]);
        show_page(&app, cx);
        Self { app, home, folder, _guard }
    }

    fn click(&self, id: &'static str, cx: &mut TestAppContext) {
        self.app.click(id, cx);
        self.app.frame(cx);
    }

    /// Turns the wheel over the list; below zero goes down.
    fn scroll(&self, by: f32, cx: &mut TestAppContext) {
        let turn = gpui_kit::ScrollEvent {
            position: gpui_kit::point(px(800.), px(450.)),
            delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(by))),
            ..Default::default()
        };
        cx.update_window(self.app.window.into(), |_, window, cx| {
            window.dispatch_event(gpui_kit::PlatformInput::Scroll(turn), cx);
        })
        .unwrap();
        self.app.frame(cx);
    }

    fn page(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.update(|cx| page_lines(cx)).expect("the page")
    }

    /// Without the switches.
    fn list(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.page(cx).split_off(2)
    }

    fn said(&self, cx: &mut TestAppContext) -> Vec<String> {
        cx.update_window(self.app.window.into(), |_, window, cx| bottom_line(window, cx)).unwrap()
    }

    fn add(&self, text: &str, cx: &mut TestAppContext) {
        self.click("tree-list-add", cx);
        self.app.type_into_bar(text, cx);
        self.app.press_key("enter", cx);
        self.app.frame(cx);
    }

    fn global(&self) -> PathBuf {
        self.home.path().join(".simple-ide/hidden")
    }

    fn own(&self) -> PathBuf {
        self.folder.join(".side/hidden")
    }

    fn wait_lines(&self, file: &Path, expected: &[&str], cx: &mut TestAppContext) {
        self.app.wait_for_files("the list saved", cx, |_, _| file.exists() && lines(file) == expected);
    }

    fn names(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.app.tree_names(cx).into_iter().filter(|name| name != ".side").collect()
    }
}

fn all(rows: &[&str]) -> Vec<String> {
    rows.iter().map(|row| row.to_string()).collect()
}

/// The line that says which initial names the global list knows.
const DEFAULTS: &str = "defaults = 2";

/// The initial rows as the page tells them.
fn initial() -> impl Iterator<Item = String> {
    INITIAL.iter().map(|name| format!("{name} | in any folder"))
}

// Breaks (bug): an initial name cannot be taken away or is back after a restart; the tree waits for one; Undo is missing.
#[gpui_kit::test]
fn a_name_goes_off_the_global_list_for_good_and_undo_brings_it_back(cx: &mut TestAppContext) {
    let edited = Edited::open(cx);
    let mut rows = all(&["[Hidden files]"]);
    rows.extend(initial());
    assert_eq!(edited.list(cx), rows);

    edited.click("tree-list-own-.git", cx);
    assert_eq!(edited.names(cx), [".git", "target", "a.log"]);
    assert_eq!(edited.said(cx)[0], ".git is off the list.");
    edited.click("settings-undo", cx);
    assert_eq!(edited.names(cx), ["target", "a.log"]);
    edited.click("tree-list-own-.git", cx);
    let mut left: Vec<String> = INITIAL.iter().filter(|name| **name != ".git").map(|name| format!("hide = {name}")).collect();
    left.sort();
    left.push(DEFAULTS.to_owned());
    edited.wait_lines(&edited.global(), &left.iter().map(String::as_str).collect::<Vec<_>>(), cx);
    assert!(!edited.own().exists(), "the project is left alone");

    let Edited { app, home, folder, _guard } = edited;
    close(app, cx);
    let second = window(cx, home.path(), &folder);
    second.wait_for_files("the edited list", cx, |a, cx| a.tree_names(cx).contains(&".git".to_string()));
}

// Breaks (bug): a list saved before `.side` was an initial name shows `.side` for ever, or takes it back each time.
#[gpui_kit::test]
fn a_list_saved_by_an_older_version_gets_the_later_names_once(cx: &mut TestAppContext) {
    let Edited { app, home, folder, _guard } = Edited::open(cx);
    let global = home.path().join(".simple-ide/hidden");
    close(app, cx);
    let old = [".DS_Store", ".git", ".hg", ".jj", ".svn", "Thumbs.db", "mine"].map(|name| format!("hide = {name}\n"));
    std::fs::create_dir_all(global.parent().unwrap()).unwrap();
    std::fs::write(&global, format!("# simple-ide: what the file tree hides\nformat = 1\n{}", old.concat())).unwrap();
    std::fs::create_dir_all(folder.join(".vscode")).unwrap();

    let app = window(cx, home.path(), &folder);
    app.wait_for_files("the later names", cx, |a, cx| a.tree_names(cx) == ["target", "a.log"]);
    show_page(&app, cx);
    let edited = Edited { app, home, folder, _guard };
    edited.click("tree-list-own-.vscode", cx);
    let mut left: Vec<String> = INITIAL.iter().filter(|name| **name != ".vscode").map(|name| format!("hide = {name}")).collect();
    left.push("hide = mine".to_owned());
    left.sort();
    left.push(DEFAULTS.to_owned());
    edited.wait_lines(&global, &left.iter().map(String::as_str).collect::<Vec<_>>(), cx);

    let Edited { app, home, folder, _guard } = edited;
    close(app, cx);
    let second = window(cx, home.path(), &folder);
    second.wait_for_files("the name stays off", cx, |a, cx| a.tree_names(cx) == [".vscode", "target", "a.log"]);
}

// Breaks (bug): an emptied list is taken for a missing one, and the initial names are back.
#[gpui_kit::test]
fn an_empty_list_stays_empty_and_the_reset_brings_the_initial_one(cx: &mut TestAppContext) {
    let edited = Edited::open(cx);
    for id in INITIAL {
        let id: &'static str = Box::leak(format!("tree-list-own-{id}").into_boxed_str());
        edited.click(id, cx);
    }
    assert_eq!(edited.list(cx), all(&["[Hidden files]", "Nothing is hidden."]));
    edited.app.wait_for_files("saved", cx, |_, _| edited.global().exists() && lines(&edited.global()) == [DEFAULTS]);

    edited.click("tree-list-reset", cx);
    let asked = edited.page(cx);
    assert!(asked.contains(&"Reset the hidden files to the defaults?".to_string()), "{asked:?}");
    assert!(asked.last().unwrap().starts_with("Comes back: .git, "), "{asked:?}");
    edited.click("tree-reset-yes", cx);
    assert_eq!(edited.list(cx).len(), 1 + INITIAL.len());
    assert_eq!(edited.names(cx), ["target", "a.log"]);
}

// Breaks (bug): a rule cannot be added, a wrong or a second one is taken, or the refusal has no reason.
#[gpui_kit::test]
fn a_rule_is_added_and_a_wrong_one_is_refused_with_the_reason(cx: &mut TestAppContext) {
    let edited = Edited::open(cx);
    edited.add("*.log", cx);
    assert_eq!(edited.names(cx), ["target"]);
    assert_eq!(edited.said(cx)[0], "*.log is hidden.");

    for (text, why) in [
        ("*.log", "refused: *.log is on the list already."),
        ("../x", "refused: A path starts at the project's folder and has no “.”, “..” or empty part."),
        ("", "refused: Type a name, a path or a pattern."),
    ] {
        edited.add(text, cx);
        assert_eq!(edited.page(cx).last().map(String::as_str), Some(why), "{text}");
        edited.click("tree-add-cancel", cx);
    }

    // An exception from the wider rule.
    edited.click("tree-list-add", cx);
    edited.app.type_into_bar("/a.log", cx);
    edited.click("tree-add-shown", cx);
    edited.click("tree-add-save", cx);
    assert_eq!(edited.names(cx), ["target", "a.log"]);
    let rows = edited.list(cx);
    assert!(rows.contains(&"/a.log | always shown".to_string()), "a path says it itself: {rows:?}");
    assert!(rows.contains(&"*.log".to_string()), "a pattern says it itself: {rows:?}");
}

// Breaks (bug): what a project takes away is taken from every project, or cannot be put back there.
#[gpui_kit::test]
fn a_project_removes_a_global_name_for_itself_alone(cx: &mut TestAppContext) {
    let edited = Edited::open(cx);
    edited.add("target", cx);
    edited.app.wait_for_files("saved", cx, |_, _| lines(&edited.global()).contains(&"hide = target".to_string()));
    let before = std::fs::read(edited.global()).unwrap();

    edited.click(PROJECT, cx);
    edited.scroll(-2000., cx);
    edited.click("tree-list-global-target", cx);
    edited.wait_lines(&edited.own(), &["removed = target"], cx);
    assert_eq!(edited.names(cx), ["target", "a.log"]);
    assert_eq!(std::fs::read(edited.global()).unwrap(), before, "Global keeps its bytes");
    let name = edited.folder.file_name().unwrap().to_string_lossy().into_owned();
    let removed = format!("target | Removed in {name}: shown here. Global keeps it.");
    assert!(edited.list(cx).contains(&removed), "{:?}", edited.list(cx));

    edited.click(GLOBAL, cx);
    assert!(edited.list(cx).contains(&format!("target | in any folder, removed in {name}")), "{:?}", edited.list(cx));
    edited.click(PROJECT, cx);
    edited.scroll(-2000., cx);
    edited.click("tree-list-global-target", cx);
    edited.wait_lines(&edited.own(), &[], cx);
    assert_eq!(edited.names(cx), ["a.log"]);
}

// Breaks (bug): a switch does nothing until a restart, or the project's one does not cover Global's.
#[gpui_kit::test]
fn the_switches_act_at_once_and_the_projects_go_first(cx: &mut TestAppContext) {
    let edited = Edited::open(cx);
    edited.click("tree-everything", cx);
    assert_eq!(edited.names(cx), [".git", "target", "a.log"]);
    edited.click(PROJECT, cx);
    edited.click("tree-everything", cx);
    assert_eq!(edited.names(cx), ["target", "a.log"]);
    assert_eq!(edited.page(cx)[0], "Show everything: false (Global: true)");
    edited.wait_lines(&edited.own(), &["show-everything = off"], cx);
    edited.click("tree-everything-reset", cx);
    assert_eq!(edited.names(cx), [".git", "target", "a.log"]);
    assert_eq!(edited.page(cx)[0], "Show everything: true");
}

// Breaks (bug): the list of the page is not searched, or a search that finds nothing leaves an empty page.
#[gpui_kit::test]
fn the_search_leaves_the_rows_that_match(cx: &mut TestAppContext) {
    let edited = Edited::open(cx);
    edited.click("settings-search", cx);
    edited.app.type_into_bar("thumbs", cx);
    assert_eq!(edited.page(cx), all(&["[Hidden files]", "Thumbs.db | in any folder"]));
}

// Breaks (bug): a change of the user's list takes a newer version's lines out of it.
#[gpui_kit::test]
fn the_global_list_keeps_the_lines_of_a_newer_version(cx: &mut TestAppContext) {
    let edited = Edited::open(cx);
    edited.add("target", cx);
    edited.app.wait_for_files("saved", cx, |_, _| edited.global().exists());
    std::fs::write(edited.global(), "format = 1\nhide = target\nnested = on\n").unwrap();
    edited.add("*.log", cx);
    edited.app.wait_for_files("kept", cx, |_, _| {
        let lines = lines(&edited.global());
        lines.contains(&"nested = on".to_string()) && lines.contains(&"hide = *.log".to_string())
    });
}

// Breaks (bug): the page says that a rule is hidden while an own row of the project still shows it.
#[gpui_kit::test]
fn a_removed_global_rule_added_as_hidden_goes_before_no_own_exception(cx: &mut TestAppContext) {
    let edited = Edited::open(cx);
    edited.add("target", cx);
    edited.click(PROJECT, cx);
    edited.scroll(-2000., cx);
    edited.click("tree-list-global-target", cx);
    edited.scroll(2000., cx);
    edited.click("tree-list-add", cx);
    edited.app.type_into_bar("target", cx);
    edited.click("tree-add-shown", cx);
    edited.click("tree-add-save", cx);
    edited.add("target", cx);
    assert_eq!(edited.names(cx), ["a.log"]);
}

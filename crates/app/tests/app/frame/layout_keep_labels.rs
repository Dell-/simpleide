//! A kept layout brings its tabs back under their names: the label lines of the kept file, the `restore` of a kind
//! and Terminal's names. Each test has a home of its own.

use std::ffi::OsStr;

use contract::{Component, Opening};

use super::layout_keep::ALL;
use super::*;

pub(super) const RT: &[Component] = &[RKIND, TKIND];

pub(super) fn open_shell(
    cx: &mut TestAppContext,
    components: &'static [Component],
    state: &Path,
    shell: &str,
    folder: &Path,
) -> Fixture {
    cx.run_until_parked();
    accept(state, folder);
    let variables = [("HOME", state.as_os_str())];
    open_with_variables(cx, components, &variables, shell, folder)
}

pub(super) fn open_with_variables(
    cx: &mut TestAppContext,
    components: &'static [Component],
    variables: &[(&str, &OsStr)],
    shell: &str,
    folder: &Path,
) -> Fixture {
    let window = size(px(1280.), px(800.));
    let app = open_launched(cx, window, components, &Choices::all_on(), variables, shell, ProjectsSetup::none(), Some(folder));
    app.settle_layout(cx);
    app
}

pub(super) fn open_in(
    cx: &mut TestAppContext,
    components: &'static [Component],
    state: &Path,
    folder: &Path,
) -> Fixture {
    open_shell(cx, components, state, "/bin/sh", folder)
}

/// Where the layout of `folder` is kept.
pub(crate) fn kept_file(folder: &Path) -> PathBuf {
    folder.join(".side/layout")
}

/// The kept layout as the words of its lines, without the header.
pub(crate) fn kept_text(folder: &Path) -> String {
    let text = std::fs::read_to_string(kept_file(folder)).unwrap();
    let body = text.split_once("format = 1\n").expect("a format line").1;
    body.lines().map(|line| line.replacen(" = ", " ", 1) + "\n").collect()
}

/// Puts `text`, words as in `kept_text`, where the layout of `folder` is kept.
pub(crate) fn seed(folder: &Path, text: &str) -> PathBuf {
    let lines = text.lines().map(|line| line.replacen(' ', " = ", 1) + "\n");
    seed_bytes(folder, format!("# a layout\nformat = 1\n{}", lines.collect::<String>()).as_bytes())
}

pub(crate) fn seed_bytes(folder: &Path, bytes: &[u8]) -> PathBuf {
    let file = kept_file(folder);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, bytes).unwrap();
    file
}

/// Puts `text` where an older build with the home `home` kept the layout of `folder`.
pub(crate) fn seed_older(home: &Path, folder: &Path, text: &str) -> PathBuf {
    let variable = |name: &str| (name == "HOME").then(|| home.into());
    let file = workbench::private_file::folder_file(&variable, "layouts", folder).unwrap();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, text).unwrap();
    file
}

impl Fixture {
    /// Draws, so that the layout is kept, and lets the write end.
    pub(crate) fn settle_layout(&self, cx: &mut TestAppContext) {
        cx.run_until_parked();
        self.frame(cx);
        cx.run_until_parked();
    }

    /// One more item of a test kind, by the strip's icon or the panel's "+".
    pub(super) fn add(&self, kind: &str, cx: &mut TestAppContext) {
        let (more, first) = (format!("new-{kind}"), format!("kind-{kind}"));
        let id = if self.shows(gpui_kit::SharedString::from(more.clone()), cx) { more } else { first };
        self.click(gpui_kit::SharedString::from(id), cx);
        self.settle_layout(cx);
    }

    pub(super) fn tabs_by_panel(&self, cx: &mut TestAppContext) -> Vec<Vec<String>> {
        self.panels(cx).into_iter().map(|panel| panel.tabs).collect()
    }

    /// The open folder goes and `folder` is chosen in the same window.
    pub(super) fn go_to(&self, folder: &Path, cx: &mut TestAppContext) {
        let ports = self.ports(cx);
        cx.update(|cx| ports.folder_gone.report(cx));
        self.settle_layout(cx);
        self.click("open-folder-gone", cx);
        self.choose(folder, cx);
        self.wait_until("the folder", cx, |a, cx| a.folder(cx).as_deref() == Some(folder));
        self.settle_layout(cx);
    }

    fn three_terminals(&self, cx: &mut TestAppContext) {
        let first = self.panels(cx)[0].id;
        let second = self.split(first, cx);
        self.split(second, cx);
        self.settle_layout(cx);
        assert_eq!(self.tabs_by_panel(cx), [["sh 1"], ["sh 2"], ["sh 3"]]);
    }
}

fn state() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

// Breaks (bug): the names are numbered anew from 1 after a restart, or a new terminal takes a name that a restored tab has.
#[gpui_kit::test]
fn terminals_come_back_under_their_names_and_a_new_one_takes_the_free_number(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    let first = open_in(cx, ALL, state.path(), &folder);
    first.three_terminals(cx);
    first.close_tab("sh 2", cx);
    first.settle_layout(cx);

    let second = open_in(cx, ALL, state.path(), &folder);
    assert_eq!(second.tabs_by_panel(cx), [["sh 1"], ["sh 3"]]);
    let panel = second.panels(cx)[0].id;
    second.click_in(panel, "new-terminal", cx);
    assert_eq!(second.tabs_by_panel(cx), [vec!["sh 1", "sh 2"], vec!["sh 3"]]);
}

// Breaks (bug): "open in terminal" on a sub-folder frees every name, so two tabs are "sh 1" and a question that names a
// terminal by its label names two; or another folder goes on counting where the last one stopped.
#[gpui_kit::test]
fn a_terminal_of_a_sub_folder_takes_a_name_of_its_own_and_another_folder_starts_at_one(cx: &mut TestAppContext) {
    let (state, (_guard, folder), (_other, other)) = (state(), dir(), dir());
    let sub = folder.join("sub");
    std::fs::create_dir(&sub).unwrap();
    let app = open_in(cx, ALL, state.path(), &folder);
    cx.update(|cx| contract::renames::open_terminal_in(sub, None, cx));
    app.settle_layout(cx);
    assert_eq!(app.tabs_by_panel(cx), [["sh 1", "sh 2"]]);
    let text = kept_text(&folder);
    assert!(text.ends_with("label 0 sh 1\nlabel 1 sh 2\n"), "{text:?}");

    app.go_to(&other, cx);
    assert_eq!(app.tabs_by_panel(cx), [["sh 1"]]);
}

// Breaks (bug): `restore` is not called, is called out of order, or `new_item` runs beside it (two shells for one tab);
// a kind without `restore` is no longer made by `new_item`.
#[gpui_kit::test]
fn restore_is_called_once_per_kept_tab_with_its_label_and_a_kind_without_it_gets_new_item(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    plan_items(vec![ItemPlan::named("one"), ItemPlan::named("two")]);
    let first = open_in(cx, RT, state.path(), &folder);
    first.add("rkind", cx);
    first.add("rkind", cx);
    first.add("tkind", cx);
    take_restored();
    let made = new_item_calls();

    let second = open_in(cx, RT, state.path(), &folder);
    assert_eq!(take_restored(), ["one", "two"]);
    assert_eq!(new_item_calls() - made, 1, "the tkind tab alone");
    assert_eq!(second.tabs_by_panel(cx)[0], ["one", "two"]);
}

// Breaks (bug): the layout an older build kept in the user's state folder is lost, or it wins over the project's own.
#[gpui_kit::test]
fn the_layout_of_an_older_build_comes_back_until_the_project_has_its_own(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    std::fs::write(folder.join("a.txt"), "A").unwrap();
    let text = format!(
        "side 300\nsplit row 2\nshare 0.5\npanel editor 0 0 0 1\ntab {}\nshare 0.5\npanel terminal 0 0 1 1\ntab -\nlabel 1 build\n",
        folder.join("a.txt").display()
    );
    let older = seed_older(state.path(), &folder, &text);

    let first = open_in(cx, ALL, state.path(), &folder);
    first.pass_time(1, cx);
    assert_eq!(first.tabs_by_panel(cx), [["a.txt"], ["build"]]);
    assert!(!folder.join(".side").exists(), "nothing was changed");
    first.close_tab("a.txt", cx);
    first.settle_layout(cx);
    assert_eq!(std::fs::read_to_string(&older).unwrap(), text);

    let second = open_in(cx, ALL, state.path(), &folder);
    second.pass_time(1, cx);
    assert_eq!(second.tabs_by_panel(cx), [["build"]]);
}

// Breaks (bug): the items wait in one queue per kind, so the item after a skipped tab takes its place in the wrong panel;
// or one failed launch drops the tab from the kept file for good.
#[gpui_kit::test]
fn a_tab_that_cannot_come_back_is_skipped_and_the_kept_file_is_left_as_it_is(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    plan_items(["one", "three", "two"].map(ItemPlan::named).to_vec());
    let first = open_in(cx, RT, state.path(), &folder);
    first.add("rkind", cx);
    let left = first.panels(cx)[0].id;
    first.split(left, cx);
    first.click_in(left, "new-rkind", cx);
    first.settle_layout(cx);
    assert_eq!(first.tabs_by_panel(cx), [vec!["one", "two"], vec!["three"]]);
    let kept = kept_text(&folder);
    take_restored();

    refuse_restore(&["two"]);
    let second = open_in(cx, RT, state.path(), &folder);
    assert_eq!(take_restored(), ["one", "two", "three"]);
    assert_eq!(second.notices(cx), ["Cannot bring back"]);
    assert_eq!(second.tabs_by_panel(cx), [["one"], ["three"]]);
    let panels = second.panels(cx);
    assert_eq!(second.focused_panel(cx), Some(panels[0].id), "the focused panel is the one it was");
    assert_eq!(panels[0].active, "one");
    second.click_in(panels[1].id, "new-rkind", cx);
    second.settle_layout(cx);
    assert_eq!(kept_text(&folder), kept, "not written");

    refuse_restore(&[]);
    let third = open_in(cx, RT, state.path(), &folder);
    assert_eq!(third.tabs_by_panel(cx), [vec!["one", "two"], vec!["three"]]);
}

// Breaks (bug): one launch with a wrong SHELL writes the layout without its terminals.
#[gpui_kit::test]
fn terminals_whose_shell_cannot_start_stay_in_the_kept_file(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    let first = open_in(cx, ALL, state.path(), &folder);
    first.three_terminals(cx);
    let kept = kept_text(&folder);

    let second = open_shell(cx, ALL, state.path(), "/nonexistent/sh", &folder);
    assert_eq!(second.notices(cx).len(), 1, "equal notices show once");
    // Each keeps its tab, so none counts as not brought back and the file is written as usual.
    assert_eq!(second.tabs_by_panel(cx), [["sh 1"], ["sh 2"], ["sh 3"]]);
    assert_eq!(kept_text(&folder), kept);

    let third = open_in(cx, ALL, state.path(), &folder);
    assert_eq!(third.tabs_by_panel(cx), [["sh 1"], ["sh 2"], ["sh 3"]]);
}

// Breaks (bug): a title with a line break adds a `panel` or `tab` line to the kept tree; a label loses its spaces or its
// non-Latin letters.
#[gpui_kit::test]
fn labels_round_trip_and_no_title_can_add_a_line_to_the_tree(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    plan_items(["a b = c", "-x", "\u{407}\u{436}\u{430}\u{43a} \u{df}", "last"].map(ItemPlan::named).to_vec());
    let first = open_in(cx, RT, state.path(), &folder);
    for _ in 0..4 {
        first.add("rkind", cx);
    }
    // The title changes while the panel is hidden: a drawn tab cannot hold a line break.
    first.click("kind-rkind", cx);
    first.settle_layout(cx);
    opened_items().last().unwrap().name.replace("evil\npanel rkind 0 0 0 9\ntab -".into());
    first.settle_layout(cx);
    let text = kept_text(&folder);
    assert_eq!(text.lines().filter(|line| line.starts_with("panel ")).count(), 1, "{text:?}");
    assert_eq!(text.lines().filter(|line| line.starts_with("tab ")).count(), 4, "{text:?}");
    take_restored();

    open_in(cx, RT, state.path(), &folder);
    assert_eq!(take_restored(), ["a b = c", "-x", "\u{407}\u{436}\u{430}\u{43a} \u{df}", "evilpanel rkind 0 0 0 9tab -"]);
}

// Breaks (bug): a label made by hand paints over a question with an escape sequence, or fills the window.
#[gpui_kit::test]
fn a_label_read_from_the_file_loses_control_characters_and_is_cut_at_256(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    let text = format!("side 240\npanel rkind 0 0 0 2\ntab -\ntab -\nlabel 0 a\u{1b}[31mb\nlabel 1 {}\n", "\u{457}".repeat(10_000));
    seed(&folder, &text);
    take_restored();

    open_in(cx, RT, state.path(), &folder);
    assert_eq!(take_restored(), ["a[31mb".to_string(), "\u{457}".repeat(256)]);
}

// Breaks (bug): a label line that names no tab, has no text or comes twice makes the layout unreadable.
#[gpui_kit::test]
fn a_bad_label_line_is_ignored(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    let text = "side 240\npanel rkind 0 0 0 1\ntab -\nlabel 9 beyond\nlabel 0\nlabel 0 \nlabel x y\nlabel 0 first\n\
                label 0 second\n";
    seed(&folder, text);
    take_restored();

    let app = open_in(cx, RT, state.path(), &folder);
    let restored = take_restored();
    assert!(matches!(restored.as_slice(), [label] if label == "first" || label == "second"), "{restored:?}");
    assert_eq!(app.tabs_by_panel(cx).len(), 1);
}

// Breaks (bug): a tab that does not come back shifts the front tab of its panel to a later one, which is then written.
#[gpui_kit::test]
fn the_front_tab_stays_in_front_when_a_tab_before_it_does_not_come_back(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    for name in ["b.txt", "c.txt"] {
        std::fs::write(folder.join(name), "x").unwrap();
    }
    let tabs: String =
        ["gone.txt", "b.txt", "c.txt"].map(|name| format!("tab {name}\n")).concat();
    seed(&folder, &format!("side 240\npanel editor 0 1 1 3\n{tabs}"));

    let app = open_in(cx, ALL, state.path(), &folder);
    app.pass_time(7, cx);
    let panels = app.panels(cx);
    assert_eq!(app.tabs_by_panel(cx), [["b.txt", "c.txt"]]);
    assert_eq!(panels[0].active, "b.txt");
}

/// No file tree: it would draw the name of the folder with the line break.
const FILES_AND_TERMINALS: &[Component] = &[terminal_component::COMPONENT, editor_component::COMPONENT];

/// A file whose path holds a line break while its tab's label does not.
fn broken_path(folder: &Path) -> PathBuf {
    let sub = folder.join("bad\ndir");
    std::fs::create_dir(&sub).unwrap();
    std::fs::write(sub.join("in.txt"), "x").unwrap();
    sub.join("in.txt")
}

// Breaks (bug): a file whose path holds a line break cuts the kept tree; leaving it out leaves a panel line whose count,
// active or preview number points past its tabs, so the whole layout cannot be read.
#[gpui_kit::test]
fn a_file_with_a_line_break_in_its_path_is_left_out_and_the_tree_stays_whole(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    let broken = broken_path(&folder);
    for name in ["c.txt", "d.txt"] {
        std::fs::write(folder.join(name), "x").unwrap();
    }
    let first = open_in(cx, FILES_AND_TERMINALS, state.path(), &folder);
    let opened = [(broken, Opening::Keep), (folder.join("c.txt"), Opening::Preview), (folder.join("d.txt"), Opening::Keep)];
    for (before, (path, opening)) in opened.into_iter().enumerate() {
        first.open_file(path.to_str().unwrap(), opening, cx);
        first.wait_until("the tab", cx, |a, cx| a.all_tabs(cx).len() == before + 2);
    }
    first.settle_layout(cx);
    let text = kept_text(&folder);
    let editor = text.lines().find(|line| line.starts_with("panel editor ")).expect("the editor panel");
    let fields: Vec<&str> = editor.split(' ').collect();
    assert_eq!((fields[3], fields[5], fields.get(6)), ("1", "2", Some(&"0")), "active, count, preview: {editor}");

    let second = open_in(cx, FILES_AND_TERMINALS, state.path(), &folder);
    second.wait_until("the kept tabs", cx, |a, cx| {
        cx.executor().advance_clock(Duration::from_millis(100));
        a.all_tabs(cx).len() == 3
    });
    assert_eq!(second.all_tabs(cx), ["c.txt", "d.txt", "sh 1"]);
    assert_eq!(cx.update(|cx| second.app.read(cx).preview_tabs(cx)), ["c.txt"]);
    let editor = second.panels(cx).into_iter().find(|panel| panel.tabs.len() == 2).expect("the editor panel");
    assert_eq!(editor.active, "d.txt");
}

// Breaks (bug): a panel left with no tab is still written and the split counts it, so the other panel is lost too.
#[gpui_kit::test]
fn a_panel_whose_only_file_is_left_out_is_not_written(cx: &mut TestAppContext) {
    let (state, (_guard, folder)) = (state(), dir());
    let broken = broken_path(&folder);
    let first = open_in(cx, FILES_AND_TERMINALS, state.path(), &folder);
    let terminal = first.panels(cx)[0].id;
    first.split(terminal, cx);
    first.open_file(broken.to_str().unwrap(), Opening::Keep, cx);
    first.wait_until("three tabs", cx, |a, cx| a.all_tabs(cx).len() == 3);
    first.settle_layout(cx);

    let second = open_in(cx, FILES_AND_TERMINALS, state.path(), &folder);
    assert_eq!(second.tabs_by_panel(cx), [["sh 1"], ["sh 2"]]);
}

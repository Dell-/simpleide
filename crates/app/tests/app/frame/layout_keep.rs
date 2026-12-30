//! The kept layout: what is open in a folder comes back when the folder is
//! opened again.

use std::time::Duration;

use contract::Opening;

use super::layout_keep_labels::{kept_text, open_in, seed, seed_older};
use super::*;

pub(crate) const ALL: &[contract::Component] =
    &[file_tree_component::COMPONENT, terminal_component::COMPONENT, editor_component::COMPONENT];

pub(super) fn two_files() -> (tempfile::TempDir, PathBuf) {
    let (guard, folder) = dir();
    std::fs::write(folder.join("a.txt"), "A").unwrap();
    std::fs::write(folder.join("b.txt"), "B").unwrap();
    (guard, folder)
}

impl Fixture {
    /// The names of the tabs of every panel, sorted: `tabs` reads the first panel only.
    pub(crate) fn all_tabs(&self, cx: &mut TestAppContext) -> Vec<String> {
        let mut names: Vec<String> = self
            .panel_numbers(cx)
            .into_iter()
            .flat_map(|panel| self.strip(panel, cx).tabs.into_iter().map(|tab| tab.label.text))
            .collect();
        names.sort();
        names
    }

    /// Lets the restore's waits pass: its timer runs on the test clock, which only moves when told.
    pub(crate) fn pass_time(&self, seconds: u64, cx: &mut TestAppContext) {
        for _ in 0..seconds * 10 {
            cx.executor().advance_clock(Duration::from_millis(100));
            cx.run_until_parked();
        }
        self.frame(cx);
    }
}

// Breaks (bug): the layout is not kept (a reopened folder starts with one terminal and no files), the kept files do not
// reopen, a preview tab comes back as an ordinary one, the number of terminals or their arrangement is lost (two
// panels side by side come back as one).
#[gpui_kit::test]
fn the_terminals_their_arrangement_and_the_open_files_come_back_when_the_folder_is_opened_again(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    std::fs::write(folder.join("c.ppm"), b"P6\n1 1\n255\nabc").unwrap();
    let first = open_keeping(cx, ALL, Some(&folder));
    first.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 3);
    let panel = first.panels(cx)[0].id;
    first.split(panel, cx);
    first.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    first.open_file(folder.join("b.txt").to_str().unwrap(), Opening::Keep, cx);
    first.open_file(folder.join("c.ppm").to_str().unwrap(), Opening::Preview, cx);
    first.wait_until("five tabs", cx, |a, cx| a.all_tabs(cx).len() == 5);
    first.frame(cx);

    let second = open_keeping(cx, ALL, Some(&folder));
    second.wait_until("the kept tabs", cx, |a, cx| {
        cx.executor().advance_clock(Duration::from_millis(100));
        a.all_tabs(cx).len() == 5
    });
    second.pass_time(1, cx);
    assert_eq!(second.all_tabs(cx), ["a.txt", "b.txt", "c.ppm", "sh 1", "sh 2"]);
    assert_eq!(cx.update(|cx| second.app.read(cx).preview_tabs(cx)), ["c.ppm"], "a preview comes back as a preview");
    let panels: Vec<_> = second.shown_panels(cx).into_iter().filter(|p| p.tabs.iter().all(|t| t.starts_with("sh "))).collect();
    assert_eq!(panels.iter().map(|p| p.tabs.clone()).collect::<Vec<_>>(), [["sh 1"], ["sh 2"]], "two terminal panels");
    let (left, right) = (second.panel_rect(panels[0].id, cx), second.panel_rect(panels[1].id, cx));
    assert!(right.0 > left.0 && (right.1 - left.1).abs() < 1.0, "side by side, as they were: {left:?} {right:?}");
}

// Breaks (bug): a file deleted since the last run stops the others from coming back (the restore waits for it for ever
// or drops the whole layout), or comes back as a tab with nothing in it.
#[gpui_kit::test]
fn a_kept_file_that_is_gone_is_left_out_and_the_rest_comes_back(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let first = open_keeping(cx, ALL, Some(&folder));
    first.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 2);
    first.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    first.open_file(folder.join("b.txt").to_str().unwrap(), Opening::Keep, cx);
    first.wait_until("three tabs", cx, |a, cx| a.all_tabs(cx).len() == 3);
    first.frame(cx);
    std::fs::remove_file(folder.join("b.txt")).unwrap();

    let second = open_keeping(cx, ALL, Some(&folder));
    second.pass_time(7, cx);
    assert_eq!(second.all_tabs(cx), ["a.txt", "sh 1"]);
    assert!(second.notices(cx).is_empty(), "{:?}", second.notices(cx));
}

// Breaks (bug): the tabs of files on a disk that is not mounted yet, gone without a word; a message for a folder that
// was removed from the project.
#[gpui_kit::test]
fn a_missing_folder_is_told_of_only_outside_the_project(cx: &mut TestAppContext) {
    let ((_guard, folder), (_other, outside)) = (two_files(), dir());
    let state = tempfile::tempdir().unwrap();
    // Only an older build kept files outside the project.
    let kept = [folder.join("a.txt"), folder.join("sub/inner.txt"), outside.join("disk/far.txt")];
    let tabs: String = kept.iter().map(|path| format!("tab {}\n", path.display())).collect();
    seed_older(state.path(), &folder, &format!("side 240\npanel editor 0 0 1 3\n{tabs}"));

    let app = open_in(cx, ALL, state.path(), &folder);
    app.pass_time(7, cx);
    assert_eq!(app.all_tabs(cx), ["a.txt"]);
    let notices = app.notices(cx);
    assert!(notices.len() == 1 && notices[0].contains("far.txt"), "{notices:?}");
}

// Breaks: the tabs of a folder opened again come back in another order, or another tab than the one that
// was in front is, also when a file before it is gone.
#[gpui_kit::test]
fn the_tabs_come_back_in_their_order_with_the_same_one_in_front(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    std::fs::write(folder.join("c.txt"), "C").unwrap();
    let first = open_keeping(cx, ALL, Some(&folder));
    first.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 3);
    for name in ["c.txt", "a.txt", "b.txt"] {
        first.open_file(folder.join(name).to_str().unwrap(), Opening::Keep, cx);
        first.wait_until("its tab", cx, |a, cx| a.all_tabs(cx).iter().any(|tab| tab == name));
    }
    first.select_tab("a.txt", cx);
    first.frame(cx);

    let file_tabs = |app: &Fixture, cx: &mut TestAppContext| {
        let panel = app.panel_with("a.txt", cx);
        (panel.tabs, panel.active)
    };
    let second = open_keeping(cx, ALL, Some(&folder));
    second.pass_time(1, cx);
    assert_eq!(file_tabs(&second, cx), (vec!["c.txt".into(), "a.txt".into(), "b.txt".into()], "a.txt".to_string()));

    std::fs::remove_file(folder.join("c.txt")).unwrap();
    let third = open_keeping(cx, ALL, Some(&folder));
    third.pass_time(7, cx);
    assert_eq!(file_tabs(&third, cx), (vec!["a.txt".into(), "b.txt".into()], "a.txt".to_string()));
}

// Breaks (bug): a folder that was never kept is changed by another one's layout (the state file is shared between
// folders): it opens as before, one terminal.
#[gpui_kit::test]
fn a_folder_with_no_kept_layout_opens_with_its_one_terminal(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let other = open_keeping(cx, ALL, Some(&folder));
    other.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 2);
    other.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    other.frame(cx);
    let (_guard2, fresh) = two_files();
    let app = open_keeping(cx, ALL, Some(&fresh));
    app.pass_time(1, cx);
    assert_eq!(app.all_tabs(cx), ["sh 1"]);
}

// Breaks: with the Editor off, a kept layout of Editor panels only brings a part's layout back, posts a
// notice or leaves a window that does not draw. The kept file may be overwritten without those panels.
#[gpui_kit::test]
fn a_kept_layout_of_editor_panels_only_opens_nothing_with_the_editor_off(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let first = open_keeping(cx, ALL, Some(&folder));
    first.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 2);
    first.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    first.wait_until("two tabs", cx, |a, cx| a.all_tabs(cx).len() == 2);
    first.close_tab("sh 1", cx);
    first.wait_until("the file alone", cx, |a, cx| a.all_tabs(cx) == ["a.txt"]);
    first.frame(cx);
    let control = open_keeping(cx, ALL, Some(&folder));
    control.pass_time(7, cx);
    assert_eq!(control.all_tabs(cx), ["a.txt"], "the kept layout holds the Editor's panel and nothing else");

    let home = tempfile::tempdir().unwrap();
    let (size, variables) = (size(px(1280.), px(800.)), [("HOME", home.path().as_os_str())]);
    let without = Choices::off(&["editor"]);
    let app = open_launched(cx, size, ALL, &without, &variables, "/bin/sh", ProjectsSetup::none(), Some(&folder));
    app.pass_time(7, cx);
    assert_eq!(app.folder(cx), Some(folder.clone()));
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
    assert!(app.all_tabs(cx).is_empty(), "no tab and no shell: {:?}", app.all_tabs(cx));
    assert!(app.shows("field", cx));
    assert_eq!(app.empty_lines(cx)[0], "Nothing is open.");
}

// Breaks (bug): opening a project and closing it again leaves a new folder in it, which version control shows.
#[gpui_kit::test]
fn opening_a_project_alone_writes_nothing_into_it(cx: &mut TestAppContext) {
    let (_guard, folder) = two_files();
    let app = open_keeping(cx, ALL, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 2);
    app.pass_time(2, cx);
    assert!(!folder.join(".side").exists());
}

// Breaks (bug): a place outside the project gets into a file that others may read; or the file's line leads there.
#[gpui_kit::test]
fn a_file_outside_the_project_is_neither_kept_nor_opened(cx: &mut TestAppContext) {
    let ((_guard, folder), (_other, other)) = (two_files(), two_files());
    let app = open_keeping(cx, ALL, Some(&folder));
    app.open_file(folder.join("a.txt").to_str().unwrap(), Opening::Keep, cx);
    app.open_file(other.join("b.txt").to_str().unwrap(), Opening::Keep, cx);
    app.wait_until("three tabs", cx, |a, cx| a.all_tabs(cx).len() == 3);
    app.settle_layout(cx);
    let text = kept_text(&folder);
    assert!(text.contains("\ntab a.txt\n") && !text.contains("b.txt") && !text.contains(other.to_str().unwrap()), "{text}");

    for line in [other.join("b.txt").to_str().unwrap(), "../b.txt"] {
        let file = seed(&folder, &format!("side 240\npanel editor 0 0 1 1\ntab {line}\n"));
        let before = std::fs::read(&file).unwrap();
        let app = open_keeping(cx, ALL, Some(&folder));
        app.pass_time(1, cx);
        assert_eq!(app.all_tabs(cx), ["sh 1"], "{line}");
        assert_eq!(app.notices(cx).len(), 1, "{line}");
        assert_eq!(std::fs::read(&file).unwrap(), before, "left as it is until the layout is changed");
    }
}

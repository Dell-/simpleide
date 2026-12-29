//! The tree opens with the folders that were expanded. Each test has a home of its own.

use std::os::unix::fs::MetadataExt;

use ::frame::test_support::Origin;
use contract::Component;

use super::*;

const TREE: &[Component] = &[file_tree_component::COMPONENT];

/// With the folder the tree is kept in, which is there once it was written.
const EXPANDED: [&str; 5] = [".side", "a", "b", "c.txt", "z.txt"];

fn project() -> (tempfile::TempDir, PathBuf) {
    let (guard, folder) = dir();
    std::fs::create_dir_all(folder.join("a/b")).unwrap();
    std::fs::write(folder.join("a/b/c.txt"), "").unwrap();
    std::fs::write(folder.join("z.txt"), "").unwrap();
    (guard, folder)
}

pub(super) fn window(cx: &mut TestAppContext, state: &Path, folder: &Path) -> Fixture {
    let variables = [("HOME", state.as_os_str())];
    let size = size(px(1280.), px(800.));
    let setup = ProjectsSetup::none();
    open_launched(cx, size, TREE, &Choices::all_on(), &variables, "/bin/sh", setup, Some(folder))
}

pub(super) fn close(app: Fixture, cx: &mut TestAppContext) {
    cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
}

fn kept_file(folder: &Path) -> PathBuf {
    folder.join(".side/tree")
}

fn kept(folder: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(kept_file(folder)).unwrap_or_default();
    text.lines().filter_map(|line| line.strip_prefix("folder = ")).map(str::to_string).collect()
}

fn expand_two_levels(app: &Fixture, folder: &Path, cx: &mut TestAppContext) {
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == ["a", "z.txt"]);
    app.tree_row(0, cx);
    app.wait_for_files("a", cx, |a, cx| a.tree_names(cx) == [".side", "a", "b", "z.txt"]);
    app.tree_row(2, cx);
    app.wait_for_files("b", cx, |a, cx| a.tree_names(cx) == EXPANDED);
    app.wait_for_files("kept", cx, |_, _| kept(folder) == ["a", "a/b"]);
}

fn state_with_two_levels(cx: &mut TestAppContext, folder: &Path) -> tempfile::TempDir {
    let state = tempfile::tempdir().unwrap();
    let first = window(cx, state.path(), folder);
    expand_two_levels(&first, folder, cx);
    close(first, cx);
    state
}

// Breaks (bug): the tree is collapsed after a start.
#[gpui_kit::test]
fn a_new_window_opens_with_the_folders_that_were_expanded(cx: &mut TestAppContext) {
    let (_guard, folder) = project();
    let state = state_with_two_levels(cx, &folder);
    let second = window(cx, state.path(), &folder);
    second.wait_for_files("brought back", cx, |a, cx| a.tree_names(cx) == EXPANDED);
}

// Breaks (bug): the folders come back at a start only, not on a change of project.
#[gpui_kit::test]
fn a_change_of_project_and_back_brings_the_folders_back(cx: &mut TestAppContext) {
    let ((_guard, folder), (_other, other)) = (project(), dir());
    let state = tempfile::tempdir().unwrap();
    let app = window(cx, state.path(), &folder);
    expand_two_levels(&app, &folder, cx);
    app.take(&other, Origin::ByUser, cx);
    app.wait_for_files("the other folder", cx, |a, cx| a.tree_names(cx).is_empty());
    app.take(&folder, Origin::ByUser, cx);
    app.wait_for_files("brought back", cx, |a, cx| a.tree_names(cx) == EXPANDED);
}

// Breaks (bug): a window closed while the folders still come writes the half it has, and the rest is lost.
#[gpui_kit::test]
fn a_window_closed_half_way_leaves_the_file_as_it_was(cx: &mut TestAppContext) {
    let ((_guard, folder), (_other, other)) = (project(), dir());
    let state = state_with_two_levels(cx, &folder);
    let file = kept_file(&folder);
    let before = std::fs::metadata(&file).unwrap().ino();

    let app = window(cx, state.path(), &other);
    cx.update(|cx| app.app.update(cx, |app, cx| app.open_checked(folder.clone(), Origin::ByUser, cx)));
    while app.tree_names(cx) != [".side", "a", "b", "z.txt"] {
        assert!(cx.executor().tick(), "the first level never came alone");
    }
    close(app, cx);

    assert_eq!(kept(&folder), ["a", "a/b"]);
    assert_eq!(std::fs::metadata(&file).unwrap().ino(), before, "nothing was written");
}

// Breaks (bug): a folder the user closed is open again after a start.
#[gpui_kit::test]
fn a_collapse_is_kept_too(cx: &mut TestAppContext) {
    let (_guard, folder) = project();
    let state = state_with_two_levels(cx, &folder);
    let second = window(cx, state.path(), &folder);
    second.wait_for_files("brought back", cx, |a, cx| a.tree_names(cx) == EXPANDED);
    second.tree_row(2, cx);
    second.wait_for_files("kept", cx, |_, _| kept(&folder) == ["a"]);
    close(second, cx);
    let third = window(cx, state.path(), &folder);
    third.wait_for_files("brought back", cx, |a, cx| a.tree_names(cx) == [".side", "a", "b", "z.txt"]);
}

// Breaks (bug): every listing writes the file again.
#[gpui_kit::test]
fn the_same_folders_are_not_written_again(cx: &mut TestAppContext) {
    let (_guard, folder) = project();
    let state = state_with_two_levels(cx, &folder);
    let file = kept_file(&folder);
    let before = std::fs::metadata(&file).unwrap().ino();
    let second = window(cx, state.path(), &folder);
    second.wait_for_files("brought back", cx, |a, cx| a.tree_names(cx) == EXPANDED);
    std::fs::write(folder.join("a/b/d.txt"), "").unwrap();
    second.wait_for_files("listed again", cx, |a, cx| a.tree_names(cx).len() == 6);
    assert_eq!(std::fs::metadata(&file).unwrap().ino(), before);
}

// Breaks (bug): a file or a link in the place of `.side` stops the tree, puts a notice on the screen or is written through.
#[gpui_kit::test]
fn the_tree_works_when_its_folders_cannot_be_kept(cx: &mut TestAppContext) {
    let ((_guard, folder), (_other, other)) = (project(), dir());
    let state = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(&other, folder.join(".side")).unwrap();
    accept(state.path(), &folder);
    let app = window(cx, state.path(), &folder);
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == 3);
    let row = app.tree_names(cx).iter().position(|name| name == "a").unwrap();
    app.tree_row(row, cx);
    app.wait_for_files("a", cx, |a, cx| a.tree_names(cx).contains(&"b".to_string()));
    cx.run_until_parked();
    assert_eq!(app.notices(cx), Vec::<String>::new());
    assert_eq!(std::fs::read_dir(&other).unwrap().count(), 0);
}

// Breaks (bug): the folders an older build kept in the user's state folder are lost.
#[gpui_kit::test]
fn the_folders_an_older_build_kept_come_back(cx: &mut TestAppContext) {
    let (_guard, folder) = project();
    let state = tempfile::tempdir().unwrap();
    let variable = |name: &str| (name == "HOME").then(|| state.path().into());
    let older = workbench::private_file::folder_file(&variable, "trees", &folder).unwrap();
    std::fs::create_dir_all(older.parent().unwrap()).unwrap();
    std::fs::write(&older, "simple-ide tree 1\na\na/b\n").unwrap();
    let app = window(cx, state.path(), &folder);
    app.wait_for_files("brought back", cx, |a, cx| a.tree_names(cx) == EXPANDED[1..]);
    assert!(!folder.join(".side").exists(), "nothing was changed");
}

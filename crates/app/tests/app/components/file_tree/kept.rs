//! The tree opens with the folders that were expanded. Each test has a state folder of its own.

use std::os::unix::fs::{MetadataExt, PermissionsExt};

use ::frame::test_support::Origin;
use contract::Component;

use super::*;

const TREE: &[Component] = &[file_tree_component::COMPONENT];

const EXPANDED: [&str; 4] = ["a", "b", "c.txt", "z.txt"];

fn project() -> (tempfile::TempDir, PathBuf) {
    let (guard, folder) = dir();
    std::fs::create_dir_all(folder.join("a/b")).unwrap();
    std::fs::write(folder.join("a/b/c.txt"), "").unwrap();
    std::fs::write(folder.join("z.txt"), "").unwrap();
    (guard, folder)
}

fn window(cx: &mut TestAppContext, state: &Path, folder: &Path) -> Fixture {
    let variables = [("XDG_STATE_HOME", state.as_os_str())];
    let size = size(px(1280.), px(800.));
    let setup = ProjectsSetup::none();
    open_launched(cx, size, TREE, &Choices::all_on(), &variables, "/bin/sh", setup, Some(folder))
}

fn close(app: Fixture, cx: &mut TestAppContext) {
    cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
}

fn trees(state: &Path) -> PathBuf {
    state.join("simple-ide/trees")
}

fn kept_files(state: &Path) -> Vec<PathBuf> {
    let found = std::fs::read_dir(trees(state)).into_iter().flatten();
    found.map(|entry| entry.unwrap().path()).collect()
}

fn kept(state: &Path) -> Vec<String> {
    let files = kept_files(state);
    let text = files.first().map(|file| std::fs::read_to_string(file).unwrap()).unwrap_or_default();
    text.lines().skip(1).map(str::to_string).collect()
}

fn expand_two_levels(app: &Fixture, state: &Path, cx: &mut TestAppContext) {
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == ["a", "z.txt"]);
    app.tree_row(0, cx);
    app.wait_for_files("a", cx, |a, cx| a.tree_names(cx) == ["a", "b", "z.txt"]);
    app.tree_row(1, cx);
    app.wait_for_files("b", cx, |a, cx| a.tree_names(cx) == EXPANDED);
    app.wait_for_files("kept", cx, |_, _| kept(state) == ["a", "a/b"]);
}

fn state_with_two_levels(cx: &mut TestAppContext, folder: &Path) -> tempfile::TempDir {
    let state = tempfile::tempdir().unwrap();
    let first = window(cx, state.path(), folder);
    expand_two_levels(&first, state.path(), cx);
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
    expand_two_levels(&app, state.path(), cx);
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
    let file = kept_files(state.path()).remove(0);
    let before = std::fs::metadata(&file).unwrap().ino();

    let app = window(cx, state.path(), &other);
    cx.update(|cx| app.app.update(cx, |app, cx| app.open_checked(folder.clone(), Origin::ByUser, cx)));
    while app.tree_names(cx) != ["a", "b", "z.txt"] {
        assert!(cx.executor().tick(), "the first level never came alone");
    }
    close(app, cx);

    assert_eq!(kept(state.path()), ["a", "a/b"]);
    assert_eq!(std::fs::metadata(&file).unwrap().ino(), before, "nothing was written");
}

// Breaks (bug): a folder the user closed is open again after a start.
#[gpui_kit::test]
fn a_collapse_is_kept_too(cx: &mut TestAppContext) {
    let (_guard, folder) = project();
    let state = state_with_two_levels(cx, &folder);
    let second = window(cx, state.path(), &folder);
    second.wait_for_files("brought back", cx, |a, cx| a.tree_names(cx) == EXPANDED);
    second.tree_row(1, cx);
    second.wait_for_files("kept", cx, |_, _| kept(state.path()) == ["a"]);
    close(second, cx);
    let third = window(cx, state.path(), &folder);
    third.wait_for_files("brought back", cx, |a, cx| a.tree_names(cx) == ["a", "b", "z.txt"]);
}

// Breaks (bug): every listing writes the file again.
#[gpui_kit::test]
fn the_same_folders_are_not_written_again(cx: &mut TestAppContext) {
    let (_guard, folder) = project();
    let state = state_with_two_levels(cx, &folder);
    let file = kept_files(state.path()).remove(0);
    let before = std::fs::metadata(&file).unwrap().ino();
    let second = window(cx, state.path(), &folder);
    second.wait_for_files("brought back", cx, |a, cx| a.tree_names(cx) == EXPANDED);
    std::fs::write(folder.join("a/b/d.txt"), "").unwrap();
    second.wait_for_files("listed again", cx, |a, cx| a.tree_names(cx).len() == 5);
    assert_eq!(std::fs::metadata(&file).unwrap().ino(), before);
}

fn open_and_expand_one_level(app: &Fixture, cx: &mut TestAppContext) {
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == ["a", "z.txt"]);
    app.tree_row(0, cx);
    app.wait_for_files("a", cx, |a, cx| a.tree_names(cx) == ["a", "b", "z.txt"]);
}

// Breaks (bug): a state folder that cannot be read stops the tree or puts a notice on the screen.
#[gpui_kit::test]
fn the_tree_works_when_the_state_folder_cannot_be_read(cx: &mut TestAppContext) {
    let (_guard, folder) = project();
    let state = tempfile::tempdir().unwrap();
    std::fs::write(state.path().join("simple-ide"), "not a folder").unwrap();
    let app = window(cx, state.path(), &folder);
    open_and_expand_one_level(&app, cx);
    assert_eq!(app.notices(cx), Vec::<String>::new());
}

// Breaks (bug): a write that fails stops the tree or puts a notice on the screen.
#[gpui_kit::test]
fn the_tree_works_when_the_state_folder_cannot_be_written(cx: &mut TestAppContext) {
    let (_guard, folder) = project();
    let state = tempfile::tempdir().unwrap();
    let target = state.path().join("nowhere");
    std::fs::create_dir(state.path().join("simple-ide")).unwrap();
    // Reading through it finds nothing, so folders are kept; the folder for the file cannot be made, even by root.
    std::os::unix::fs::symlink(&target, trees(state.path())).unwrap();
    let app = window(cx, state.path(), &folder);
    open_and_expand_one_level(&app, cx);
    cx.run_until_parked();
    assert_eq!(app.tree_names(cx), ["a", "b", "z.txt"]);
    assert_eq!(app.notices(cx), Vec::<String>::new());
    assert_eq!(kept_files(state.path()), Vec::<PathBuf>::new());
    assert!(!target.exists());
}

// Breaks (bug): other users of the machine read the names of the user's folders.
#[gpui_kit::test]
fn the_kept_file_and_its_folder_are_private(cx: &mut TestAppContext) {
    let (_guard, folder) = project();
    let state = state_with_two_levels(cx, &folder);
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&kept_files(state.path()).remove(0)), 0o600);
    assert_eq!(mode(&trees(state.path())), 0o700);
}

//! Many kept folders come back together. The window helpers repeat `kept.rs`, which keeps its own private.

use std::os::unix::fs::MetadataExt;

use contract::Component;

use super::*;

const TREE: &[Component] = &[file_tree_component::COMPONENT];
const SIDE_BY_SIDE: usize = 60;
const WITH_LEVELS: usize = 5;

fn window(cx: &mut TestAppContext, state: &Path, folder: &Path) -> Fixture {
    let variables = [("HOME", state.as_os_str())];
    let size = size(px(1280.), px(800.));
    let setup = ProjectsSetup::none();
    open_launched(cx, size, TREE, &Choices::all_on(), &variables, "/bin/sh", setup, Some(folder))
}

fn kept_file(folder: &Path) -> PathBuf {
    folder.join(".side/tree")
}

fn stamp(file: &Path) -> (u64, i64, i64) {
    let found = std::fs::metadata(file).unwrap();
    (found.ino(), found.mtime(), found.mtime_nsec())
}

/// The folders in the order the tree keeps them, and the number of rows with all of them expanded.
fn project(folder: &Path) -> (Vec<String>, usize) {
    let (mut folders, mut rows) = (Vec::new(), 0);
    for side in 0..SIDE_BY_SIDE {
        let mut path = format!("d{side:02}");
        let levels: &[&str] = if side < WITH_LEVELS { &["e", "f"] } else { &[] };
        for below in std::iter::once("").chain(levels.iter().copied()) {
            if !below.is_empty() {
                path = format!("{path}/{below}");
            }
            std::fs::create_dir_all(folder.join(&path)).unwrap();
            std::fs::write(folder.join(&path).join("x.txt"), "").unwrap();
            folders.push(path.clone());
            rows += 2;
        }
    }
    folders.sort_by_key(|path| (path.matches('/').count(), path.clone()));
    // The folder the tree is kept in has a row too.
    (folders, rows + 1)
}

/// The header of the kept file is the tree's own, so one folder is expanded by hand and the rest written under it.
fn keep(cx: &mut TestAppContext, state: &Path, folder: &Path, folders: &[String]) -> (PathBuf, String) {
    let app = window(cx, state, folder);
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx).len() == SIDE_BY_SIDE);
    app.tree_row(0, cx);
    app.wait_for_files("kept", cx, |_, _| {
        std::fs::read_to_string(kept_file(folder)).is_ok_and(|text| text.contains("d00"))
    });
    cx.update_window(app.window.into(), |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    let file = kept_file(folder);
    let header: Vec<String> = std::fs::read_to_string(&file).unwrap().lines().take(2).map(str::to_string).collect();
    let lines: String = folders.iter().map(|folder| format!("folder = {folder}\n")).collect();
    let text = format!("{}\n{lines}", header.join("\n"));
    std::fs::write(&file, &text).unwrap();
    (file, text)
}

// Breaks (cost): every listing that comes back works out all the rows again, and the window blocks for seconds.
// The bound: the listings finish on other threads in any order, and the one task that builds the rows is picked among
// all that are ready, so it stands for many listings under every seed; half of them leaves a wide margin.
#[gpui_kit::test]
fn many_folders_come_back_with_far_fewer_row_builds_than_listings(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (folders, rows) = project(&folder);
    let state = tempfile::tempdir().unwrap();
    let (file, text) = keep(cx, state.path(), &folder, &folders);
    let before = stamp(&file);
    accept(state.path(), &folder);

    let app = window(cx, state.path(), &folder);
    app.wait_for_files("brought back", cx, |a, cx| a.tree_names(cx).len() == rows);
    cx.run_until_parked();

    let (listings, builds) = (app.tree(cx, TreeView::loads), app.tree(cx, TreeView::row_builds));
    assert_eq!(listings, folders.len() + 1, "one listing each and the open folder's");
    assert!(builds < listings / 2, "{builds} row builds for {listings} listings");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    assert_eq!(stamp(&file), before, "nothing was written");
}

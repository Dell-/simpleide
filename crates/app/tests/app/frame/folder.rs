//! Opening a folder: the button, the dialog, the command line, a folder that goes, the tree following the disk.

use super::*;

#[gpui_kit::test]
fn a_bad_command_line_folder_shows_a_notice_and_no_tree(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, Some(&folder.join("projcet")));
    assert!(!app.has_tree(cx));
    let notices = app.notices(cx);
    assert_eq!(notices.len(), 1);
    assert!(notices[0].ends_with("from the command line: no such folder."), "{notices:?}");
}

#[gpui_kit::test]
fn the_button_opens_the_dialog_and_cancel_changes_nothing(cx: &mut TestAppContext) {
    let app = open(cx, None);
    app.click("open-folder-primary", cx);
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    assert_eq!(app.folder(cx), None);
    assert!(!app.has_tree(cx));
    assert!(app.notices(cx).is_empty());
}

#[gpui_kit::test]
fn the_chosen_folder_is_taken_when_none_is_open(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let app = open(cx, None);
    app.click("open-folder-primary", cx);
    app.choose(&folder, cx);
    assert_eq!(app.folder(cx), Some(folder));
    assert!(app.has_tree(cx));
    assert!(app.launched.borrow().is_empty());
}

#[gpui_kit::test]
fn a_second_folder_starts_another_instance_and_this_window_stays(cx: &mut TestAppContext) {
    let ((_g1, one), (_g2, two)) = (dir(), dir());
    let app = open(cx, Some(&one));
    // The header button opens the popup; its Open Folder… item opens the dialog.
    app.click("open-project", cx);
    app.click("open-folder", cx);
    app.choose(&two, cx);
    assert_eq!(*app.launched.borrow(), [two]);
    assert_eq!(app.folder(cx), Some(one));
}

#[gpui_kit::test]
fn entries_created_renamed_and_deleted_outside_appear_in_the_tree(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    std::fs::write(folder.join("a.txt"), "").unwrap();
    let app = open(cx, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| a.tree_names(cx) == ["a.txt"]);

    std::fs::write(folder.join("b.txt"), "").unwrap();
    app.wait_for_files("created", cx, |a, cx| a.tree_names(cx) == ["a.txt", "b.txt"]);
    std::fs::rename(folder.join("a.txt"), folder.join("c.txt")).unwrap();
    app.wait_for_files("renamed", cx, |a, cx| a.tree_names(cx) == ["b.txt", "c.txt"]);
    std::fs::remove_file(folder.join("b.txt")).unwrap();
    app.wait_for_files("deleted", cx, |a, cx| a.tree_names(cx) == ["c.txt"]);
}

#[gpui_kit::test]
fn a_deleted_open_folder_is_shown_as_gone_and_the_window_stays(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let proj = folder.join("proj");
    std::fs::create_dir(&proj).unwrap();
    let app = open(cx, Some(&proj));
    app.wait_for_files("listing", cx, |a, cx| a.has_tree(cx));
    std::fs::remove_dir(&proj).unwrap();
    app.wait_for_files("gone", cx, |a, cx| a.is_gone(cx));
    assert_eq!(app.title(cx), "proj (deleted) - simple-ide");
    assert_eq!(app.folder(cx), Some(proj));
}

#[gpui_kit::test]
fn the_title_bar_shows_the_folder_and_the_version(cx: &mut TestAppContext) {
    let version = env!("CARGO_PKG_VERSION");
    let (_guard, folder) = dir();
    let proj = folder.join("proj");
    std::fs::create_dir(&proj).unwrap();
    let none = open(cx, None);
    assert_eq!(none.title_bar(cx), format!("simple-ide {version}"));
    let app = open(cx, Some(&proj));
    app.wait_for_files("folder", cx, |a, cx| a.folder(cx).is_some());
    assert_eq!(app.title_bar(cx), format!("proj - simple-ide {version}"));
}

#[gpui_kit::test]
fn a_renamed_open_folder_is_gone_and_open_folder_then_opens_here(cx: &mut TestAppContext) {
    let ((_g1, one), (_g2, two)) = (dir(), dir());
    let proj = one.join("proj");
    std::fs::create_dir(&proj).unwrap();
    let app = open(cx, Some(&proj));
    app.wait_for_files("listing", cx, |a, cx| a.has_tree(cx));
    std::fs::rename(&proj, one.join("moved")).unwrap();
    app.wait_for_files("gone", cx, |a, cx| a.is_gone(cx));

    app.click("open-folder-gone", cx);
    app.choose(&two, cx);
    // The check of what closing would end answers from threads of its own.
    app.wait_until("the new folder", cx, |app, cx| app.folder(cx).as_ref() == Some(&two));
    assert!(!app.is_gone(cx));
    assert!(app.launched.borrow().is_empty(), "the old folder is gone: this window takes the new one");
}

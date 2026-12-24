//! Every opening is recorded once, at the one recording point, off the UI thread.

use super::projects_support::*;
use super::*;
use ::frame::test_support::Origin;

// Break (bug): one of the three ways of taking a folder (the command line, the dialog, a new instance's
// argument) does not record, or records twice. A reopened folder moves to the top and stays one entry.
#[gpui_kit::test]
fn each_way_of_taking_a_folder_records_it_first_and_once(cx: &mut TestAppContext) {
    let (guard, one) = dir();
    let (_g2, two) = dir();
    let (_g3, three) = dir();
    let state = guard.path().join("state");

    let _by_argument = open_in(cx, Some(&one), setup(&state, Origin::ByUser));
    _by_argument.wait_for_list(&state, &[&one], cx);

    let window = open_in(cx, None, setup_with_read(&state));
    window.pick_first(&two, cx);
    window.wait_for_list(&state, &[&two, &one], cx);

    // A new instance started for `three`: its folder is a plain argument of a new process.
    let _new_instance = open_in(cx, Some(&three), setup(&state, Origin::ByUser));
    window.wait_for_list(&state, &[&three, &two, &one], cx);

    let _again = open_in(cx, Some(&one), setup(&state, Origin::ByUser));
    window.wait_for_list(&state, &[&one, &three, &two], cx);
    let list = workbench::recent::load(&list_file(&state)).0;
    assert!(list.entries().iter().all(|entry| entry.opened == NOW), "{:?}", list.entries());
}

// Break (bug): the raw spelling is recorded (a link, a relative argument, a `..`), not the checked path;
// the list would hold one entry per spelling.
#[cfg(unix)]
#[gpui_kit::test]
fn every_spelling_of_a_folder_is_one_entry_for_the_target(cx: &mut TestAppContext) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    let target = root.join("proj");
    std::fs::create_dir(&target).unwrap();
    std::fs::create_dir(root.join("other")).unwrap();
    let link = root.join("link");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    // Relative to the working directory, with a trailing separator.
    let up = "../".repeat(std::env::current_dir().unwrap().components().count());
    let relative = format!("{up}{}/", target.strip_prefix("/").unwrap().display());
    let dotted = root.join("other").join("..").join("proj");

    let mut last = None;
    for spelling in [link.clone(), PathBuf::from(&relative), dotted] {
        let window = open_in(cx, Some(&spelling), setup(&state, Origin::ByUser));
        window.wait_for_list(&state, &[&target], cx);
        last = Some(window);
    }
    let window = open_in(cx, None, setup_with_read(&state));
    window.pick_first(&link, cx);
    window.settle(cx);
    assert_eq!(entries(&state), [target], "four spellings of one folder, one entry");
    drop(last);
}

// Break (bug): a restart or an update (`Origin::ByApp`) reorders the list.
#[gpui_kit::test]
fn a_folder_opened_by_the_app_leaves_the_list_as_it_was(cx: &mut TestAppContext) {
    let (guard, _root) = dir();
    let (_g1, one) = dir();
    let (_g2, two) = dir();
    let state = guard.path().join("state");
    let first = open_in(cx, Some(&one), setup(&state, Origin::ByUser));
    first.wait_for_list(&state, &[&one], cx);
    let before = bytes(&state).unwrap();

    let restarted = open_in(cx, Some(&two), setup(&state, Origin::ByApp));
    restarted.wait_until("the folder", cx, |a, cx| a.folder(cx) == Some(two.clone()));
    restarted.settle(cx);
    assert_eq!(bytes(&state), Some(before));
}

// Break (bug): the origin of the command line is applied to the dialog too, so a user's choice in a window
// that was started by the app is not recorded (the dialog and the list are always `ByUser`).
#[gpui_kit::test]
fn the_dialog_records_whatever_started_the_window(cx: &mut TestAppContext) {
    let (guard, _root) = dir();
    let (_g1, one) = dir();
    let state = guard.path().join("state");
    let window = open_in(cx, None, setup(&state, Origin::ByApp));
    window.pick_first(&one, cx);
    window.wait_for_list(&state, &[&one], cx);
}

// Break (bug): a failed opening is recorded: a missing folder, from the command line or the
// dialog. Nothing is created either: the state folder stays absent.
#[gpui_kit::test]
fn a_failed_opening_records_nothing(cx: &mut TestAppContext) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    let missing = root.join("missing");

    let window = open_in(cx, Some(&missing), setup(&state, Origin::ByUser));
    let dialog = open_in(cx, None, setup(&state, Origin::ByUser));
    dialog.pick_first(&missing, cx);
    for window in [&window, &dialog] {
        window.settle(cx);
        assert_eq!(window.folder(cx), None);
        assert_eq!(window.notices(cx).len(), 1, "the failure is shown: {:?}", window.notices(cx));
    }
    assert!(!state.exists(), "nothing is created for a failed opening");
    // The recording works in this setup: a good folder is recorded (the failures above did not just go unnoticed).
    let (_g, good) = dir();
    dialog.pick_first(&good, cx);
    dialog.wait_for_list(&state, &[&good], cx);
}

// Break (bug): a window that starts a new instance records the folder too (a double entry with the new
// process's own), or records one whose start failed.
#[gpui_kit::test]
fn a_window_that_starts_another_instance_records_nothing(cx: &mut TestAppContext) {
    let (guard, _root) = dir();
    let (_g1, one) = dir();
    let (_g2, two) = dir();
    let state = guard.path().join("state");
    let working = open_in(cx, Some(&one), setup(&state, Origin::ByUser));
    working.wait_for_list(&state, &[&one], cx);
    let before = bytes(&state).unwrap();

    // The header button opens the popup; its item opens the dialog.
    working.click("open-project", cx);
    working.click("open-folder", cx);
    working.choose(&two, cx);
    working.settle(cx);
    assert_eq!(bytes(&state), Some(before.clone()), "a started instance is recorded by its own process");

    let failing: StartInstance = Rc::new(|_| Err(std::io::Error::other("no")));
    let failed = open_projects(cx, Some(&one), setup(&state, Origin::ByUser), failing);
    failed.settle(cx);
    let before = bytes(&state).unwrap();
    failed.click("open-project", cx);
    failed.click("open-folder", cx);
    failed.choose(&two, cx);
    failed.settle(cx);
    assert_eq!(bytes(&state), Some(before), "a start that failed is not an opening");
    assert_eq!(failed.folder(cx), Some(one));
}

// Break (bug): the window writes its own copy of the list back, so what another window recorded since it
// read the list is lost.
#[gpui_kit::test]
fn two_windows_on_one_place_keep_each_others_entries(cx: &mut TestAppContext) {
    let (guard, _root) = dir();
    let (_g1, one) = dir();
    let (_g2, two) = dir();
    let state = guard.path().join("state");
    // B read the (empty) list before A recorded anything.
    let b = open_in(cx, None, setup_with_read(&state));
    let a = open_in(cx, Some(&one), setup(&state, Origin::ByUser));
    a.wait_for_list(&state, &[&one], cx);
    b.pick_first(&two, cx);
    b.wait_for_list(&state, &[&two, &one], cx);
}

// Break (bug): the default setup reads or records somewhere (the test run fills a real list), or
// reports rows or changes it cannot have. That no test reaches the real list is MC-15.
#[gpui_kit::test]
fn without_a_place_nothing_is_read_recorded_or_noticed(cx: &mut TestAppContext) {
    let none = ProjectsSetup::none();
    assert!(none.places.is_none());
    let (_guard, one) = dir();
    let (_g2, two) = dir();
    let window = open_in(cx, Some(&one), none);
    window.wait_until("the folder", cx, |a, cx| a.folder(cx) == Some(one.clone()));
    window.take(&two, Origin::ByUser, cx);
    window.settle(cx);
    assert_eq!(window.folder(cx), Some(two));
    assert_eq!(window.rows(cx), 0);
    assert_eq!(window.changed(cx), 0);
    assert!(window.notices(cx).is_empty(), "{:?}", window.notices(cx));
}

// Break (bug): the file work runs on the UI thread: the list file is already changed inside the
// synchronous update in which the window took the folder.
#[gpui_kit::test]
fn the_list_file_changes_only_after_the_background_executor_ran(cx: &mut TestAppContext) {
    let (guard, _root) = dir();
    let (_g1, one) = dir();
    let (_g2, two) = dir();
    let state = guard.path().join("state");
    let first = open_in(cx, Some(&one), setup(&state, Origin::ByUser));
    first.wait_for_list(&state, &[&one], cx);
    let before = bytes(&state).unwrap();
    let window = open_in(cx, None, setup_with_read(&state));

    let during = cx.update(|cx| {
        window.app.update(cx, |app, cx| app.open_checked(two.clone(), Origin::ByUser, cx));
        bytes(&state)
    });
    assert_eq!(during, Some(before), "no file work inside the update that took the folder");
    window.wait_for_list(&state, &[&two, &one], cx);
}

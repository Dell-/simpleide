//! A failed command-line folder leaves the window on the no-folder screen, and the list is read then.

use super::projects_support::*;
use super::*;
use ::frame::test_support::Origin;

// Break (bug): the later read meets the unreadable file and does nothing (no copy, no notice), or says the notice twice.
#[gpui_kit::test]
fn a_failed_command_line_folder_on_a_garbage_list_sets_it_aside_and_says_the_read_notice_once(cx: &mut TestAppContext) {
    let (guard, root) = dir();
    let state = guard.path().join("state");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(list_file(&state), GARBAGE).unwrap();

    let window = open_in(cx, Some(&root.join("missing")), setup(&state, Origin::ByUser));
    window.wait_until("the unreadable-list notice", cx, |a, cx| a.notices_with(CANNOT_READ_LIST, cx) == 1);
    window.settle(cx);
    let copies = kept_copies(&state);
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert_eq!(std::fs::read(&copies[0]).unwrap(), GARBAGE);
    assert!(!list_file(&state).exists());
    let name = copies[0].file_name().unwrap().to_string_lossy().into_owned();
    assert!(window.details(cx).iter().any(|d| d.contains(&name)), "{:?}", window.details(cx));
    assert_eq!(window.notices_with(CANNOT_READ_LIST, cx), 1);
    assert_eq!(window.rows(cx), 0);
}

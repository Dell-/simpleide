//! The read notice (the list cannot be read) and the save notice (it cannot be saved), once per window, naming the kept
//! file by its name.

use super::projects_support::*;
use super::*;
use ::frame::test_support::Origin;
use workbench::recent::RecentError;

/// A list the window cannot set aside: its lock name is a folder, so the lock cannot be made, root or not.
fn block_the_lock(state: &Path) {
    std::fs::create_dir_all(state.join("recent-projects.lock")).unwrap();
}

fn garbage_list(state: &Path) {
    std::fs::create_dir_all(state).unwrap();
    std::fs::write(list_file(state), GARBAGE).unwrap();
}

// Break (bug): silent loss: the garbage is overwritten or moved with no notice; a crash on bad
// input; a path where the kept file's name belongs; the detail's path drawn in the proportional font.
#[gpui_kit::test]
fn a_garbage_list_is_set_aside_and_the_read_notice_names_the_copy_by_its_name(cx: &mut TestAppContext) {
    let (guard, _root) = dir();
    let state = guard.path().join("state");
    garbage_list(&state);
    let window = open_in(cx, None, setup_with_read(&state));
    window.wait_until("the read notice", cx, |a, cx| a.notices_with(CANNOT_READ_LIST, cx) == 1);
    assert!(window.shows("open-folder-primary", cx), "the no-folder screen stays");
    assert_eq!(window.notices(cx).len(), 1);

    let copies = kept_copies(&state);
    assert_eq!(copies.len(), 1, "{copies:?}");
    assert_eq!(std::fs::read(&copies[0]).unwrap(), GARBAGE);
    assert!(!list_file(&state).exists(), "the list starts empty");
    assert_eq!(window.rows(cx), 0);

    let name = copies[0].file_name().unwrap().to_string_lossy().into_owned();
    let seconds = name.strip_prefix("recent-projects.unreadable-").unwrap();
    assert!(!seconds.is_empty() && seconds.chars().all(|c| c.is_ascii_digit()), "{name}");
    let drawn = &window.drawn(cx)[0];
    let range = drawn.detail.mono.clone().expect("the detail's path is set in the mono font");
    assert_eq!(&drawn.detail.text[range], name, "the file's name, not its path");
    let title_range = drawn.title.mono.clone().expect("the title's path is set in the mono font");
    assert!(drawn.title.text[title_range].ends_with("recent-projects"));
}

// Break (bug): the read notice names a made-up copy when none was made; the unmovable file is overwritten; the next
// opening gives no save notice.
#[gpui_kit::test]
fn when_the_list_cannot_be_moved_the_read_notice_names_the_list_and_nothing_is_overwritten(cx: &mut TestAppContext) {
    let (guard, _root) = dir();
    let (_g1, one) = dir();
    let state = guard.path().join("state");
    garbage_list(&state);
    block_the_lock(&state);
    let window = open_in(cx, None, setup_with_read(&state));
    window.wait_until("the read notice", cx, |a, cx| a.notices_with(CANNOT_READ_LIST, cx) == 1);
    let drawn = &window.drawn(cx)[0];
    let range = drawn.detail.mono.clone().expect("mono range");
    assert_eq!(&drawn.detail.text[range], "recent-projects");
    assert!(kept_copies(&state).is_empty());

    window.pick_first(&one, cx);
    window.wait_until("the save notice", cx, |a, cx| a.notices_with(CANNOT_SAVE_LIST, cx) == 1);
    window.settle(cx);
    assert_eq!(window.notices_with(CANNOT_READ_LIST, cx), 1);
    assert_eq!(window.folder(cx), Some(one));
    assert_eq!(bytes(&state), Some(GARBAGE.to_vec()));
}

// Break (bug): a failed record blocks the opening, repeats the toast, creates something, or adds the
// read notice because reading the list under a regular file fails with `Read`, not `Format`.
#[gpui_kit::test]
fn a_state_folder_that_cannot_be_made_gives_the_save_notice_once_and_the_folder_opens(cx: &mut TestAppContext) {
    let (guard, _root) = dir();
    let (_g1, one) = dir();
    let (_g2, two) = dir();
    let blocker = guard.path().join("blocker");
    std::fs::write(&blocker, "x").unwrap();
    let state = blocker.join("state");
    let window = open_in(cx, Some(&one), setup(&state, Origin::ByUser));
    window.wait_until("the save notice", cx, |a, cx| a.notices_with(CANNOT_SAVE_LIST, cx) == 1);
    assert_eq!(window.folder(cx), Some(one));
    window.take(&two, Origin::ByUser, cx);
    window.settle(cx);
    assert_eq!(window.folder(cx), Some(two), "the second opening works too");
    assert_eq!(window.notices(cx).len(), 1, "the save notice once and nothing else: {:?}", window.notices(cx));
    assert_eq!(std::fs::read(&blocker).unwrap(), b"x");
}

// As the test above, for a read-only state folder; SKIPPED where the user ignores modes (as root does).
#[cfg(unix)]
#[gpui_kit::test]
fn a_read_only_state_folder_gives_the_save_notice_once_and_the_folder_opens(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt;
    let (guard, _root) = dir();
    let (_g1, one) = dir();
    let (_g2, two) = dir();
    let state = guard.path().join("state");
    std::fs::create_dir(&state).unwrap();
    std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::write(state.join("probe"), "").is_ok() {
        eprintln!("SKIPPED: the user writes into a read-only folder (root), nothing to check");
        std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o755)).unwrap();
        return;
    }
    let window = open_in(cx, Some(&one), setup(&state, Origin::ByUser));
    window.wait_until("the save notice", cx, |a, cx| a.notices_with(CANNOT_SAVE_LIST, cx) == 1);
    window.take(&two, Origin::ByUser, cx);
    window.settle(cx);
    std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(window.folder(cx), Some(two));
    assert_eq!(window.notices(cx).len(), 1, "{:?}", window.notices(cx));
    assert_eq!(std::fs::read_dir(&state).unwrap().count(), 0);
}

// Break (bug): garbage moved aside at `simple-ide <folder>` with no notice; a second read notice; the opening not
// in the new list.
#[gpui_kit::test]
fn an_opening_on_a_garbage_list_records_in_a_new_list_and_the_read_notice_comes_once(cx: &mut TestAppContext) {
    let (guard, _root) = dir();
    let (_g1, one) = dir();
    let (_g2, two) = dir();
    let state = guard.path().join("state");
    garbage_list(&state);
    let window = open_in(cx, Some(&one), setup(&state, Origin::ByUser));
    window.wait_for_list(&state, &[&one], cx);
    window.wait_until("the read notice", cx, |a, cx| a.notices_with(CANNOT_READ_LIST, cx) == 1);
    let copies = kept_copies(&state);
    assert_eq!(copies.len(), 1);
    assert_eq!(std::fs::read(&copies[0]).unwrap(), GARBAGE);
    let name = copies[0].file_name().unwrap().to_string_lossy().into_owned();
    assert!(window.details(cx)[0].contains(&name), "{:?}", window.details(cx));

    window.take(&two, Origin::ByUser, cx);
    window.wait_for_list(&state, &[&two, &one], cx);
    window.settle(cx);
    assert_eq!(window.notices(cx).len(), 1, "{:?}", window.notices(cx));
}

// Break (bug): the read notice names a path or a copy that does not exist; a notice repeated; the unmovable bytes
// changed.
#[gpui_kit::test]
fn an_opening_that_cannot_set_the_list_aside_gives_both_notices_once(cx: &mut TestAppContext) {
    let (guard, _root) = dir();
    let (_g1, one) = dir();
    let (_g2, two) = dir();
    let state = guard.path().join("state");
    garbage_list(&state);
    block_the_lock(&state);
    let window = open_in(cx, Some(&one), setup(&state, Origin::ByUser));
    window.wait_until("both notices", cx, |a, cx| {
        a.notices_with(CANNOT_READ_LIST, cx) == 1 && a.notices_with(CANNOT_SAVE_LIST, cx) == 1
    });
    window.take(&two, Origin::ByUser, cx);
    window.settle(cx);
    assert_eq!(window.notices_with(CANNOT_READ_LIST, cx), 1);
    assert_eq!(window.notices_with(CANNOT_SAVE_LIST, cx), 1);
    assert_eq!(window.notices(cx).len(), 2);
    assert!(window.details(cx).iter().any(|d| d.contains("recent-projects") && !d.contains("unreadable-")));
    assert_eq!(bytes(&state), Some(GARBAGE.to_vec()));
    assert_eq!(window.folder(cx), Some(two));
}

// Break (bug): a notice from a window that made no copy: its own start read an error, but the file was
// repaired (readable) or removed since; `set_aside` finds nothing, no read notice, and the window reads again.
#[gpui_kit::test]
fn a_window_that_made_no_copy_shows_no_read_notice_and_reads_again(cx: &mut TestAppContext) {
    let (guard, _root) = dir();
    let (_g1, one) = dir();
    let state = guard.path().join("state");
    let stale = |state: &Path| {
        let mut projects = setup(state, Origin::ByUser);
        let error = RecentError::Format { path: list_file(state), line: 1 };
        projects.list_read_in_run = Some((workbench::recent::RecentList::default(), Some(error)));
        projects
    };
    // Gone.
    let gone = open_in(cx, None, stale(&state));
    gone.settle(cx);
    assert!(gone.notices(cx).is_empty(), "{:?}", gone.notices(cx));
    assert_eq!(gone.rows(cx), 0);
    // Readable: another window recorded a folder.
    let recorder = open_in(cx, Some(&one), setup(&state, Origin::ByUser));
    recorder.wait_for_list(&state, &[&one], cx);
    let readable = open_in(cx, None, stale(&state));
    readable.settle(cx);
    assert!(readable.notices(cx).is_empty(), "{:?}", readable.notices(cx));
    assert_eq!(readable.rows(cx), 1);
    assert!(kept_copies(&state).is_empty());
    assert_eq!(entries(&state), [one]);
}

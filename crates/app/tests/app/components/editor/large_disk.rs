//! A large tab follows its file on disk.

use std::sync::atomic::Ordering;

use editor_component::test_support::Watches;

use super::large::{CAP, Release, folder_with, large_setup, numbered_lines, numbers, size_limit};
use super::large_support::{SMALL_BLOCK, step};
use super::*;

/// Lines of ten bytes, as `numbered_lines` writes them, so that a byte offset names the same row in either.
fn lines_of(word: &str, count: usize) -> String {
    (1..=count).map(|line| format!("{word} {line:04}\n")).collect()
}

/// Another program's save: a new file renamed over the old one.
fn replace(path: &Path, text: &str) {
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, text).unwrap();
    std::fs::rename(temp, path).unwrap();
}

impl Fixture {
    pub(super) fn bar_words(&self, cx: &mut TestAppContext) -> Option<(String, String)> {
        let view = self.view(cx);
        cx.update(|cx| view.read(cx).bar_words())
    }

    pub(super) fn marked_deleted(&self, cx: &mut TestAppContext) -> bool {
        self.first_strip(cx).tabs[0].strike
    }

    pub(super) fn wait_for_lines(&self, lines: u64, cx: &mut TestAppContext) {
        self.wait_within(CAP, &format!("{lines} lines"), cx, |app, cx| app.large_lines(cx) == Some(lines));
    }

    fn wait_for_first_text(&self, text: &str, cx: &mut TestAppContext) {
        self.wait_within(CAP, &format!("{text:?} at the top"), cx, |app, cx| {
            app.large_drawn(cx).rows.first().is_some_and(|row| row.text == text)
        });
        self.frame(cx);
    }

    fn show_from_byte(&self, byte: u64, cx: &mut TestAppContext) {
        let view = self.large(cx).expect("a large view");
        cx.update(|cx| view.update(cx, |view, cx| view.show_from(byte, cx)));
        self.wait_for_top(byte, cx);
    }
}

// Breaks (bug): the numbers of the old count after Ctrl+End; a rebuild of a 4 GB log at each appended line; the view
// moved by an append.
#[gpui_kit::test]
fn appended_lines_appear_and_the_scan_goes_on_from_where_it_was(cx: &mut TestAppContext) {
    let text = numbered_lines(2_000);
    let (_guard, folder) = folder_with(&[("big.log", text.as_bytes())]);
    let path = folder.join("big.log");
    let app = opened(cx, &folder);
    let probe = large_setup(cx, size_limit(100), SMALL_BLOCK);
    let _release = Release(probe.clone());
    app.open_kept(&path, cx);
    app.wait_for_rows(cx);
    app.wait_for_lines(2_001, cx);
    app.show_from_byte(10_000, cx);
    app.wait_for_first_text("line 1001", cx);
    let before = probe.reads().len();

    // The scan goes on at the old end, and waits there.
    let old_end = text.len() as u64;
    probe.hold(old_end, 0);
    std::fs::write(&path, text + &lines_of("more", 500)).unwrap();
    app.wait_within(CAP, "the scan at the old end", cx, |_, _| probe.reads().contains(&old_end));
    app.frame(cx);
    assert_eq!(app.large_top(cx), 10_000, "the top stays");
    assert_eq!(numbers(&app.large_drawn(cx).rows)[0], Some(1_001));
    app.view_key("ctrl-end", cx);
    probe.hold(old_end + SMALL_BLOCK as u64, 0);
    probe.release(old_end);
    let tail = app.wait_for_row("the new end", cx, |row| row.text == "more 0500");
    assert!(tail.rows.iter().all(|row| row.number.is_none()), "{:?}", numbers(&tail.rows));

    probe.release_all();
    app.wait_for_lines(2_501, cx);
    app.wait_for_row("its numbers", cx, |row| row.text == "more 0500" && row.number == Some(2_500));
    let read = probe.reads()[before..].to_vec();
    assert!(!read.iter().any(|at| (2 * SMALL_BLOCK as u64..8 * SMALL_BLOCK as u64).contains(at)), "{read:?}");
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Breaks (bug): the old inode read forever; rows of the old version; "it became shorter" for a change the watch tells
// of; a gutter and a notice of the old length.
#[gpui_kit::test]
fn a_rewritten_truncated_or_replaced_file_is_shown_anew_at_the_same_byte(cx: &mut TestAppContext) {
    for change in ["rewritten", "truncated", "replaced"] {
        let (_guard, folder) = folder_with(&[("big.log", numbered_lines(2_000).as_bytes())]);
        let path = folder.join("big.log");
        let app = opened(cx, &folder);
        large_setup(cx, size_limit(100), SMALL_BLOCK);
        app.open_kept(&path, cx);
        app.wait_for_rows(cx);
        app.wait_for_lines(2_001, cx);
        app.show_from_byte(10_000, cx);
        let gutter = app.large_drawn(cx).gutter_right;
        match change {
            "rewritten" => std::fs::write(&path, lines_of("newv", 1_500)).unwrap(),
            "truncated" => std::fs::File::options().write(true).open(&path).unwrap().set_len(5_000).unwrap(),
            _ => replace(&path, &lines_of("newv", 1_500)),
        }
        if change == "truncated" {
            app.wait_for_lines(501, cx);
            app.wait_for_row("the end of what is left", cx, |row| row.number == Some(501));
            assert!(app.large_top(cx) < 5_000);
            assert!(app.large_drawn(cx).gutter_right < gutter, "a narrower gutter");
            assert_eq!(app.bar_words(cx).unwrap().0, "big.log is large (5 KB):");
        } else {
            app.wait_for_first_text("newv 1001", cx);
            app.wait_for_lines(1_501, cx);
            assert_eq!((app.large_top(cx), numbers(&app.large_drawn(cx).rows)[0]), (10_000, Some(1_001)), "{change}");
            assert_eq!(app.bar_words(cx).unwrap().0, "big.log is large (15 KB):");
        }
        assert!(app.notices(cx).is_empty(), "{change}: {:?}", app.notices(cx));
    }
}

// Breaks (bug): a Save offered for a file the view cannot write; a question at the close; a handle that keeps a deleted
// name from coming back.
#[gpui_kit::test]
fn a_deleted_file_is_marked_and_shown_as_it_was_until_it_comes_back(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with(&[("big.log", numbered_lines(2_000).as_bytes())]);
    let (path, aside) = (folder.join("big.log"), folder.join("aside"));
    let app = opened(cx, &folder);
    let probe = large_setup(cx, size_limit(100), SMALL_BLOCK);
    app.open_kept(&path, cx);
    app.wait_for_rows(cx);
    app.wait_for_lines(2_001, cx);

    // Moved away, and later back as the same file.
    std::fs::rename(&path, &aside).unwrap();
    app.wait_within(CAP, "the deleted mark", cx, |app, cx| app.marked_deleted(cx));
    app.wait_within(CAP, "the handle to close", cx, |_, _| probe.live.load(Ordering::SeqCst) == 0);
    assert_eq!(app.bar_words(cx), Some(("big.log was deleted on disk.".into(), String::new())));
    for key in ["pagedown", "ctrl-end"] {
        app.view_key(key, cx);
    }
    app.frame(cx);
    assert_eq!((app.large_top(cx), app.large_drawn(cx).rows[0].text.as_str()), (0, "line 0001"));
    assert!(!app.shows("large-loading", cx));
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));

    std::fs::rename(&aside, &path).unwrap();
    app.wait_within(CAP, "the mark to go", cx, |app, cx| !app.marked_deleted(cx));
    app.wait_within(CAP, "the rows", cx, |app, cx| !app.shows("large-loading", cx));
    assert_eq!(app.large_top(cx), 0, "the keys pressed meanwhile moved nothing");
    app.view_key("ctrl-end", cx);
    app.wait_for_row("the end", cx, |row| row.number == Some(2_001));
    assert_eq!(probe.live.load(Ordering::SeqCst), 1);

    // Removed, and written again as another file.
    std::fs::remove_file(&path).unwrap();
    app.wait_within(CAP, "the deleted mark", cx, |app, cx| app.marked_deleted(cx));
    std::fs::write(&path, lines_of("newv", 1_500)).unwrap();
    app.wait_within(CAP, "the mark to go", cx, |app, cx| !app.marked_deleted(cx));
    app.wait_for_row("the new end", cx, |row| row.text == "newv 1500");

    std::fs::remove_file(&path).unwrap();
    app.wait_within(CAP, "the deleted mark", cx, |app, cx| app.marked_deleted(cx));
    app.close_tab("big.log", cx);
    assert_eq!((app.tab_lines(cx), app.tabs(cx).len()), (None, 0), "nothing to ask");
    app.wait_within(CAP, "the thread to end", cx, |_, _| probe.live.load(Ordering::SeqCst) == 0);
}

// Breaks (bug): a toast for a truncated file that the tab has not been told of. No watch here: the failed read alone has
// the tab look.
#[gpui_kit::test]
fn a_read_past_the_end_of_a_truncated_file_looks_before_it_says_anything(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with(&[("big.log", numbered_lines(2_000).as_bytes())]);
    let path = folder.join("big.log");
    let app = opened(cx, &folder);
    cx.update(|cx| Watches::refuse_start(true, cx));
    let probe = large_setup(cx, size_limit(100), SMALL_BLOCK);
    app.open_kept(&path, cx);
    app.wait_for_rows(cx);
    app.wait_for_lines(2_001, cx);
    // The look the tab asks for after the open is answered.
    app.wait_within(CAP, "the first look", cx, |_, _| probe.opens.load(Ordering::SeqCst) == 2);
    std::fs::File::options().write(true).open(&path).unwrap().set_len(5_000).unwrap();
    let view = app.large(cx).unwrap();
    cx.update(|cx| view.update(cx, |view, cx| view.show_from(10_000, cx)));
    app.wait_for_lines(501, cx);
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Breaks (bug): a scan that a truncated file ends for good, with a toast. No watch here: the stopped scan alone has the
// tab look.
#[gpui_kit::test]
fn a_file_truncated_under_the_scan_is_read_anew_without_a_toast(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with(&[("big.log", numbered_lines(2_000).as_bytes())]);
    let path = folder.join("big.log");
    let app = opened(cx, &folder);
    cx.update(|cx| Watches::refuse_start(true, cx));
    let probe = large_setup(cx, size_limit(100), SMALL_BLOCK);
    let _release = Release(probe.clone());
    let held = 2 * SMALL_BLOCK as u64;
    probe.hold(held, 0);
    app.open_kept(&path, cx);
    app.wait_for_rows(cx);
    app.wait_within(CAP, "the held scan", cx, |_, _| probe.reads().contains(&held));
    cx.run_until_parked();
    // The look the tab asks for after the open is answered before the scan goes on, so it cannot tell of the cut.
    step(&probe, held);
    app.wait_within(CAP, "the next block", cx, |_, _| probe.reads().contains(&(held + SMALL_BLOCK as u64)));
    assert_eq!(probe.opens.load(Ordering::SeqCst), 2, "the first look");
    std::fs::File::options().write(true).open(&path).unwrap().set_len(5_000).unwrap();
    probe.release_all();
    app.wait_for_lines(501, cx);
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Breaks (bug): a change between the open and the first look that no later event tells of.
#[gpui_kit::test]
fn a_file_replaced_while_it_was_being_opened_is_shown_as_it_is_now(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with(&[("big.log", numbered_lines(2_000).as_bytes())]);
    let path = folder.join("big.log");
    let app = opened(cx, &folder);
    cx.update(|cx| Watches::refuse_start(true, cx));
    let probe = large_setup(cx, size_limit(100), SMALL_BLOCK);
    let _release = Release(probe.clone());
    probe.hold(0, 0);
    app.open_kept(&path, cx);
    app.wait_within(CAP, "the thread's first read", cx, |_, _| !probe.reads().is_empty());
    replace(&path, &lines_of("newv", 1_500));
    probe.release_all();
    app.wait_for_first_text("newv 0001", cx);
}

// Breaks (bug): "it became shorter" for a scroll made after the thread had taken over the shorter file and before the
// view heard of it.
#[gpui_kit::test]
fn a_scroll_that_fails_after_a_newer_request_says_nothing(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with(&[("big.log", numbered_lines(2_000).as_bytes())]);
    let path = folder.join("big.log");
    let app = opened(cx, &folder);
    cx.update(|cx| Watches::refuse_start(true, cx));
    let probe = large_setup(cx, size_limit(100), SMALL_BLOCK);
    let _release = Release(probe.clone());
    app.open_kept(&path, cx);
    app.wait_for_rows(cx);
    app.wait_for_lines(2_001, cx);
    app.wait_within(CAP, "the first look", cx, |_, _| probe.opens.load(Ordering::SeqCst) == 2);
    std::fs::File::options().write(true).open(&path).unwrap().set_len(5_000).unwrap();
    let view = app.large(cx).unwrap();
    let scroll = |cx: &mut TestAppContext| cx.update(|cx| view.update(cx, |view, cx| view.show_from(10_000, cx)));

    // The first scroll fails and has the tab look; the look waits at its read of the new head.
    let before = probe.reads().len();
    probe.hold(0, 0);
    scroll(cx);
    app.wait_within(CAP, "the held look", cx, |_, _| probe.reads()[before..].contains(&0));
    scroll(cx);
    probe.release_all();
    app.wait_for_lines(501, cx);
    // A round trip, so that whatever the failure asked for is answered.
    app.show_from_byte(0, cx);
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Breaks (bug): rows that cannot be read while a jump waits for the scan, said by nothing until the jump is answered.
#[gpui_kit::test]
fn rows_that_fail_under_a_waiting_reveal_are_said(cx: &mut TestAppContext) {
    let block = SMALL_BLOCK as u64;
    let (_guard, folder) = folder_with(&[("big.log", numbered_lines(2_000).as_bytes())]);
    let path = folder.join("big.log");
    let app = opened(cx, &folder);
    let probe = large_setup(cx, size_limit(100), SMALL_BLOCK);
    let _release = Release(probe.clone());
    let read = |at: u64, cx: &mut TestAppContext| {
        app.wait_within(CAP, "the held read", cx, |_, _| probe.reads().contains(&at));
    };
    probe.hold(8 * block, 0);
    app.open_kept(&path, cx);
    app.wait_for_rows(cx);
    read(8 * block, cx);
    app.view_key("ctrl-end", cx);
    step(&probe, 8 * block);
    app.wait_within(CAP, "the end", cx, |app, cx| app.large_top(cx) > 0);
    read(9 * block, cx);
    app.reveal(&path, (1_500, 1), Opening::Keep, cx);
    // The block the view's top lies in.
    *probe.fail_once.lock().unwrap() = Some(19 * block);
    let (watches, watched) = (app.watches(cx), folder.canonicalize().unwrap());
    let looks = watches.looks_of(&watched);
    replace(&path, &lines_of("newv", 2_000));
    // The look the change asks for waits behind the held read.
    app.wait_within(CAP, "the look the change asks for", cx, |_, _| watches.looks_of(&watched) > looks);
    cx.run_until_parked();
    step(&probe, 9 * block);
    read(10 * block, cx);
    cx.run_until_parked();
    step(&probe, 10 * block);
    assert_eq!(app.wait_for_toast(cx).len(), 1);
    // A thread whose held read was never released ends with a toast of its own.
    assert!(probe.live.load(Ordering::SeqCst) > 0, "the toast came from the thread's end");
    assert_eq!(app.large_lines(cx), None, "the reveal still waits for the scan");
}

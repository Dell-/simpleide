//! A file that changes, goes or cannot be read while the large view's bar is open.

use std::io::Write as _;

use super::*;

/// `std::fs::write` empties the file first, and a look at that moment takes the view to the top.
fn append(path: &Path, text: &str) {
    std::fs::OpenOptions::new().append(true).open(path).unwrap().write_all(text.as_bytes()).unwrap();
}

// Breaks (bug): a step asked before the file grew and answered after it that no longer takes the view to its match.
#[gpui_kit::test]
fn a_step_under_way_when_the_file_grows_still_shows_its_match(cx: &mut TestAppContext) {
    let needles = [2, 900].map(|line| (line, "needle"));
    let text = ten_byte_lines(1_000, &needles);
    // One place kept: the step past it has to read the file.
    let (guard, app, probe) = large_tab(cx, &text, SMALL_BLOCK, Some(1));
    let _release = Release(probe.clone());
    let folder = guard.path().canonicalize().unwrap();
    let watches = app.watches(cx);
    app.open_bar(cx);
    app.paste("needle", cx);
    app.wait_for_current("1/2", 2, cx);

    let before = probe.reads().len();
    probe.hold_all();
    app.type_key("enter", None, cx);
    app.wait_within(CAP, "the step's read", cx, |_, _| probe.reads().len() > before);
    let looks = watches.looks_of(&folder);
    std::fs::write(folder.join("big.log"), text + "more\n").unwrap();
    app.wait_within(CAP, "the look the change asks for", cx, |_, _| watches.looks_of(&folder) > looks);
    cx.run_until_parked();
    probe.release_all();
    app.wait_for_current("2", 900, cx);
}

// Breaks (bug): the answer of the query taken for that of a step asked before it came.
#[gpui_kit::test]
fn a_step_asked_before_the_querys_answer_still_shows_its_match_in_a_growing_file(cx: &mut TestAppContext) {
    let needles = [2, 900].map(|line| (line, "needle"));
    let text = ten_byte_lines(1_000, &needles);
    let (guard, app, probe) = large_tab(cx, &text, SMALL_BLOCK, Some(1));
    let _release = Release(probe.clone());
    let folder = guard.path().canonicalize().unwrap();
    let watches = app.watches(cx);
    // The step searches from the end of line 2's match, a block at a time; no other search reads at these places.
    let far = 16 + 3 * SMALL_BLOCK as u64;
    app.open_bar(cx);
    let before = probe.reads().len();
    probe.hold(0, 0);
    app.paste("needle", cx);
    app.wait_within(CAP, "the search's first read", cx, |_, _| probe.reads()[before..].contains(&0));
    app.type_key("enter", None, cx);
    assert_eq!(app.bar_status(cx), "", "precondition: the query has no answer yet");

    // The query is answered, and the step stops on its way to line 900.
    probe.hold(far, 0);
    probe.release(0);
    app.wait_within(CAP, "the step's read", cx, |_, _| probe.reads()[before..].contains(&far));
    app.wait_within(CAP, "the query's answer", cx, |app, cx| !app.bar_status(cx).is_empty());
    let looks = watches.looks_of(&folder);
    std::fs::write(folder.join("big.log"), text + "more\n").unwrap();
    app.wait_within(CAP, "the look the change asks for", cx, |_, _| watches.looks_of(&folder) > looks);
    cx.run_until_parked();
    probe.release_all();
    app.wait_for_current("2", 900, cx);
}

/// The tab with the marks of "need" on line 2, and its thread held in a step's read.
fn held_in_a_step(cx: &mut TestAppContext) -> (tempfile::TempDir, Fixture, std::sync::Arc<Probe>) {
    let needles = [2, 900].map(|line| (line, "needle"));
    let (guard, app, probe) = large_tab(cx, &ten_byte_lines(1_000, &needles), SMALL_BLOCK, Some(1));
    app.open_bar(cx);
    app.paste("need", cx);
    app.wait_for_current("1/2", 2, cx);
    let before = probe.reads().len();
    probe.hold_all();
    app.type_key("enter", None, cx);
    app.wait_within(CAP, "the step's read", cx, |_, _| probe.reads().len() > before);
    (guard, app, probe)
}

// Breaks (bug): the marks of a query no longer in the field, left for good on the rows of a file that is gone.
#[gpui_kit::test]
fn a_file_gone_before_the_new_querys_rows_keeps_no_old_marks(cx: &mut TestAppContext) {
    let (guard, app, probe) = held_in_a_step(cx);
    let _release = Release(probe.clone());
    let folder = guard.path().canonicalize().unwrap();
    let watches = app.watches(cx);
    app.refill("needle", cx);
    app.wait_for_found_marks(&[(2, 0, 4, true)], cx);
    let looks = watches.looks_of(&folder);
    std::fs::remove_file(folder.join("big.log")).unwrap();
    app.wait_within(CAP, "the look the change asks for", cx, |_, _| watches.looks_of(&folder) > looks);
    cx.run_until_parked();
    probe.release_all();
    app.wait_within(CAP, "the deleted mark", cx, |app, cx| app.marked_deleted(cx));
    app.wait_for_found_marks(&[], cx);
}

// Breaks (bug): the same where the new query's rows cannot be read.
#[gpui_kit::test]
fn rows_of_the_new_query_that_cannot_be_read_keep_no_old_marks(cx: &mut TestAppContext) {
    let (_guard, app, probe) = held_in_a_step(cx);
    let _release = Release(probe.clone());
    app.refill("needle", cx);
    app.wait_for_found_marks(&[(2, 0, 4, true)], cx);
    // Rows the thread does not hold yet; it fails to read them.
    let view = app.large(cx).unwrap();
    cx.update(|cx| view.update(cx, |view, cx| view.show_from(5_000, cx)));
    *probe.fail_from.lock().unwrap() = Some(0);
    probe.release_all();
    app.wait_for_toast(cx);
    app.wait_for_found_marks(&[], cx);
    assert_eq!(app.large_top(cx), 0, "the rows shown stay");
}

// Breaks (bug): a step that failed taken for one under way: the next line appended throws the view back to its match.
#[gpui_kit::test]
fn a_step_that_failed_does_not_move_the_view_when_the_file_grows(cx: &mut TestAppContext) {
    let needles = [2, 900].map(|line| (line, "needle"));
    let text = ten_byte_lines(1_000, &needles);
    let (guard, app, probe) = large_tab(cx, &text, SMALL_BLOCK, Some(1));
    let failing = 5 * SMALL_BLOCK as u64;
    app.open_bar(cx);
    app.paste("needle", cx);
    app.wait_for_current("1/2", 2, cx);
    *probe.fail_from.lock().unwrap() = Some(failing);
    app.type_key("enter", None, cx);
    app.wait_for_toast(cx);
    app.show_row_at(3_000, cx);

    *probe.fail_from.lock().unwrap() = None;
    append(&guard.path().join("big.log"), "needle\n");
    app.wait_for_status("1/3", cx);
    app.wait_for_reads(cx);
    assert_eq!(app.large_top(cx), 3_000);
}

// Breaks (bug): a step that fails right after another one takes away the way to that one's match: the status names a
// match the view never shows.
#[gpui_kit::test]
fn a_step_that_failed_leaves_the_match_of_the_step_before_it_coming(cx: &mut TestAppContext) {
    let needles = [2, 400, 900].map(|line| (line, "needle"));
    let (_guard, app, probe) = large_tab(cx, &ten_byte_lines(1_000, &needles), SMALL_BLOCK, Some(1));
    let _release = Release(probe.clone());
    let failing = 5 * SMALL_BLOCK as u64;
    *probe.fail_from.lock().unwrap() = Some(failing);
    app.open_bar(cx);
    app.paste("needle", cx);
    app.wait_for_status("1/2+", cx);

    let before = probe.reads().len();
    probe.hold_all();
    app.type_key("enter", None, cx);
    app.type_key("enter", None, cx);
    app.wait_within(CAP, "the first step's read", cx, |_, _| probe.reads().len() > before);
    probe.release_all();
    // The view must hear of both steps at once, so nothing of it runs until the second one has failed.
    let started = std::time::Instant::now();
    while !probe.reads()[before..].iter().any(|&at| at >= failing) {
        assert!(started.elapsed() < CAP, "the second step's read");
        std::thread::sleep(Duration::from_millis(1));
    }
    app.wait_for_current("2+", 400, cx);
}

// Breaks (bug): a query whose search was cut short with the file no longer goes to its first match in the new text.
#[gpui_kit::test]
fn a_query_still_searching_when_the_file_is_cut_short_goes_to_its_match(cx: &mut TestAppContext) {
    let (guard, app, probe) = large_tab(cx, &ten_byte_lines(1_000, &[]), SMALL_BLOCK, None);
    let _release = Release(probe.clone());
    let held = 5 * SMALL_BLOCK as u64;
    app.open_bar(cx);
    let before = probe.reads().len();
    probe.hold(held, 0);
    app.paste("needle", cx);
    app.wait_within(CAP, "the search's read", cx, |_, _| probe.reads()[before..].contains(&held));
    std::fs::write(guard.path().join("big.log"), ten_byte_lines(400, &[(300, "needle")])).unwrap();
    probe.release_all();
    app.wait_for_current("1/1", 300, cx);
}

// Breaks (bug): Enter pressed for a file that is gone kept as a step under way, which takes the view to a match that
// comes long after the file is back.
#[gpui_kit::test]
fn a_step_asked_while_the_file_is_gone_is_forgotten(cx: &mut TestAppContext) {
    let text = ten_byte_lines(1_000, &[]);
    let (guard, app, _) = large_tab(cx, &text, SMALL_BLOCK, None);
    let (path, aside) = (guard.path().join("big.log"), guard.path().join("aside"));
    app.open_bar(cx);
    app.paste("needle", cx);
    app.wait_for_status("0/0", cx);
    std::fs::rename(&path, &aside).unwrap();
    app.wait_within(CAP, "the deleted mark", cx, |app, cx| app.marked_deleted(cx));
    app.type_key("enter", None, cx);
    append(&aside, "more\n");
    std::fs::rename(&aside, &path).unwrap();
    app.wait_within(CAP, "the mark to go", cx, |app, cx| !app.marked_deleted(cx));
    app.wait_for_lines(1_002, cx);
    app.wait_for_status("0/0", cx);

    append(&path, "needle\n");
    app.wait_for_status("1/1", cx);
    app.wait_for_reads(cx);
    assert_eq!(app.large_top(cx), 0);
}

/// Lines of 200 bytes, those of `words` holding a needle: a screen of them spans several blocks.
fn wide_lines(count: usize, words: &[usize]) -> String {
    let line = |n| format!("{n:04} {:<194}\n", if words.contains(&n) { "needle" } else { "" });
    (1..=count).map(line).collect()
}

// Breaks (bug): a rewritten file whose current match stands at the same bytes, painted as another one because its rows
// came before the new search had named it.
#[gpui_kit::test]
fn a_rewritten_file_with_the_match_in_its_place_paints_it_as_current(cx: &mut TestAppContext) {
    let text = wide_lines(1_000, &[902, 905]);
    let (guard, app, probe) = large_tab(cx, &text, SMALL_BLOCK, None);
    let _release = Release(probe.clone());
    // Line 900 at the top, so that the match lies in the first block the new search reads.
    let top = 899 * 200;
    app.show_row_at(top, cx);
    app.open_bar(cx);
    app.paste("needle", cx);
    app.wait_for_current("1/2", 902, cx);

    // The rows must be answered before the new search's first turn, also those the view asks for on hearing of the
    // change. So the thread is held in its look at the file while rows are asked for, then in the marking of those.
    let shown = app.large_top(cx);
    // A block the new count reads once, far from the rows: the line scan stops there, before it numbers the rows shown
    // and has them sent again.
    let scan = 50 * SMALL_BLOCK as u64;
    probe.hold(scan, 1);
    probe.hold(0, 0);
    let before = probe.reads().len();
    std::fs::write(guard.path().join("big.log"), text.replacen("0001", "0000", 1)).unwrap();
    app.wait_within(CAP, "the held look", cx, |_, _| probe.reads()[before..].contains(&0));
    let view = app.large(cx).unwrap();
    cx.update(|cx| view.update(cx, |view, cx| view.show_from(shown, cx)));
    probe.hold(shown, 0);
    probe.release(0);
    app.wait_within(CAP, "the held marking", cx, |_, _| probe.reads()[before..].contains(&shown));
    probe.release(shown);
    app.wait_within(CAP, "the scan's held block", cx, |_, _| {
        probe.reads()[before..].iter().filter(|&&at| at == scan).count() == 2
    });
    // The match was named before that read: the view hears of it and asks for its rows before the scan goes on.
    cx.run_until_parked();
    step(&probe, scan);
    app.wait_within(CAP, "the current match painted as such", cx, |app, cx| app.current_on_screen(cx));
    assert_eq!(app.bar_status(cx), "1/2");
}

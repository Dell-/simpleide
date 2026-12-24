//! The selection and copy of the large view: the keys, the clipboard, the file changing under a selection. The
//! pointer is in `large_select_pointer.rs`.

use std::sync::atomic::Ordering;

use editor_component::test_support::Watches;
use gpui_kit::{Hsla, rgb};

use super::large::{BLOCK, CAP, Probe, Release, folder_with, large_setup, numbered_lines, size_limit};
use super::large_support::SMALL_BLOCK;
use super::shown::{COMPONENTS, file, told};
use super::*;

const WITH_TERMINAL: &[contract::Component] =
    &[file_tree_component::COMPONENT, editor_component::COMPONENT, terminal_component::COMPONENT];
/// What the clipboard holds before a key that may copy.
pub(super) const KEPT: &str = "kept";
const CUT: &str = "Only the first 16 MB were copied.";

pub(super) fn clipboard(cx: &mut TestAppContext) -> String {
    cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default()
}

pub(super) fn keep_clipboard(cx: &mut TestAppContext) {
    cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(KEPT.into())));
}

impl Fixture {
    /// What `key` puts on the clipboard.
    pub(super) fn copy_by(&self, key: &'static str, cx: &mut TestAppContext) -> String {
        keep_clipboard(cx);
        self.type_key(key, None, cx);
        self.wait_within(Duration::from_secs(60), "the copy", cx, |_, cx| clipboard(cx) != KEPT);
        clipboard(cx)
    }

    pub(super) fn copied_text(&self, cx: &mut TestAppContext) -> String {
        self.copy_by("ctrl-c", cx)
    }

    /// The drawn rows with a mark, by their place in the view.
    pub(super) fn selected_rows(&self, cx: &mut TestAppContext) -> Vec<usize> {
        self.frame(cx);
        let rows = self.large_drawn(cx).rows;
        rows.iter().enumerate().filter(|(_, row)| row.selection.is_some()).map(|(index, _)| index).collect()
    }

    /// The thread answers what it is asked in turn: two places shown one after the other leave it nothing to answer.
    pub(super) fn round_trips(&self, cx: &mut TestAppContext) {
        self.view_key("ctrl-end", cx);
        self.wait_within(CAP, "the end", cx, |app, cx| app.large_top(cx) > 0);
        self.view_key("ctrl-home", cx);
        self.wait_for_top(0, cx);
    }
}

/// The large tab of `text` in a folder of its own, with its rows drawn and its lines counted.
pub(super) fn large_tab(
    cx: &mut TestAppContext,
    name: &str,
    text: &str,
    block: usize,
) -> (tempfile::TempDir, Fixture, std::sync::Arc<Probe>) {
    let (guard, folder) = folder_with(&[(name, text.as_bytes())]);
    let app = opened(cx, &folder);
    let probe = large_setup(cx, size_limit(100), block);
    app.open_kept(&folder.join(name), cx);
    app.wait_for_rows(cx);
    app.wait_for_scan(cx);
    app.frame(cx);
    (guard, app, probe)
}

// Breaks (bug): Ctrl+A that selects the rows shown only; a copy key not bound; a Shift key that moves the near end, moves
// by the wrong unit, or leaves the far end out of sight.
#[gpui_kit::test]
fn ctrl_a_copies_the_file_and_the_shift_keys_move_the_far_end(cx: &mut TestAppContext) {
    let text = numbered_lines(2_000);
    let (_guard, app, _) = large_tab(cx, "big.log", &text, SMALL_BLOCK);
    app.view_key("ctrl-a", cx);
    for key in ["ctrl-c", "ctrl-insert", "cmd-c"] {
        assert_eq!(app.copy_by(key, cx), text, "{key}");
    }

    // "ne", columns 2 to 4 of the third line.
    app.drag(app.column_at(2, 2, cx), app.column_at(2, 4, cx), cx);
    assert_eq!(app.copied_text(cx), "ne");
    for (key, expected) in [
        ("shift-down", "ne 0003\nline"),
        ("shift-up", "ne"),
        ("shift-up", " 0002\nli"),
        ("shift-down", "ne"),
        ("shift-end", "ne 0003"),
        ("shift-home", "li"),
    ] {
        app.view_key(key, cx);
        assert_eq!(app.copied_text(cx), expected, "{key}");
    }

    app.view_key("ctrl-shift-end", cx);
    app.wait_for_row("the file's end", cx, |row| row.number == Some(2_001));
    assert_eq!(app.copied_text(cx), text[22..]);
    app.view_key("ctrl-shift-home", cx);
    app.wait_for_first(1, cx);
    assert_eq!(app.copied_text(cx), "line 0001\nline 0002\nli");

    let full = app.full(cx) as usize;
    app.drag(app.column_at(2, 2, cx), app.column_at(2, 4, cx), cx);
    app.view_key("shift-pagedown", cx);
    let paged = app.copied_text(cx);
    let down = paged.lines().count() - 1;
    assert!((full - 2..=full).contains(&down), "{down} lines of a view of {full}");
    assert!(paged.starts_with("ne 0003\n") && paged.ends_with("\nline"), "{paged:?}");
    app.wait_for_row("the far end", cx, |row| row.number == Some(3 + down as u64) && row.selection.is_some());
    app.view_key("shift-pageup", cx);
    assert_eq!(app.copied_text(cx), "ne");

    app.view_key("ctrl-home", cx);
    app.wait_for_first(1, cx);
    app.drag(app.column_at(2, 2, cx), app.column_at(2, 4, cx), cx);
    for _ in 0..full {
        app.view_key("shift-down", cx);
    }
    app.wait_within(CAP, "the far end in view", cx, |app, cx| app.large_top(cx) > 0);
}

// Breaks (bug): a binding outside the large view's context, which takes Ctrl+A or Ctrl+C from a text tab or a terminal,
// or copies the large tab's selection from another pane.
#[gpui_kit::test]
fn the_selection_keys_act_in_the_large_view_only(cx: &mut TestAppContext) {
    let text = numbered_lines(200);
    let (_guard, folder) = folder_with(&[("big.log", text.as_bytes()), ("a.txt", b"short\n")]);
    // The bytes the terminal's program is given, with the line discipline out of the way.
    std::fs::write(folder.join("r"), "stty raw -echo\necho ready\nhead -c 2 | od -An -tx1 > got\nstty sane\n").unwrap();
    let app = open_list(cx, WITH_TERMINAL, Some(&folder));
    app.wait_for_files("listing", cx, |a, cx| !a.tree_names(cx).is_empty());
    large_setup(cx, size_limit(100), BLOCK);
    app.open_kept(&folder.join("big.log"), cx);
    app.wait_for_rows(cx);
    app.view_key("ctrl-a", cx);
    assert_eq!(app.copied_text(cx), text);

    app.open_kept(&folder.join("a.txt"), cx);
    app.wait_for_editor_text("short\n", cx);
    keep_clipboard(cx);
    app.type_key("ctrl-a", None, cx);
    app.type_key("ctrl-c", None, cx);
    assert_eq!(clipboard(cx), "short\n", "the text tab's own");

    app.select_tab("sh 1", cx);
    app.run("sh r", cx);
    app.wait_for_text("ready", cx);
    keep_clipboard(cx);
    app.keys("ctrl-a ctrl-c", cx);
    let got = folder.join("got");
    app.wait_until("the bytes", cx, |_, _| std::fs::read_to_string(&got).is_ok_and(|got| got == " 01 03\n"));
    assert_eq!(clipboard(cx), KEPT);
}

// Breaks (bug): a silent cut; an unbounded clipboard; the sentence at a copy of exactly the bound, or one that stays
// after a later copy.
#[gpui_kit::test]
fn a_copy_over_16_mib_is_cut_and_the_notice_says_so_until_the_next_one(cx: &mut TestAppContext) {
    const MIB: usize = 1 << 20;
    // Lines of 1 KiB.
    let line = "x".repeat(1_023) + "\n";
    for (lines, cut) in [(16 * 1_024, false), (17 * 1_024, true)] {
        let text = line.repeat(lines);
        let (_guard, app, _) = large_tab(cx, "big.log", &text, BLOCK);
        app.view_key("ctrl-a", cx);
        let copied = app.copied_text(cx);
        assert!(copied == text[..16 * MIB], "{lines} lines: {} bytes", copied.len());
        app.frame(cx);
        let (lead, rest) = app.bar_words(cx).expect("the large notice");
        let file_words = if cut { &rest } else { &lead };
        assert!(file_words.starts_with("big.log is large ("), "{lines} lines: {lead} | {rest}");
        assert!(rest.contains("read-only, read in parts"), "{rest}");
        assert_eq!(lead == CUT, cut, "{lines} lines: {lead}");
        if cut {
            app.drag(app.column_at(0, 1, cx), app.column_at(0, 4, cx), cx);
            assert_eq!(app.copied_text(cx), "xxx");
            app.wait_within(CAP, "the sentence to go", cx, |app, cx| {
                app.bar_words(cx).is_some_and(|(lead, _)| lead != CUT)
            });
        }
    }
}

/// Lines of ten bytes, as `numbered_lines` writes them.
fn lines_of(word: &str, count: usize) -> String {
    (1..=count).map(|line| format!("{word} {line:04}\n")).collect()
}

/// Holds the copy of the whole file at a block the view does not read, and returns that block's offset.
fn held_copy_of_all(app: &Fixture, probe: &Probe, cx: &mut TestAppContext) -> u64 {
    let held = 10 * SMALL_BLOCK as u64;
    app.view_key("ctrl-a", cx);
    assert!(!app.selected_rows(cx).is_empty(), "a selection stands");
    let before = probe.reads().len();
    probe.hold(held, 0);
    keep_clipboard(cx);
    app.view_key("ctrl-c", cx);
    app.wait_within(CAP, "the held copy", cx, |_, _| probe.reads()[before..].contains(&held));
    held
}

// Breaks (bug): bytes of the new file, cut at old offsets, on the clipboard; a selection kept over another file's text.
#[gpui_kit::test]
fn a_rewritten_file_drops_the_selection_and_the_copy_that_was_running(cx: &mut TestAppContext) {
    for (watched, copying) in [(true, false), (true, true), (false, true)] {
        let case = format!("watched {watched}, copying {copying}");
        let (_guard, folder) = folder_with(&[("big.log", numbered_lines(2_000).as_bytes())]);
        let path = folder.join("big.log");
        let app = opened(cx, &folder);
        cx.update(|cx| Watches::refuse_start(!watched, cx));
        let probe = large_setup(cx, size_limit(100), SMALL_BLOCK);
        let _release = Release(probe.clone());
        app.open_kept(&path, cx);
        app.wait_for_rows(cx);
        app.wait_for_scan(cx);
        // The look the tab asks for after the open is answered.
        app.wait_within(CAP, "the first look", cx, |_, _| probe.opens.load(Ordering::SeqCst) >= 2);
        let held = if copying {
            held_copy_of_all(&app, &probe, cx)
        } else {
            app.drag(app.column_at(1, 0, cx), app.column_at(2, 4, cx), cx);
            assert_eq!(app.selected_rows(cx), [1, 2], "a selection stands");
            keep_clipboard(cx);
            0
        };
        std::fs::write(&path, lines_of("newv", 1_500)).unwrap();
        cx.run_until_parked();
        if copying {
            probe.release(held);
        }
        app.wait_within(CAP, &case, cx, |app, cx| app.large_lines(cx) == Some(1_501));
        app.wait_within(CAP, "the mark to go", cx, |app, cx| app.selected_rows(cx).is_empty());
        app.view_key("ctrl-c", cx);
        app.round_trips(cx);
        assert_eq!(clipboard(cx), KEPT, "{case}");
        assert!(app.notices(cx).is_empty(), "{case}: {:?}", app.notices(cx));
    }
}

// Breaks (bug): a selection, or a copy running, dropped at every line of a growing log; a selection of the whole file that
// grows with it.
#[gpui_kit::test]
fn an_appended_file_keeps_the_selection_and_the_copy_that_was_running(cx: &mut TestAppContext) {
    let text = numbered_lines(2_000);
    let (guard, app, probe) = large_tab(cx, "big.log", &text, SMALL_BLOCK);
    let _release = Release(probe.clone());
    let path = guard.path().join("big.log");
    app.drag(app.column_at(1, 0, cx), app.column_at(2, 4, cx), cx);
    assert_eq!(app.selected_rows(cx), [1, 2]);
    let more = text + &lines_of("more", 500);
    std::fs::write(&path, &more).unwrap();
    app.wait_within(CAP, "the new lines", cx, |app, cx| app.large_lines(cx) == Some(2_501));
    assert_eq!(app.selected_rows(cx), [1, 2]);
    assert_eq!(app.copied_text(cx), "line 0002\nline");

    let held = held_copy_of_all(&app, &probe, cx);
    std::fs::write(&path, more.clone() + &lines_of("last", 100)).unwrap();
    probe.release(held);
    app.wait_within(CAP, "the copy", cx, |_, cx| clipboard(cx) != KEPT);
    let copied = clipboard(cx);
    assert!(copied == more, "{} bytes, expected {}", copied.len(), more.len());
}

// Breaks (bug): a copy that clears the clipboard or says nothing when the file cannot be read, or one from a deleted file
// that empties the clipboard; the selection lost with the file.
#[gpui_kit::test]
fn a_copy_that_cannot_be_made_leaves_the_clipboard(cx: &mut TestAppContext) {
    let (_guard, app, probe) = large_tab(cx, "big.log", &numbered_lines(2_000), SMALL_BLOCK);
    *probe.fail_from.lock().unwrap() = Some(10 * SMALL_BLOCK as u64);
    app.view_key("ctrl-a", cx);
    keep_clipboard(cx);
    app.view_key("ctrl-c", cx);
    assert_eq!(app.wait_for_toast(cx).len(), 1);
    *probe.fail_from.lock().unwrap() = None;
    app.round_trips(cx);
    assert_eq!((clipboard(cx), app.notices(cx).len()), (KEPT.to_string(), 1));

    let (guard, app, _) = large_tab(cx, "gone.log", &numbered_lines(2_000), SMALL_BLOCK);
    app.drag(app.column_at(1, 0, cx), app.column_at(2, 4, cx), cx);
    std::fs::remove_file(guard.path().join("gone.log")).unwrap();
    app.wait_within(CAP, "the deleted mark", cx, |app, cx| app.first_strip(cx).tabs[0].strike);
    assert_eq!(app.selected_rows(cx), [1, 2], "the selection stays on the rows shown");
    keep_clipboard(cx);
    app.view_key("ctrl-c", cx);
    app.frame(cx);
    assert_eq!(clipboard(cx), KEPT);
    assert!(app.notices(cx).is_empty(), "{:?}", app.notices(cx));
}

// Breaks (bug): the chat given a place counted in rows or bytes, or no file at all while a large tab has a selection.
#[gpui_kit::test]
fn the_listener_hears_the_large_file_with_no_selection(cx: &mut TestAppContext) {
    let (_guard, folder) = folder_with(&[("big.log", numbered_lines(200).as_bytes()), ("a.txt", b"a\n")]);
    let big = folder.join("big.log");
    let app = open_list(cx, COMPONENTS, Some(&folder));
    large_setup(cx, size_limit(100), BLOCK);
    told(&app, cx);
    app.open_kept(&big, cx);
    app.wait_for_rows(cx);
    assert_eq!(told(&app, cx), [file(&big, true)]);
    app.drag(app.column_at(1, 0, cx), app.column_at(2, 4, cx), cx);
    assert_eq!(app.selected_rows(cx), [1, 2], "a selection stands");
    assert_eq!(told(&app, cx), []);
    app.open_kept(&folder.join("a.txt"), cx);
    app.wait_for_editor_text("a\n", cx);
    told(&app, cx);
    app.select_tab("big.log", cx);
    assert_eq!(told(&app, cx), [file(&big, true)], "gone back to, with its selection standing");
}

// Breaks (bug): a notice that still says a copy was cut when the file it was cut from is another one.
#[gpui_kit::test]
fn a_rewritten_file_takes_the_cut_sentence_away(cx: &mut TestAppContext) {
    let text = ("x".repeat(1_023) + "\n").repeat(17 * 1_024);
    let (guard, app, _) = large_tab(cx, "big.log", &text, BLOCK);
    app.view_key("ctrl-a", cx);
    app.copied_text(cx);
    app.wait_within(CAP, "the sentence", cx, |app, cx| app.bar_words(cx).is_some_and(|(lead, _)| lead == CUT));
    std::fs::write(guard.path().join("big.log"), numbered_lines(200)).unwrap();
    app.wait_within(CAP, "the new file", cx, |app, cx| app.large_lines(cx) == Some(201));
    let lead = app.bar_words(cx).expect("the large notice").0;
    assert!(lead.starts_with("big.log is large ("), "{lead}");
}

// Breaks (bug): Shift keys that do nothing after a click, or that start a selection from nothing.
#[gpui_kit::test]
fn the_shift_keys_start_from_the_last_click(cx: &mut TestAppContext) {
    let text = numbered_lines(2_000);
    let (_guard, app, _) = large_tab(cx, "big.log", &text, SMALL_BLOCK);
    keep_clipboard(cx);
    for key in ["shift-down", "shift-end", "ctrl-shift-end", "ctrl-c"] {
        app.view_key(key, cx);
    }
    app.round_trips(cx);
    assert_eq!((clipboard(cx).as_str(), app.selected_rows(cx)), (KEPT, vec![]), "no click yet");

    for (key, expected) in [("shift-down", "ne 0003\nli"), ("shift-end", "ne 0003"), ("ctrl-shift-home", &text[..22])] {
        app.drag(app.column_at(2, 2, cx), app.column_at(2, 2, cx), cx);
        app.view_key(key, cx);
        assert_eq!(app.copied_text(cx), expected, "{key}");
        app.view_key("ctrl-home", cx);
        app.wait_for_first(1, cx);
    }
    app.drag(app.column_at(2, 2, cx), app.column_at(2, 2, cx), cx);
    app.view_key("ctrl-shift-end", cx);
    app.wait_for_row("the file's end", cx, |row| row.number == Some(2_001));
    assert_eq!(app.copied_text(cx), text[22..]);
}

// Breaks (bug): a selection of the whole file that grows with it.
#[gpui_kit::test]
fn ctrl_a_selects_what_the_file_held_when_it_was_pressed(cx: &mut TestAppContext) {
    let text = numbered_lines(2_000);
    let (guard, app, _) = large_tab(cx, "big.log", &text, SMALL_BLOCK);
    app.view_key("ctrl-a", cx);
    std::fs::write(guard.path().join("big.log"), text.clone() + &lines_of("more", 500)).unwrap();
    app.wait_within(CAP, "the new lines", cx, |app, cx| app.large_lines(cx) == Some(2_501));
    assert_eq!(app.copied_text(cx), text);
    app.view_key("ctrl-end", cx);
    app.wait_for_row("the new end", cx, |row| row.text == "more 0500");
    assert_eq!(app.selected_rows(cx), [] as [usize; 0], "appended lines are not marked");
    app.view_key("shift-up", cx);
    assert_eq!(app.copied_text(cx), text[..text.len() - 10]);
}

// Breaks (bug): a Ctrl+C pressed while the end of a line is looked for, dropped in silence by a click.
#[gpui_kit::test]
fn a_copy_waiting_for_a_lines_end_is_made_after_a_click(cx: &mut TestAppContext) {
    let long = "0123456789".repeat(104_858);
    let (_guard, app, probe) = large_tab(cx, "big.log", &format!("{long}\n{}", numbered_lines(200)), BLOCK);
    let _release = Release(probe.clone());
    let held = 8 * BLOCK as u64;
    let before = probe.reads().len();
    probe.hold(held, 0);
    let at = app.column_at(0, 3, cx);
    app.click_times(at, 3, cx);
    app.wait_within(CAP, "the line's end being looked for", cx, |_, _| probe.reads()[before..].contains(&held));
    keep_clipboard(cx);
    app.view_key("ctrl-c", cx);
    app.click_times(app.column_at(1, 1, cx), 1, cx);
    probe.release_all();
    app.wait_within(CAP, "the copy", cx, |_, cx| clipboard(cx) != KEPT);
    assert!(clipboard(cx) == long, "{} bytes, expected {}", clipboard(cx).len(), long.len());
}

// Breaks (bug): a Ctrl+C pressed while the end of a line is looked for, dropped in silence when that read fails.
#[gpui_kit::test]
fn a_copy_waiting_for_a_lines_end_that_cannot_be_read_takes_what_is_marked(cx: &mut TestAppContext) {
    let long = "0123456789".repeat(104_858);
    let (_guard, app, probe) = large_tab(cx, "big.log", &format!("{long}\n"), BLOCK);
    let _release = Release(probe.clone());
    let held = 8 * BLOCK as u64;
    app.drag(app.column_at(0, 2, cx), app.column_at(0, 5, cx), cx);
    let before = probe.reads().len();
    probe.hold(held, 0);
    app.view_key("shift-end", cx);
    app.wait_within(CAP, "the line's end being looked for", cx, |_, _| probe.reads()[before..].contains(&held));
    keep_clipboard(cx);
    app.view_key("ctrl-c", cx);
    *probe.fail_from.lock().unwrap() = Some(held);
    probe.release_all();
    app.wait_within(CAP, "the copy", cx, |_, cx| clipboard(cx) != KEPT);
    assert_eq!(clipboard(cx), "234");
}

// Breaks (bug): a Ctrl+C pressed while the end of a line is looked for, lost or made of another text by a double click.
#[gpui_kit::test]
fn a_copy_waiting_for_a_lines_end_is_made_after_a_double_click(cx: &mut TestAppContext) {
    let long = "0123456789".repeat(104_858);
    let (_guard, app, probe) = large_tab(cx, "big.log", &format!("short\n{long}\n"), BLOCK);
    let _release = Release(probe.clone());
    let held = 8 * BLOCK as u64;
    let before = probe.reads().len();
    probe.hold(held, 0);
    app.click_times(app.column_at(1, 3, cx), 3, cx);
    app.wait_within(CAP, "the line's end being looked for", cx, |_, _| probe.reads()[before..].contains(&held));
    keep_clipboard(cx);
    app.view_key("ctrl-c", cx);
    app.click_times(app.column_at(0, 1, cx), 2, cx);
    probe.release_all();
    app.wait_within(CAP, "the copy", cx, |_, cx| clipboard(cx) != KEPT);
    assert!(clipboard(cx) == long, "{} bytes, expected {}", clipboard(cx).len(), long.len());
    app.wait_within(CAP, "the word", cx, |app, cx| app.selected_rows(cx) == [0]);
    assert_eq!(app.copied_text(cx), "short");
}

/// A Ctrl+C for a line whose end is not found yet, then a double click and Ctrl+C on "short", then `gestures`.
fn second_copy_before_the_first_is_made(cx: &mut TestAppContext, gestures: impl Fn(&Fixture, &mut TestAppContext)) {
    let long = "0123456789".repeat(104_858);
    let (_guard, app, probe) = large_tab(cx, "big.log", &format!("short\nother\n{long}\n"), BLOCK);
    let _release = Release(probe.clone());
    let held = 8 * BLOCK as u64;
    let before = probe.reads().len();
    probe.hold(held, 0);
    app.click_times(app.column_at(2, 3, cx), 3, cx);
    app.wait_within(CAP, "the line's end being looked for", cx, |_, _| probe.reads()[before..].contains(&held));
    keep_clipboard(cx);
    app.view_key("ctrl-c", cx);
    app.click_times(app.column_at(0, 1, cx), 2, cx);
    app.view_key("ctrl-c", cx);
    gestures(&app, cx);
    probe.release_all();
    app.wait_within(CAP, "the copy", cx, |_, cx| clipboard(cx) != KEPT);
    let copied = clipboard(cx);
    assert!(copied == "short", "{} bytes: {:?}", copied.len(), copied.get(..20));
}

// Breaks (bug): a second Ctrl+C during one slow look, lost by the double clicks that follow it.
#[gpui_kit::test]
fn a_second_copy_outlives_a_further_double_click(cx: &mut TestAppContext) {
    second_copy_before_the_first_is_made(cx, |app, cx| app.click_times(app.column_at(1, 1, cx), 2, cx));
}

// Breaks (bug): the same Ctrl+C made of the whole file.
#[gpui_kit::test]
fn a_second_copy_outlives_a_click_and_ctrl_a(cx: &mut TestAppContext) {
    second_copy_before_the_first_is_made(cx, |app, cx| {
        app.click_times(app.column_at(1, 1, cx), 1, cx);
        app.view_key("ctrl-a", cx);
    });
}

// Breaks (bug): Ctrl+Shift+End that takes the file's end at the time of a later copy.
#[gpui_kit::test]
fn ctrl_shift_end_selects_what_the_file_held_when_it_was_pressed(cx: &mut TestAppContext) {
    let text = numbered_lines(2_000);
    let (guard, app, _) = large_tab(cx, "big.log", &text, SMALL_BLOCK);
    app.drag(app.column_at(2, 2, cx), app.column_at(2, 2, cx), cx);
    app.view_key("ctrl-shift-end", cx);
    std::fs::write(guard.path().join("big.log"), text.clone() + &lines_of("more", 500)).unwrap();
    app.wait_within(CAP, "the new lines", cx, |app, cx| app.large_lines(cx) == Some(2_501));
    assert_eq!(app.copied_text(cx), text[22..]);
}

/// The mark's colour in the view with the keys and without them.
pub(super) fn mark_colors() -> (Hsla, Hsla) {
    (rgb(0x264f78).into(), rgb(0x3a3d41).into())
}

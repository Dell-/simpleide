//! Replace and Replace All: one match, every match as one undo step with the places kept, and what is never written over.

use std::os::unix::fs::{MetadataExt, PermissionsExt};

use gpui_kit::{Context, Window};

use super::*;

/// The bar open with its replace row, the fields filled, the search field focused.
fn replacing(app: &Fixture, search: &str, replacement: &str, cx: &mut TestAppContext) {
    app.type_key("ctrl-h", None, cx);
    app.paste(search, cx);
    app.type_key("tab", None, cx);
    app.refill(replacement, cx);
    app.type_key("shift-tab", None, cx);
}

impl Fixture {
    /// Asks the view for a replacement whatever the tab's state and the buttons'.
    pub(super) fn ask(&self, what: fn(&mut TextView, &mut Window, &mut Context<TextView>), cx: &mut TestAppContext) {
        let view = self.view(cx);
        cx.update_window(self.window.into(), |_, window, cx| view.update(cx, |view, cx| what(view, window, cx)))
            .unwrap();
        self.run_and_draw(cx);
    }
}

// Breaks (bug): "Replace" takes another match than the current one, leaves the current one behind, or reads `$1` as a
// group with the expression toggle off, or puts it in as typed with the toggle on.
#[gpui_kit::test]
fn replace_takes_the_current_match_and_goes_to_the_next(cx: &mut TestAppContext) {
    let (_guard, _, app) = active_text("needle one\nneedle two\nneedle three\n", cx);
    replacing(&app, "needle", "pin", cx);
    app.click("find-replace-one", cx);
    app.run_and_draw(cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("pin one\nneedle two\nneedle three\n"));
    assert_eq!((app.status(cx).as_str(), app.selection_string(cx).as_str()), ("1/2", "needle"));
    assert_eq!(app.find_marks(cx), (vec![8..14], vec![19..25]));

    app.type_key("tab", None, cx);
    app.refill("$1", cx);
    app.click("find-replace-one", cx);
    app.run_and_draw(cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("pin one\n$1 two\nneedle three\n"));

    app.click("find-expression", cx);
    app.type_key("ctrl-f", None, cx);
    app.refill("(need)le three", cx);
    app.click("find-replace-one", cx);
    app.run_and_draw(cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("pin one\n$1 two\nneed\n"));
}

// Breaks (bug): the found groups put in by one of the two buttons only, or a "Replace All" of several undo steps.
#[gpui_kit::test]
fn replace_and_replace_all_put_in_the_found_groups(cx: &mut TestAppContext) {
    let (_guard, _, app) = active_text("a=1\nb=2\nc=3\n", cx);
    replacing(&app, r"(\w+)=(\w+)", "$2=$1", cx);
    app.click("find-expression", cx);
    app.click("find-replace-one", cx);
    app.run_and_draw(cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("1=a\nb=2\nc=3\n"));
    app.click("find-replace-all", cx);
    app.run_and_draw(cx);
    // "Replace All" takes every match, the one already turned round among them.
    assert_eq!(app.editor_text(cx).as_deref(), Some("a=1\n2=b\n3=c\n"));
    app.type_key("escape", None, cx);
    app.type_key("ctrl-z", None, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("1=a\nb=2\nc=3\n"));
}

/// Lines "line 1" to "line 300" with `xx` in lines 10, 20 and 30, and each of them replaced by `by`.
fn rows(by: &str) -> String {
    let line = |n| if [10, 20, 30].contains(&n) { format!("row {by} of {n}\n") } else { format!("line {n}\n") };
    (1..=300).map(line).collect()
}

// Breaks (bug): three undo steps; a cursor left at its old byte offset, in other text; a view that jumps; a second way
// to keep a place beside the reload's.
#[gpui_kit::test]
fn replace_all_is_one_undo_step_and_the_cursor_and_the_view_stay_on_their_text(cx: &mut TestAppContext) {
    // The cursor asked for (1-based) and where it is, 0-based: in an unchanged line below the matches, and in a changed
    // line after the match, where it keeps its column of characters.
    for (asked, cursor) in [((200, 6), (199, 5)), ((20, 10), (19, 9))] {
        let (_guard, folder, app) = active_text(&rows("xx"), cx);
        replacing(&app, "xx", "yyyyyyyy", cx);
        app.reveal(&folder.join("a.txt"), asked, Opening::Reveal, cx);
        app.wait_for_cursor(cursor, cx);
        let top = app.scrolled(cx);
        app.click("find-replace-all", cx);
        app.run_and_draw(cx);
        assert_eq!(app.editor_text(cx), Some(rows("yyyyyyyy")));
        assert_eq!(app.cursor_at(cx), Some(cursor), "asked {asked:?}");
        assert_eq!(app.scrolled(cx), top, "the same line at the top");

        app.type_key("ctrl-f", None, cx);
        app.type_key("escape", None, cx);
        app.type_key("ctrl-z", None, cx);
        assert_eq!(app.editor_text(cx), Some(rows("xx")), "one undo gives the old text");
    }
}

// Breaks (bug): a read-only file's text changed, by a bar that offers to replace or by a replacement that does not check
// the lock (the kit's `replace` changes a read-only text too).
#[gpui_kit::test]
fn a_read_only_tab_has_no_replace_parts_and_no_replacement_changes_it(cx: &mut TestAppContext) {
    if std::fs::metadata("/proc/self").is_ok_and(|me| me.uid() == 0) {
        eprintln!("SKIPPED: root may write a 0444 file");
        return;
    }
    let (_guard, folder) = dir();
    let path = folder.join("ro.txt");
    std::fs::write(&path, "needle\n").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
    let app = opened(cx, &folder);
    app.open_file(path.to_str().unwrap(), Opening::Keep, cx);
    app.wait_for_editor_text("needle\n", cx);
    app.click_text(cx);
    app.type_key("ctrl-h", None, cx);
    assert_eq!(app.find_bar(cx), (true, false));
    for id in ["find-replace-toggle", "find-replace-one", "find-replace-all"] {
        assert!(!app.shows(id, cx), "{id}");
    }
    app.paste("needle", cx);
    assert_eq!(app.status(cx), "1/1", "precondition: a match to replace");
    app.ask(TextView::ask_replace, cx);
    app.ask(TextView::ask_replace_all, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("needle\n"));
}

// Breaks (bug, the user's file damaged): a match that a piece of a long line cut, false or partial, written over.
#[gpui_kit::test]
fn a_cut_match_is_said_and_never_written_over(cx: &mut TestAppContext) {
    // The first piece of a line ends at 1 MiB; the run of `z` starts more than 64 KiB before that and goes on after it,
    // and the line goes on after the run, so `z+$` has no match in this line.
    let text = format!("{}{}{}\n", "a".repeat((1 << 20) - 70_000), "z".repeat(80_000), "a".repeat(100));
    let (_guard, _, app) = active_text(&text, cx);
    app.type_key("ctrl-h", None, cx);
    app.click("find-expression", cx);
    app.type_key("ctrl-f", None, cx);
    app.refill("z+$", cx);
    assert_eq!(app.status_shown(cx).note, Some("Matches over 64 KB are cut."));
    assert!(app.disabled("find-replace-one", cx) && app.disabled("find-replace-all", cx));
    app.ask(TextView::ask_replace, cx);
    app.ask(TextView::ask_replace_all, cx);
    assert!(app.editor_text(cx).as_deref() == Some(text.as_str()), "the text is as it was");
}

// Breaks (bug, the user's typing lost): a new text made from the older one put over what was typed meanwhile; or two
// replacements at once.
#[gpui_kit::test]
fn replace_all_keeps_what_was_typed_while_it_ran_and_runs_once(cx: &mut TestAppContext) {
    let (_guard, _, app) = active_text("needle one\nneedle two\n", cx);
    replacing(&app, "needle", "pin", cx);
    let hold = cx.update(|cx| Hold::new(Step::Replace, cx));
    app.click("find-replace-all", cx);
    app.run_and_draw(cx);
    app.click("find-replace-all", cx);
    app.run_and_draw(cx);
    assert_eq!(hold.arrived(), 1, "a second press while one runs does nothing");

    app.click_text(cx);
    app.type_key("ctrl-home", None, cx);
    app.type_key("q", Some("q"), cx);
    drop(hold);
    app.run_and_draw(cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("qpin one\npin two\n"));
}

// Breaks (bug): an empty replacement that does nothing, or a "Replace" that takes two undo steps.
#[gpui_kit::test]
fn an_empty_replacement_deletes_and_one_undo_gives_the_match_back(cx: &mut TestAppContext) {
    let text = "a needle b\nneedle\n";
    let (_guard, _, app) = active_text(text, cx);
    replacing(&app, "needle", "", cx);
    app.click("find-replace-one", cx);
    app.run_and_draw(cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some("a  b\nneedle\n"));
    app.type_key("escape", None, cx);
    app.type_key("ctrl-z", None, cx);
    assert_eq!(app.editor_text(cx).as_deref(), Some(text));
}

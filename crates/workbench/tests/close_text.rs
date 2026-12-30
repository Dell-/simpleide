//! The words of the two close questions, letter for letter. The expected strings are
//! written here by hand; nothing is computed by the code under test.

use workbench::close_text::{
    Act, ROW_LIMIT, Row, Running, TERMINALS_KEPT, UnsavedFile, restart_block, restart_rows, tab_question, unsaved_line,
    unsaved_tab_question, unsaved_window_question, window_question,
};

fn row(label: &str, running: Running) -> Row {
    Row { label: label.to_string(), running }
}

fn front(label: &str, name: &str) -> Row {
    row(label, Running::Front(Some(name.to_string())))
}

// Breaks: a changed word in the tab's popover: the title, a row form, the muted line, a button. The words
// are fixed, so the table pins each form once.
#[test]
fn the_tab_question_words_are_fixed_for_each_state() {
    let table = [
        (Running::Front(Some("sleep".into())), "sleep is running in bash 2.", "Close Terminal ends it."),
        (Running::Front(None), "a program is running in bash 2.", "Close Terminal ends it."),
        (
            Running::Background(Some("sleep".into())),
            "sleep is running in the background in bash 2.",
            "Close Terminal ends it.",
        ),
        (Running::Background(None), "a program is running in the background in bash 2.", "Close Terminal ends it."),
        (
            Running::Unknown,
            "Cannot tell whether a program is running in bash 2.",
            "Close Terminal ends what runs there.",
        ),
        (Running::Idle, "No program is running in bash 2 any more.", "Close Terminal closes it."),
    ];
    for (running, line, detail) in table {
        let q = tab_question(&row("bash 2", running.clone()));
        assert_eq!(q.title, "Close terminal?", "{running:?}");
        assert_eq!(q.row, line, "{running:?}");
        assert_eq!(q.detail, detail, "{running:?}");
        assert_eq!(q.accept, "Close Terminal", "{running:?}");
        assert_eq!(q.cancel, "Cancel", "{running:?}");
    }
}

// Breaks: one busy terminal said "them", or the bracket named although no idle terminal exists, or the bracket
// missing although one does. A bug ("them" with 2+ busy; the bracket only with idle terminals).
#[test]
fn the_window_question_chooses_it_or_them_and_the_other_terminals_bracket() {
    let ends = |rows: &[Row]| window_question(rows, &Act::CloseWindow).ends;
    assert_eq!(ends(&[front("bash 1", "sleep")]), "Closing the window ends it.");
    assert_eq!(
        ends(&[front("bash 1", "sleep"), row("bash 2", Running::Idle)]),
        "Closing the window ends it and the other terminals of this window."
    );
    assert_eq!(ends(&[front("bash 1", "sleep"), front("bash 2", "vim")]), "Closing the window ends them.");
    assert_eq!(
        ends(&[front("bash 1", "sleep"), row("bash 2", Running::Idle), front("bash 3", "vim")]),
        "Closing the window ends them and the other terminals of this window."
    );
}

// Breaks: the title, button words or row forms of the window's question changed; an unknown terminal left out of the
// rows (unknown counts as busy); an idle one listed.
#[test]
fn the_window_question_lists_busy_and_unknown_terminals_in_the_order_given_and_no_idle_one() {
    let rows = [
        front("bash 1", "sleep"),
        row("bash 2", Running::Idle),
        row("bash 3", Running::Unknown),
        row("bash 4", Running::Background(Some("yes".into()))),
    ];
    let q = window_question(&rows, &Act::CloseWindow);
    assert_eq!(q.title, "Close window?");
    assert_eq!(
        q.rows,
        [
            "sleep is running in bash 1.",
            "Cannot tell whether a program is running in bash 3.",
            "yes is running in the background in bash 4."
        ]
    );
    assert_eq!(q.more, None);
    assert_eq!(q.settled, None);
    assert_eq!(q.accept, "Close Window");
    assert_eq!(q.cancel, "Cancel");
}

// Breaks: a fourth row named, or the count of the rest wrong (counts all busy rows, or the shown ones), or the line
// shown with exactly three. A bug (the limit of 3; five busy -> three rows and "and 2 more").
#[test]
fn more_than_three_busy_terminals_give_three_rows_and_the_count_of_the_rest() {
    assert_eq!(ROW_LIMIT, 3);
    let busy: Vec<Row> = (1..=5).map(|n| front(&format!("bash {n}"), "sleep")).collect();
    let q = window_question(&busy, &Act::CloseWindow);
    assert_eq!(q.rows.len(), 3);
    assert_eq!(q.rows[2], "sleep is running in bash 3.");
    assert_eq!(q.more.as_deref(), Some("and 2 more terminals are busy."));
    assert_eq!(q.ends, "Closing the window ends them.");
    let three = window_question(&busy[..3], &Act::CloseWindow);
    assert_eq!(three.rows.len(), 3);
    assert_eq!(three.more, None);
    // Idle terminals do not count toward the limit.
    let mut mixed = vec![row("bash 0", Running::Idle), row("bash 0b", Running::Idle)];
    mixed.extend(busy[..3].iter().cloned());
    let q = window_question(&mixed, &Act::CloseWindow);
    assert_eq!(q.rows.len(), 3);
    assert_eq!(q.more, None);
}

// Breaks: with nothing busy any more the window's question keeps the old rows or shows nothing instead of the muted
// "No program is running any more." A bug.
#[test]
fn a_window_question_with_nothing_busy_says_so() {
    let q = window_question(&[row("bash 1", Running::Idle)], &Act::CloseWindow);
    assert!(q.rows.is_empty());
    assert_eq!(q.more, None);
    assert_eq!(q.settled.as_deref(), Some("No program is running any more."));
    let busy = window_question(&[front("bash 1", "sleep")], &Act::CloseWindow);
    assert_eq!(busy.settled, None);
}

// Breaks: opening here worded as closing the window (title, line or button). The
// behaviour that depends on it: the open question names the project and its button.
#[test]
fn the_open_question_names_the_project_and_its_act() {
    let one = window_question(&[front("bash 1", "sleep")], &Act::OpenHere("proj".into()));
    assert_eq!(one.title, "Open proj in this window?");
    assert_eq!(one.ends, "Opening it ends it.");
    assert_eq!(one.accept, "Open Project");
    assert_eq!(one.cancel, "Cancel");
    let two = window_question(
        &[front("bash 1", "sleep"), front("bash 2", "vim"), row("bash 3", Running::Idle)],
        &Act::OpenHere("proj".into()),
    );
    assert_eq!(two.ends, "Opening it ends them and the other terminals of this window.");
}

// --- The restart popover's words are this table's too ---

fn lines_of(folder: Option<&str>, rows: &[Row]) -> (bool, Vec<String>) {
    let shown = restart_rows(folder, rows);
    (shown.warning, shown.lines.into_iter().map(|line| line.text).collect())
}

// Breaks: a changed word of the restart popover, a background program worded as one in front (the row "in the
// background"), the bracket "and the other terminals" with no idle terminal, "it" for two, the sentence
// with a folder ending in a full stop. The words are fixed, so the table pins each form.
#[test]
fn the_restart_rows_say_each_state_in_fixed_words() {
    let (warning, lines) = lines_of(Some("myproject"), &[front("bash 1", "claude"), row("bash 2", Running::Idle)]);
    assert!(warning);
    assert_eq!(
        lines,
        [
            "claude is running in bash 1.",
            "Restart ends it and the other terminals of this window. myproject opens again with its tabs; each terminal starts a new shell."
        ]
    );
    let (_, lines) = lines_of(Some("p"), &[row("bash 1", Running::Background(Some("sleep".into())))]);
    assert_eq!(lines, ["sleep is running in the background in bash 1.", "Restart ends it. p opens again with its tabs; each terminal starts a new shell."]);
    let (_, lines) = lines_of(Some("p"), &[front("bash 1", "cargo"), front("bash 2", "vim")]);
    assert_eq!(
        lines,
        ["cargo is running in bash 1.", "vim is running in bash 2.", "Restart ends them. p opens again with its tabs; each terminal starts a new shell."]
    );
    let (_, lines) = lines_of(Some("p"), &[row("bash 1", Running::Front(None))]);
    assert_eq!(lines[0], "a program is running in bash 1.");
}

// Breaks: "keep running" said when something ends or nothing is kept, a kind's sentence not shown or shown under the
// rows, or a sentence over idle terminals without the warning.
#[test]
fn what_the_kinds_answered_goes_before_or_instead_of_the_rows() {
    let block = |rows: &[Row], kept, because: &[&str]| {
        let because: Vec<String> = because.iter().map(|sentence| sentence.to_string()).collect();
        let shown = restart_block(Some("p"), rows, kept, &because, None);
        (shown.warning, shown.lines.into_iter().map(|line| line.text).collect::<Vec<_>>())
    };
    assert_eq!(TERMINALS_KEPT, "Your terminals keep running; their panels and tabs come back.");
    assert_eq!(block(&[], 2, &[]), (false, vec![TERMINALS_KEPT.to_string()]));
    let idle = [row("bash 1", Running::Idle)];
    let (_, rows) = lines_of(Some("p"), &idle);
    assert_eq!(block(&idle, 1, &[]), (false, rows.clone()), "a row ends, so no kept line");
    assert_eq!(block(&idle, 0, &["It ends."]), (true, vec!["It ends.".to_string(), rows[0].clone()]));
    assert_eq!(block(&[], 0, &[]), (false, lines_of(Some("p"), &[]).1));
}

// Breaks: the part that goes off not named, or named for one terminal in the words of several.
#[test]
fn a_part_that_goes_off_is_the_reason_in_the_last_line() {
    let last = |part: &str, rows: &[Row]| {
        let shown = restart_block(Some("p"), rows, 0, &[], Some(part));
        (shown.warning, shown.lines.last().unwrap().text.clone())
    };
    let busy = [row("bash 1", Running::Front(None))];
    let ends = "Restart ends it, because Background terminals goes off.";
    assert_eq!(last("Background terminals", &busy), (true, ends.to_string()));
    assert_eq!(last("Terminal", &busy), (true, "Restart ends it, because Terminal goes off.".to_string()));
    let idle = [row("bash 1", Running::Idle), row("bash 2", Running::Idle)];
    let ends = "Restart ends bash 1 and bash 2, because Background terminals goes off.";
    assert_eq!(last("Background terminals", &idle), (false, ends.to_string()));
}

// Breaks: the program's name not marked for the mono font, the mark on the wrong range (the label, the whole line), or
// a mark although the system gave no name. A bug.
#[test]
fn the_programs_name_is_the_mono_range_of_its_line() {
    let shown = restart_rows(Some("p"), &[front("bash 1", "claude"), row("bash 2", Running::Front(None))]);
    let first = &shown.lines[0];
    assert_eq!(&first.text[first.mono.clone().unwrap()], "claude");
    assert_eq!(shown.lines[1].mono, None, "no name, nothing to draw in the mono font");
    let background = restart_rows(None, &[row("bash 1", Running::Background(Some("sleep".into())))]);
    let line = &background.lines[0];
    assert_eq!(&line.text[line.mono.clone().unwrap()], "sleep");
}

// Breaks: more than ROW_LIMIT busy rows named one by one, or the rest counted wrong ("and 1 more terminals are
// busy." for four). A bug (the limit of 3).
#[test]
fn four_busy_rows_name_three_and_count_the_rest() {
    assert_eq!(ROW_LIMIT, 3);
    let rows: Vec<Row> = (1..=4).map(|n| front(&format!("bash {n}"), "sleep")).collect();
    let (_, lines) = lines_of(Some("p"), &rows);
    assert_eq!(
        lines,
        [
            "sleep is running in bash 1.",
            "sleep is running in bash 2.",
            "sleep is running in bash 3.",
            "and 1 more terminals are busy.",
            "Restart ends them. p opens again with its tabs; each terminal starts a new shell."
        ]
    );
}

// Breaks: idle rows warn, the label list not cut at two, "cannot tell" read as idle (a busy shell ended without a
// warning), no rows read as a warning or naming a folder that is not open, the no-folder sentence keeping the
// semicolon. A bug.
#[test]
fn idle_unknown_and_no_rows_have_their_own_lines() {
    let (warning, lines) = lines_of(Some("myproject"), &[row("bash 1", Running::Idle)]);
    assert!(!warning);
    assert_eq!(lines, ["No program is running in bash 1. Restart closes it. myproject opens again with its tabs; each terminal starts a new shell."]);
    let four: Vec<Row> = (1..=4).map(|n| row(&format!("bash {n}"), Running::Idle)).collect();
    assert_eq!(
        lines_of(Some("p"), &four).1,
        ["No program is running in bash 1, bash 2 and 2 more. Restart closes them. p opens again with its tabs; each terminal starts a new shell."]
    );
    assert_eq!(
        lines_of(None, &[row("bash 1", Running::Idle)]).1,
        ["No program is running in bash 1. Restart closes it."]
    );
    let (warning, lines) = lines_of(Some("p"), &[row("bash 1", Running::Unknown), row("bash 2", Running::Unknown)]);
    assert!(warning);
    assert_eq!(lines, ["Restart ends the programs in bash 1 and bash 2. p opens again with its tabs; each terminal starts a new shell."]);
    assert_eq!(lines_of(Some("myproject"), &[]), (false, vec!["The window restarts and myproject opens again.".to_string()]));
    assert_eq!(lines_of(None, &[]).1, ["The window restarts."]);
    assert_eq!(lines_of(None, &[front("bash 1", "claude")]).1.last().unwrap(), "Restart ends it.");
}

fn files(count: usize) -> Vec<UnsavedFile> {
    (1..=count).map(|n| UnsavedFile { name: format!("f{n}"), path: format!("src/f{n}"), can_save: true }).collect()
}

// Breaks: a wrong sentence for a deleted file, whose text exists nowhere else; a settled question that still
// says the changes would be lost.
#[test]
fn the_unsaved_tab_words_name_the_file_and_say_when_it_was_deleted() {
    let table = [
        (false, false, "Save changes to a.rs?", "Your changes are lost if you don't save them."),
        (true, false, "Save a.rs again?", "It was deleted on disk; its text is only in this tab."),
        (false, true, "Save changes to a.rs?", "No unsaved changes any more."),
    ];
    for (deleted, settled, title, detail) in table {
        let q = unsaved_tab_question("a.rs", true, deleted, settled);
        assert_eq!((q.title.as_str(), q.detail.as_str()), (title, detail));
        assert_eq!((q.save.as_deref(), q.discard.as_str(), q.cancel.as_str()), (Some("Save"), "Don't Save", "Cancel"));
    }
}

// Breaks: the alone limit of 5 used in the joined form (the dialog outgrows the room), a terminals part lost, or the
// wrong buttons for a form.
#[test]
fn the_unsaved_window_words_list_5_files_alone_and_3_beside_terminals() {
    let alone = unsaved_window_question(&files(7), false, None, &Act::CloseWindow);
    assert_eq!(alone.title, "Save changes to 7 files?");
    assert_eq!(alone.files, ["src/f1", "src/f2", "src/f3", "src/f4", "src/f5"]);
    assert_eq!(alone.files_more.as_deref(), Some("and 2 more"));
    assert_eq!(alone.note.as_deref(), Some("Your changes are lost if you don't save them."));
    assert!(alone.rows.is_empty() && alone.ends.is_empty() && alone.settled.is_none());
    assert_eq!((alone.accept.as_str(), alone.discard.as_deref()), ("Save All", Some("Don't Save")));

    let terminals = [front("bash 1", "sleep")];
    let joined = unsaved_window_question(&files(4), false, Some(&terminals), &Act::CloseWindow);
    assert_eq!(joined.files, ["src/f1", "src/f2", "src/f3"]);
    assert_eq!(joined.files_more.as_deref(), Some("and 1 more"));
    assert_eq!(joined.rows, ["sleep is running in bash 1."]);
    assert_eq!(joined.ends, "Closing the window ends it.");
    assert_eq!((joined.accept.as_str(), joined.discard.as_deref()), ("Save and Close", Some("Close Without Saving")));

    let settled = unsaved_window_question(&[], false, None, &Act::CloseWindow);
    assert!(settled.files.is_empty() && settled.note.is_none());
    assert_eq!(settled.files_settled.as_deref(), Some("No unsaved changes any more."));
    assert_eq!(unsaved_window_question(&files(1), false, None, &Act::CloseWindow).title, "Save changes to f1?");
}

// Breaks: opening a project here words the question as a close, or does not say that the files cannot be saved.
#[test]
fn the_unsaved_open_here_words_say_when_the_files_cannot_be_saved() {
    let act = Act::OpenHere("proj".into());
    let q = unsaved_window_question(&files(1), false, None, &act);
    assert_eq!(q.title, "Open proj in this window?");
    assert_eq!((q.accept.as_str(), q.discard.as_deref()), ("Save and Open", Some("Open Without Saving")));
    assert!(q.unsavable.is_none());
    let one = unsaved_window_question(&files(1), true, None, &act);
    assert!(one.unsavable.is_some());
    assert_eq!(one.note.as_deref(), Some("Its folder no longer exists; its text is only in this tab."));
    assert_eq!(
        unsaved_window_question(&files(2), true, None, &act).note.as_deref(),
        Some("Files in a folder that no longer exists cannot be saved; their text is only in these tabs.")
    );
}

// Breaks (data loss): a text that no save keeps is offered a save, alone or among files that have one.
#[test]
fn a_text_that_cannot_be_saved_is_offered_no_save() {
    let tab = unsaved_tab_question("a.rs", false, false, false);
    assert_eq!((tab.title.as_str(), tab.save, tab.discard.as_str()), ("Lose your edits of a.rs?", None, "Close Without Saving"));
    let mut all = files(2);
    all[1].can_save = false;
    let both = unsaved_window_question(&all, false, None, &Act::CloseWindow);
    assert!(both.unsavable.is_some());
    assert_eq!(both.title, "Save changes to 2 files?");
    assert_eq!(both.note.as_deref(), Some("Not all of these can be saved; those texts are only in their tabs."));
    let alone = unsaved_window_question(&all[1..], false, None, &Act::CloseWindow);
    assert_eq!(alone.title, "Lose your edits of f2?");
    assert!(alone.unsavable.is_some());
}

// Breaks: the restart's row names every file (the popover grows without end) or the names are not set apart for the
// mono face.
#[test]
fn the_restart_popovers_unsaved_row_names_up_to_3_files() {
    let names = |count| files(count).into_iter().map(|file| file.name).collect::<Vec<_>>();
    let line = unsaved_line(&names(5));
    assert_eq!(line.text, "Unsaved changes in f1, f2, f3 and 2 more.");
    assert_eq!(line.mono.map(|mono| &line.text[mono]), Some("f1, f2, f3"));
    assert_eq!(unsaved_line(&names(1)).text, "Unsaved changes in f1.");
}

//! Tests of `arrived_text`: the title, the rows and the paragraphs of the question at an opening.

use std::path::Path;

use super::*;
use crate::side::SIDE_FOLDER;

fn asked(files: &[(Option<&'static str>, &str)]) -> ArrivedQuestion {
    opening_question(Path::new("/work/aurora"), files.iter().copied())
}

fn rows(question: &ArrivedQuestion) -> Vec<(&str, &str)> {
    question.rows.iter().map(|(what, path)| (*what, path.as_str())).collect()
}

// Breaks: a bug when a word differs from the design, a row is named by the wrong kind, or the files that the app
// does not read are not in the order of their paths.
#[test]
fn the_question_at_an_opening() {
    let used = ["keys", "layout", "tree", "hidden"].map(|name| (Some(name), name));
    let question = asked(&used);
    assert_eq!(question.title, "Use the settings that arrived in aurora?");
    assert_eq!(
        question.body,
        "Simple IDE on this computer does not know them. They may have come from git or a copy, or been changed \
         outside it."
    );
    assert_eq!(
        rows(&question),
        [
            ("Keyboard shortcuts", ".side/keys"),
            ("Panels and tabs", ".side/layout"),
            ("Open folders of the file tree", ".side/tree"),
            ("Files hidden in the tree", ".side/hidden"),
        ]
    );
    assert_eq!(question.more, None);
    assert_eq!(
        question.paragraphs,
        [
            "They can change what keys do, what opens here and what the file tree hides, but cannot start a program.",
            "If you stay on the defaults, the files stay too, until a change of yours replaces one.",
        ]
    );
    assert_eq!((question.accept, question.defaults), ("Use These Settings", "Stay on Defaults"));
}

// Breaks: a bug when the question about files that nothing reads promises that an answer changes something.
#[test]
fn only_files_that_are_not_used() {
    let question = asked(&[(None, "b"), (None, "a"), (None, SIDE_FOLDER)]);
    assert_eq!(
        rows(&question),
        [
            ("Not used by this version", SIDE_FOLDER),
            ("Not used by this version", ".side/a"),
            ("Not used by this version", ".side/b"),
        ]
    );
    assert_eq!(
        question.paragraphs,
        ["This version of Simple IDE does not use them. Whatever you answer, nothing changes now."]
    );
}

// Breaks: a bug when more than four rows are listed, or the count of the rest is wrong or not in the singular.
#[test]
fn four_rows_then_a_count() {
    let files = [(None, "a"), (None, "b"), (None, "c"), (None, "d"), (None, "e"), (None, "f")];
    let question = asked(&files);
    assert_eq!(question.rows.len(), 4);
    assert_eq!(question.more.as_deref(), Some("and 2 more files"));
    assert_eq!(asked(&files[..5]).more.as_deref(), Some("and 1 more file"));
    assert_eq!(asked(&files[..4]).more, None);
}

// Breaks: a bug when a name made only of signs that are not shown leaves a row without a path, or a stray file
// whose shown name is a concern's passes for it.
#[test]
fn a_stray_file_stays_one() {
    let question = asked(&[(None, ""), (None, "layout")]);
    assert_eq!(
        rows(&question),
        [("Not used by this version", ".side/…"), ("Not used by this version", ".side/layout")]
    );
}

// Breaks: a folder's name that rewrites the title, or one that pushes the question out of the window.
#[test]
fn a_hostile_folder_name_is_cleaned_and_cut() {
    let name = format!("a\nb\u{202e}c{}end", "x".repeat(300));
    let shown = project_name(&Path::new("/work").join(name));
    assert_eq!(shown.chars().count(), 40);
    assert!(shown.starts_with("abcx") && shown.contains('…'), "{shown}");
    assert!(!shown.contains(['\n', '\u{202e}']));
    assert_eq!(project_name(Path::new("/work/aurora")), "aurora");
}

fn asked_open(names: &[&'static str], holds: &[&str]) -> ArrivedQuestion {
    let files = names.iter().map(|&name| ((name != "notes").then_some(name), name));
    open_project_question(Path::new("/work/aurora"), files, |concern| holds.contains(&concern))
}

// Breaks: a bug when an answer promises for a file what does not happen to it, or the wrong files are named.
#[test]
fn the_paragraphs_in_an_open_project() {
    const HOLDS: [&str; 4] = ["keys", "layout", "tree", "hidden"];
    const LATER: &str = "show the next time the project opens, and until then this window does not save its own.";
    const STAY: &str = "Stay on Defaults: this window stays as it is. Your next change replaces the file.";
    const STAY_KEYS: &str =
        "Stay on Defaults: the global keys act and this window stays as it is. Your next change replaces the file.";
    const STAY_HIDDEN: &str = "Stay on Defaults: the global list of hidden files acts and this window stays as it is. Your \
         next change replaces the file.";
    const STAY_BOTH: &str = "Stay on Defaults: the global keys and the global list of hidden files act and this window \
         stays as it is. Your next change replaces the file.";
    let cases: [(&[&str], String, &str); 7] = [
        (&["keys"], "shortcuts act at once.".into(), STAY_KEYS),
        (&["layout"], format!("panels and tabs {LATER}"), STAY),
        (&["tree"], format!("open folders {LATER}"), STAY),
        (&["keys", "layout"], format!("shortcuts act at once; panels and tabs {LATER}"), STAY_KEYS),
        (
            &["keys", "layout", "tree"],
            format!("shortcuts act at once; panels, tabs and open folders {LATER}"),
            STAY_KEYS,
        ),
        (&["hidden"], "the list of hidden files acts at once.".into(), STAY_HIDDEN),
        (
            &["keys", "tree", "hidden"],
            format!("shortcuts and the list of hidden files act at once; open folders {LATER}"),
            STAY_BOTH,
        ),
    ];
    for (names, used, stay) in cases {
        let question = asked_open(names, &HOLDS);
        let used = format!("Use These Settings: {used}");
        assert_eq!(
            question.paragraphs,
            [
                "Restore Settings writes what this window has over these files. What arrived is then only in git, if \
                 it was committed.",
                used.as_str(),
                stay,
            ],
            "{names:?}"
        );
        assert_eq!(question.restore, Some("Restore Settings"));
    }
}

// Breaks: a bug when a file that Restore Settings leaves as it is reads as written over.
#[test]
fn what_the_window_has_nothing_for_is_said() {
    let question = asked_open(&["layout", "tree", "notes"], &["layout", "tree"]);
    assert_eq!(question.paragraphs.last().unwrap(), &"What this window has nothing for stays as it is, not used.");
    assert_eq!(question.paragraphs.len(), 4);
    assert_eq!(question.rows.len(), 3);
}

// Breaks: a bug when Restore Settings is offered with nothing to restore.
#[test]
fn a_window_with_none_of_the_files_asks_as_at_an_opening() {
    let question = asked_open(&["keys", "notes"], &["layout"]);
    assert_eq!(question, asked(&[(Some("keys"), "keys"), (None, "notes")]));
    assert_eq!(question.restore, None);
}

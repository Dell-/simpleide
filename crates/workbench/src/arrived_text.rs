//! The words of the question about settings that arrived in `.side` from outside.

use std::path::Path;

use crate::project_list::cut_middle;
use crate::side::{self, SIDE_FOLDER};
use crate::signed::shown_name;

const TITLE_NAME_CHARACTERS: f32 = 40.;
const SHOWN_ROWS: usize = 4;
const BODY: &str = "Simple IDE on this computer does not know them. They may have come from git or a copy, or \
                    been changed outside it.";
const USED: [&str; 2] = [
    "They can change what keys do, what opens here and what the file tree hides, but cannot start a program.",
    "If you stay on the defaults, the files stay too, until a change of yours replaces one.",
];
const NOT_USED: [&str; 1] = ["This version of Simple IDE does not use them. Whatever you answer, nothing changes now."];
const RESTORES: &str = "Restore Settings writes what this window has over these files. What arrived is then only in git, \
                        if it was committed.";
const NOTHING_FOR: &str = "What this window has nothing for stays as it is, not used.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArrivedQuestion {
    pub title: String,
    pub body: &'static str,
    /// What a file is, and its path as it is safe to show.
    pub rows: Vec<(&'static str, String)>,
    pub more: Option<String>,
    pub paragraphs: Vec<String>,
    pub accept: &'static str,
    pub defaults: &'static str,
    /// Only when the question has its third button.
    pub restore: Option<&'static str>,
}

/// The project as the question and the notices name it: its folder's name.
pub fn project_name(folder: &Path) -> String {
    let name = shown_name(&folder.file_name().unwrap_or(folder.as_os_str()).to_string_lossy());
    cut_middle(&name, |text| text.chars().count() as f32, TITLE_NAME_CHARACTERS)
}

/// `files` as `signed::Versions::files` gives them: a concern, where the app reads the file, and its path in `.side`.
pub fn opening_question<'a>(
    folder: &Path,
    files: impl Iterator<Item = (Option<&'static str>, &'a str)>,
) -> ArrivedQuestion {
    let mut files: Vec<_> = files.collect();
    // The app's own files stand in their order already; the rest go by path.
    files.sort_by_key(|&(concern, name)| (concern.is_none(), concern.is_none().then_some(name)));
    let used = files.iter().any(|(concern, _)| concern.is_some());
    let more = match files.len().saturating_sub(SHOWN_ROWS) {
        0 => None,
        1 => Some("and 1 more file".to_string()),
        rest => Some(format!("and {rest} more files")),
    };
    ArrivedQuestion {
        title: format!("Use the settings that arrived in {}?", project_name(folder)),
        body: BODY,
        rows: files.into_iter().take(SHOWN_ROWS).map(|(concern, name)| row(concern, name)).collect(),
        more,
        paragraphs: if used { USED.map(String::from).into() } else { NOT_USED.map(String::from).into() },
        accept: "Use These Settings",
        defaults: "Stay on Defaults",
        restore: None,
    }
}

/// The question in an open project; `holds` says of which files the window can write its own version. With none of
/// them it is the question of an opening.
pub fn open_project_question<'a>(
    folder: &Path,
    files: impl Iterator<Item = (Option<&'static str>, &'a str)>,
    holds: impl Fn(&str) -> bool,
) -> ArrivedQuestion {
    let files: Vec<_> = files.collect();
    let held = |concern: Option<&str>| concern.is_some_and(&holds);
    let mut question = opening_question(folder, files.iter().copied());
    if !files.iter().any(|&(concern, _)| held(concern)) {
        return question;
    }
    let has = |wanted| files.iter().any(|&(concern, _)| concern == Some(wanted));
    question.paragraphs = three_answers(has(side::KEYS), has("layout"), has("tree"), has(side::HIDDEN));
    if !files.iter().all(|&(concern, _)| held(concern)) {
        question.paragraphs.push(NOTHING_FOR.to_string());
    }
    question.restore = Some("Restore Settings");
    question
}

fn three_answers(keys: bool, layout: bool, tree: bool, hidden: bool) -> Vec<String> {
    let later = match (layout, tree) {
        (true, true) => Some("panels, tabs and open folders"),
        (true, false) => Some("panels and tabs"),
        (false, true) => Some("open folders"),
        (false, false) => None,
    };
    let later = later.map(|files| {
        format!("{files} show the next time the project opens, and until then this window does not save its own")
    });
    let (at_once, global) = match (keys, hidden) {
        (true, true) => (
            Some("shortcuts and the list of hidden files act at once"),
            "the global keys and the global list of hidden files act and ",
        ),
        (true, false) => (Some("shortcuts act at once"), "the global keys act and "),
        (false, true) => {
            (Some("the list of hidden files acts at once"), "the global list of hidden files acts and ")
        }
        (false, false) => (None, ""),
    };
    let used: Vec<_> = at_once.map(String::from).into_iter().chain(later).collect();
    vec![
        RESTORES.to_string(),
        format!("Use These Settings: {}.", used.join("; ")),
        format!("Stay on Defaults: {global}this window stays as it is. Your next change replaces the file."),
    ]
}

fn row(concern: Option<&str>, name: &str) -> (&'static str, String) {
    let what = match concern {
        Some(side::KEYS) => "Keyboard shortcuts",
        Some("layout") => "Panels and tabs",
        Some("tree") => "Open folders of the file tree",
        Some(side::HIDDEN) => "Files hidden in the tree",
        _ => "Not used by this version",
    };
    let path = match name {
        // `.side` itself as a link is listed by its own name.
        SIDE_FOLDER => name.to_string(),
        "" => format!("{SIDE_FOLDER}/…"),
        _ => format!("{SIDE_FOLDER}/{name}"),
    };
    (what, path)
}

#[cfg(test)]
mod tests;

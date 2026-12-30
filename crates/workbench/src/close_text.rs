//! The words of the close questions: pure functions from the rows of what runs, no GPUI and
//! no contract.

/// The tooltip of a tab's x, for every kind.
pub const CLOSE_TAB: &str = "Close";

/// What runs in one terminal, as the words need it (the frame maps the contract's value to this one).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Running {
    Idle,
    /// A program is in front; its name when it could be read ("a program" when not).
    Front(Option<String>),
    /// Only background programs; the oldest one's name when it could be read.
    Background(Option<String>),
    /// The state could not be read: counts as busy.
    Unknown,
}

/// One terminal: its tab's label and what runs in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub label: String,
    pub running: Running,
}

/// How many busy rows the window's question names before "and {n} more terminals are busy."
pub const ROW_LIMIT: usize = 3;

/// The act the window's question is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// The window closes.
    CloseWindow,
    /// A project opens in this window; the name as the question shows it.
    OpenHere(String),
    /// Several tabs of one panel close; how many, idle ones too.
    CloseTabs(usize),
}

/// The lines of the tab's popover.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabQuestion {
    pub title: String,
    /// The row's line: "{program} is running in {label}." and its two other forms; once nothing runs any more,
    /// "No program is running in {label} any more."
    pub row: String,
    /// The muted line under the row.
    pub detail: String,
    pub accept: String,
    pub cancel: String,
}

/// The lines of the window's `Dialog`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowQuestion {
    pub title: String,
    /// The unsaved files' paths, then "and {n} more", or the settled row; all empty when no file was unsaved.
    pub files: Vec<String>,
    pub files_more: Option<String>,
    pub files_settled: Option<String>,
    /// The muted line under the files.
    pub note: Option<String>,
    /// One line per busy (or unknown) terminal, in the order given, at most `ROW_LIMIT`.
    pub rows: Vec<String>,
    /// "and {n} more terminals are busy." when more than `ROW_LIMIT` are busy.
    pub more: Option<String>,
    /// "No program is running any more." when no row is busy.
    pub settled: Option<String>,
    /// "Closing the window ends {it | them}{ and the other terminals of this window}." and its opening form.
    pub ends: String,
    pub accept: String,
    /// "Don't Save" and its other names; with it, `accept` is a saving button.
    pub discard: Option<String>,
    /// Why `accept` cannot save, its tooltip: it is disabled then.
    pub unsavable: Option<&'static str>,
    pub cancel: String,
}

/// The row a question shows once its last unsaved file is unsaved no more.
pub const NO_UNSAVED: &str = "No unsaved changes any more.";
const LOST: &str = "Your changes are lost if you don't save them.";

/// How many files the window's question names when no terminal is busy (beside terminals: `ROW_LIMIT`).
const FILE_LIMIT: usize = 5;

pub const CANNOT_SAVE_AND_OPEN: &str = "Save and Open: the folder no longer exists";
/// The tooltip of a saving button while an item cannot save its text.
pub const CANNOT_SAVE: &str = "One of these texts cannot be saved: it is only in its tab";
pub const CLOSE_WINDOW: &str = "Close Window";
pub const SAVE_AND_RESTART: &str = "Save and Restart";
pub const RESTART_WITHOUT_SAVING: &str = "Restart Without Saving";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnsavedTab {
    pub title: String,
    pub detail: String,
    /// None: the text cannot be saved.
    pub save: Option<String>,
    pub discard: String,
    pub cancel: String,
}

/// One unsaved file as a question lists it: its name and its path as shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnsavedFile {
    pub name: String,
    pub path: String,
    pub can_save: bool,
}

/// The tab's popover for an unsaved file; `settled` once it is unsaved no more.
pub fn unsaved_tab_question(name: &str, can_save: bool, deleted: bool, settled: bool) -> UnsavedTab {
    let title = match (can_save, deleted) {
        (false, _) => format!("Lose your edits of {name}?"),
        (true, true) => format!("Save {name} again?"),
        (true, false) => format!("Save changes to {name}?"),
    };
    let detail = match (settled, can_save, deleted) {
        (true, ..) => NO_UNSAVED,
        (false, false, _) => "They cannot be saved and are only in this tab.",
        (false, true, true) => "It was deleted on disk; its text is only in this tab.",
        (false, true, false) => LOST,
    };
    UnsavedTab {
        title,
        detail: detail.into(),
        save: can_save.then(|| "Save".into()),
        discard: if can_save { "Don't Save" } else { "Close Without Saving" }.into(),
        cancel: "Cancel".into(),
    }
}

/// The window's `Dialog` while files are unsaved. `files` empty = they are unsaved no more;
/// `folder_gone` = a listed file's folder is; `terminals` = the terminals' part, when the question has one.
pub fn unsaved_window_question(
    files: &[UnsavedFile],
    folder_gone: bool,
    terminals: Option<&[Row]>,
    act: &Act,
) -> WindowQuestion {
    let mut question = window_question(terminals.unwrap_or_default(), act);
    if terminals.is_none() {
        question.settled = None;
        question.ends.clear();
    }
    let limit = if terminals.is_some() { ROW_LIMIT } else { FILE_LIMIT };
    question.files = files.iter().take(limit).map(|file| file.path.clone()).collect();
    question.files_more = (files.len() > limit).then(|| format!("and {} more", files.len() - limit));
    question.files_settled = files.is_empty().then(|| NO_UNSAVED.into());
    let cannot = files.iter().filter(|file| !file.can_save).count();
    question.unsavable = match files {
        [] => None,
        _ if cannot > 0 => Some(CANNOT_SAVE),
        _ => folder_gone.then_some(CANNOT_SAVE_AND_OPEN),
    };
    question.note = match files {
        [] => None,
        [_] if cannot > 0 => Some("They cannot be saved and are only in this tab.".into()),
        _ if cannot > 0 => Some("Not all of these can be saved; those texts are only in their tabs.".into()),
        [_] if folder_gone => Some("Its folder no longer exists; its text is only in this tab.".into()),
        _ if folder_gone => Some(
            "Files in a folder that no longer exists cannot be saved; their text is only in these tabs.".into(),
        ),
        _ => Some(LOST.into()),
    };
    if matches!(act, Act::CloseWindow | Act::CloseTabs(_)) {
        question.title = match files {
            [only] if cannot > 0 => format!("Lose your edits of {}?", only.name),
            [only] => format!("Save changes to {}?", only.name),
            _ => format!("Save changes to {} files?", files.len()),
        };
    }
    let (accept, discard) = match act {
        Act::CloseWindow if terminals.is_some() => ("Save and Close", "Close Without Saving"),
        Act::CloseWindow | Act::CloseTabs(_) => ("Save All", "Don't Save"),
        Act::OpenHere(_) => ("Save and Open", "Open Without Saving"),
    };
    question.accept = accept.into();
    question.discard = Some(discard.into());
    question
}

pub fn unsaved_line(names: &[String]) -> RestartLine {
    const BEFORE: &str = "Unsaved changes in ";
    let listed = names.iter().take(ROW_LIMIT).map(String::as_str).collect::<Vec<_>>().join(", ");
    let mono = BEFORE.len()..BEFORE.len() + listed.len();
    let more = if names.len() > ROW_LIMIT { format!(" and {} more", names.len() - ROW_LIMIT) } else { String::new() };
    RestartLine { text: format!("{BEFORE}{listed}{more}."), mono: Some(mono) }
}

impl Running {
    fn busy(&self) -> bool {
        *self != Running::Idle
    }
}

/// One terminal's line; once nothing runs there any more, the settled form.
fn row_line(row: &Row) -> String {
    let label = &row.label;
    match &row.running {
        Running::Idle => format!("No program is running in {label} any more."),
        Running::Front(name) => format!("{} is running in {label}.", name.as_deref().unwrap_or("a program")),
        Running::Background(name) => {
            format!("{} is running in the background in {label}.", name.as_deref().unwrap_or("a program"))
        }
        Running::Unknown => format!("Cannot tell whether a program is running in {label}."),
    }
}

/// The tab's popover for this terminal.
pub fn tab_question(row: &Row) -> TabQuestion {
    let detail = match row.running {
        Running::Idle => "Close Terminal closes it.",
        Running::Unknown => "Close Terminal ends what runs there.",
        Running::Front(_) | Running::Background(_) => "Close Terminal ends it.",
    };
    TabQuestion {
        title: "Close terminal?".into(),
        row: row_line(row),
        detail: detail.into(),
        accept: "Close Terminal".into(),
        cancel: "Cancel".into(),
    }
}

/// The window's `Dialog` for these terminals in tab order (idle ones too: they only decide the "other terminals"
/// bracket) and this act.
pub fn window_question(rows: &[Row], act: &Act) -> WindowQuestion {
    let busy: Vec<&Row> = rows.iter().filter(|row| row.running.busy()).collect();
    let listed = busy.iter().take(ROW_LIMIT).map(|row| row_line(row)).collect();
    let more = (busy.len() > ROW_LIMIT).then(|| format!("and {} more terminals are busy.", busy.len() - ROW_LIMIT));
    let settled = busy.is_empty().then(|| "No program is running any more.".to_string());
    let them = if busy.len() == 1 { "it" } else { "them" };
    let others = if !busy.is_empty() && rows.len() > busy.len() { " and the other terminals of this window" } else { "" };
    let (title, ends, accept) = match act {
        Act::CloseWindow => {
            ("Close window?".to_string(), format!("Closing the window ends {them}{others}."), CLOSE_WINDOW)
        }
        Act::OpenHere(project) => {
            (format!("Open {project} in this window?"), format!("Opening it ends {them}{others}."), "Open Project")
        }
        // One is left when the others ended by themselves while the question was open.
        Act::CloseTabs(1) => ("Close 1 terminal?".to_string(), "Closing this terminal ends it.".to_string(), "Close Terminal"),
        Act::CloseTabs(count) => {
            (format!("Close {count} terminals?"), format!("Closing these terminals ends {them}."), "Close Terminals")
        }
    };
    WindowQuestion {
        title,
        files: Vec::new(),
        files_more: None,
        files_settled: None,
        note: None,
        rows: listed,
        more,
        settled,
        ends,
        accept: accept.into(),
        discard: None,
        unsavable: None,
        cancel: "Cancel".into(),
    }
}

/// One line of the restart popover's rows block; `mono` is the program's name, which is drawn in the mono font.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestartLine {
    pub text: String,
    pub mono: Option<std::ops::Range<usize>>,
}

/// The rows of the Restart popover: with the warning icon when a program runs (or cannot be told), else muted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestartRows {
    pub warning: bool,
    pub lines: Vec<RestartLine>,
}

/// The restart question over these terminals in tab order; `folder` is the folder's name, none when no folder is open.
/// The one table of the restart's words; `update::text` keeps none of it.
pub fn restart_rows(folder: Option<&str>, terminals: &[Row]) -> RestartRows {
    rows_ending(folder, terminals, None)
}

/// `off` names the part whose going off ends the programs.
fn rows_ending(folder: Option<&str>, terminals: &[Row], off: Option<&str>) -> RestartRows {
    let reason = off.map(|part| format!(", because {part} goes off")).unwrap_or_default();
    // Nothing follows a reason: with the part off, no terminal starts a new shell.
    let opens_again = folder
        .filter(|_| off.is_none())
        .map(|folder| format!(" {folder} opens again with its tabs; each terminal starts a new shell."))
        .unwrap_or_default();
    let plain = |text: String| RestartLine { text, mono: None };
    if terminals.is_empty() {
        let text = match folder {
            Some(folder) => format!("The window restarts and {folder} opens again."),
            None => "The window restarts.".into(),
        };
        return RestartRows { warning: false, lines: vec![plain(text)] };
    }
    let labels = labels(terminals.iter().map(|terminal| terminal.label.as_str()));
    let programs: Vec<RestartLine> = terminals.iter().filter_map(running_line).collect();
    if programs.is_empty() {
        if terminals.iter().any(|terminal| terminal.running == Running::Unknown) {
            let text = format!("Restart ends the programs in {labels}{reason}.{opens_again}");
            return RestartRows { warning: true, lines: vec![plain(text)] };
        }
        let closes = if terminals.len() == 1 { "it" } else { "them" };
        let text = match off {
            Some(_) => format!("Restart ends {labels}{reason}.{opens_again}"),
            None => format!("No program is running in {labels}. Restart closes {closes}.{opens_again}"),
        };
        return RestartRows { warning: false, lines: vec![plain(text)] };
    }
    let busy = programs.len();
    let mut lines: Vec<RestartLine> = programs.into_iter().take(ROW_LIMIT).collect();
    if busy > ROW_LIMIT {
        lines.push(plain(format!("and {} more terminals are busy.", busy - ROW_LIMIT)));
    }
    let ends = if busy == 1 { "it" } else { "them" };
    let others = if terminals.len() > busy { " and the other terminals of this window" } else { "" };
    lines.push(plain(format!("Restart ends {ends}{others}{reason}.{opens_again}")));
    RestartRows { warning: true, lines }
}

pub const TERMINALS_KEPT: &str = "Your terminals keep running; their panels and tabs come back.";

/// `restart_rows` once the kinds have answered: `because` holds their sentences for the programs that end for a
/// reason, `kept` counts the programs the restart keeps, which have no row.
pub fn restart_block(
    folder: Option<&str>,
    terminals: &[Row],
    kept: usize,
    because: &[String],
    off: Option<&str>,
) -> RestartRows {
    let sentence = |text: &str| RestartLine { text: text.into(), mono: None };
    if terminals.is_empty() && because.is_empty() && kept > 0 {
        return RestartRows { warning: false, lines: vec![sentence(TERMINALS_KEPT)] };
    }
    let mut block = rows_ending(folder, terminals, off);
    if !because.is_empty() {
        block.warning = true;
        block.lines.splice(0..0, because.iter().map(|text| sentence(text)));
    }
    block
}

/// The two lines of the notice of a window that stayed after a restart; `knows`: the new window has what was saved,
/// so it may still take the terminals.
pub fn old_window_notice(knows: bool) -> [&'static str; 2] {
    let detail = if knows {
        "Their programs keep running here. When the new window takes them, this window closes by itself."
    } else {
        "Their programs keep running here."
    };
    ["The new window did not take this window's terminals.", detail]
}

/// The line of a terminal where a program runs (none for the others): the program's range is for the mono font.
fn running_line(row: &Row) -> Option<RestartLine> {
    let (name, place) = match &row.running {
        Running::Front(name) => (name, "in"),
        Running::Background(name) => (name, "in the background in"),
        Running::Idle | Running::Unknown => return None,
    };
    let shown = name.as_deref().unwrap_or("a program");
    Some(RestartLine { text: format!("{shown} is running {place} {}.", row.label), mono: name.as_ref().map(|_| 0..shown.len()) })
}

/// "bash 1", "bash 1 and bash 2", "bash 1, bash 2 and {n} more".
fn labels<'a>(labels: impl Iterator<Item = &'a str>) -> String {
    let all: Vec<&str> = labels.collect();
    match all.as_slice() {
        [] => String::new(),
        [only] => (*only).into(),
        [first, second] => format!("{first} and {second}"),
        [first, second, rest @ ..] => format!("{first}, {second} and {} more", rest.len()),
    }
}

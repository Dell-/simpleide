//! User messages: one pattern, a stack of at most three, the same text once.

mod not_here;
mod question;
mod terminal_host;

pub use not_here::{NotBuilt, NotHere, REPORT, not_built_here, not_here};
pub use question::{Answer, DrawnFolder, FolderRows, LeftRow, Question, Returns};
pub use terminal_host::{HostFault, RuntimeFault, HostLaunchFault, TerminalStartFault, TERMINAL_CANNOT_RUN, TERMINAL_NOT_BUILT, host_cannot_run};

use std::ffi::OsStr;
use std::ops::Range;
use std::path::Path;

use crate::project_list::{Row, RowState, Rows};
use crate::shortcuts::System;
use crate::{FolderError, FolderErrorKind};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub id: u64,
    /// "Cannot <action> <object>: <reason>."
    pub title: String,
    /// What the window did and how to fix it.
    pub detail: String,
    /// Where the title shows a path: the view sets it in the mono font. The constructor knows where it is;
    /// searching the text could hit another word.
    pub path: Option<Range<usize>>,
    /// Where the detail (line 2) shows a path, for the mono font; `None` when it shows none.
    pub detail_path: Option<Range<usize>>,
}

/// Whether the start screen's list holds a project the user can choose instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecentChoice {
    /// A row that is not known to be missing and is not this window's own project.
    Row,
    None,
}

impl RecentChoice {
    pub fn of(rows: &Rows) -> RecentChoice {
        let choosable = |row: &Row| matches!(row.state, RowState::Unchecked | RowState::Ready);
        if rows.rows().iter().any(choosable) { RecentChoice::Row } else { RecentChoice::None }
    }
}

impl Notice {
    /// A component that cannot run, with its own fix verbatim.
    pub fn cannot_run_component(name: &str, reason: &str, fix: &str) -> Notice {
        Notice {
            id: 0,
            title: format!("{name} cannot run: {}.", reason.trim_end_matches('.')),
            detail: fix.into(),
            path: None,
            detail_path: None,
        }
    }

    pub fn cannot_open_folder(error: &FolderError, home: Option<&Path>) -> Notice {
        let path = display_path(&error.path, home);
        let prefix = "Cannot open folder ";
        Notice {
            id: 0,
            title: format!("{prefix}{path}: {}.", reason(error.kind)),
            detail: "The window keeps its folder. Check the folder's permissions, then open it again.".into(),
            path: Some(prefix.len()..prefix.len() + path.len()),
            detail_path: None,
        }
    }

    /// `reason` is what the platform reported, as it wrote it.
    pub fn cannot_show_folder_dialog(reason: &str, choice: RecentChoice) -> Notice {
        let reason = reason.trim_end_matches('.');
        let detail = match (reason == NO_CHOOSER_REASON, choice) {
            (true, RecentChoice::None) => {
                "Install a portal backend with a file chooser (for example xdg-desktop-portal-gtk), or run simple-ide <folder>."
            }
            (true, RecentChoice::Row) => {
                "Install a portal backend with a file chooser (for example xdg-desktop-portal-gtk), run simple-ide <folder>, or choose a recent project."
            }
            (false, RecentChoice::None) => "Start your desktop's portal service, or run simple-ide <folder>.",
            (false, RecentChoice::Row) => {
                "Start your desktop's portal service, run simple-ide <folder>, or choose a recent project."
            }
        };
        Notice {
            id: 0,
            title: format!("Cannot show the folder dialog: {reason}."),
            detail: detail.into(),
            path: None,
            detail_path: None,
        }
    }

    pub fn cannot_open_from_command_line(error: &FolderError, home: Option<&Path>, choice: RecentChoice) -> Notice {
        let path = display_path(&error.path, home);
        let prefix = "Cannot open ";
        Notice {
            id: 0,
            title: format!("{prefix}{path} from the command line: {}.", reason(error.kind)),
            detail: match choice {
                RecentChoice::None => "Choose a folder with Open Folder…",
                RecentChoice::Row => "Choose a recent project, or a folder with Open Folder…",
            }
            .into(),
            path: Some(prefix.len()..prefix.len() + path.len()),
            detail_path: None,
        }
    }
}

fn shell_advice(system: System) -> &'static str {
    match system {
        System::Windows => "Repair it, then try again. Or install PowerShell 7, then open simple-ide again.",
        System::Linux | System::Macos => {
            "Install or repair it, then try again. Or fix the SHELL variable (when it is not set, /bin/sh is used), \
             then open simple-ide again."
        }
    }
}

impl Notice {
    /// `program` is the shell that was asked for.
    pub fn cannot_start_shell(program: &str, kind: std::io::ErrorKind) -> Notice {
        let reason = match kind {
            std::io::ErrorKind::NotFound => "no such file".into(),
            kind => io_reason(kind),
        };
        let prefix = "Cannot start the shell ";
        Notice {
            id: 0,
            title: format!("{prefix}{program}: {reason}."),
            detail: shell_advice(System::HERE).into(),
            path: Some(prefix.len()..prefix.len() + program.len()),
            detail_path: None,
        }
    }

    pub fn cannot_start_terminal_in_gone_folder(folder: &Path) -> Notice {
        let (prefix, path) = ("Cannot start a terminal in ", folder.display().to_string());
        Notice {
            id: 0,
            title: format!("{prefix}{path}: the folder no longer exists."),
            detail: "Close its tab and open a terminal in another folder.".into(),
            path: Some(prefix.len()..prefix.len() + path.len()),
            detail_path: None,
        }
    }

    /// The folder is there and cannot be entered.
    pub fn cannot_start_terminal_in_closed_folder(folder: &Path, kind: std::io::ErrorKind) -> Notice {
        let (prefix, path) = ("Cannot start a terminal in ", folder.display().to_string());
        Notice {
            id: 0,
            title: format!("{prefix}{path}: {}.", io_reason(kind)),
            detail: "Check that its disk or network share is connected and that you may open it, then try again."
                .into(),
            path: Some(prefix.len()..prefix.len() + path.len()),
            detail_path: None,
        }
    }
}

/// The one place that turns an error into words, lower case.
fn reason(kind: FolderErrorKind) -> String {
    match kind {
        FolderErrorKind::NotFound => "no such folder".into(),
        FolderErrorKind::NotAFolder => "not a folder".into(),
        FolderErrorKind::Io(kind) => io_reason(kind),
    }
}

fn io_reason(kind: std::io::ErrorKind) -> String {
    match kind.to_string().to_lowercase() {
        text if text == "other error" || text == "uncategorized error" => "an unexpected error".into(),
        text => text,
    }
}

const NO_CHOOSER_REASON: &str = "the desktop portal has no file chooser";

/// What the folder dialog's failure says to the user: only "no portal / no bus to ask" is "no xdg-desktop-portal is
/// running", a portal without the file chooser says so; any other error of a running portal stays as the
/// platform wrote it.
pub fn folder_dialog_reason(error: &str) -> String {
    const NO_PORTAL: [&str; 5] =
        ["serviceunknown", "namehasnoowner", "not activatable", "failed to connect", "missing xdg-desktop-portal"];
    let lower = error.to_lowercase();
    if NO_PORTAL.iter().any(|text| lower.contains(text)) {
        return "no xdg-desktop-portal is running".into();
    }
    const NO_CHOOSER: [&str; 3] = ["no such interface", "unknowninterface", "unknownmethod"];
    if NO_CHOOSER.iter().any(|text| lower.contains(text)) {
        return NO_CHOOSER_REASON.into();
    }
    error.to_string()
}

/// "simple-ide", "<folder> - simple-ide" or "<folder> (deleted) - simple-ide".
pub(crate) fn window_title(folder_name: Option<&OsStr>, gone: bool) -> String {
    let Some(name) = folder_name else { return "simple-ide".into() };
    let deleted = if gone { " (deleted)" } else { "" };
    format!("{}{deleted} - simple-ide", name.to_string_lossy())
}

/// The title bar's two runs: the folder, and the app name with its version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitleBarText {
    pub folder: Option<String>,
    pub app: String,
}

pub(crate) fn title_bar(folder_name: Option<&OsStr>, gone: bool, version: &str) -> TitleBarText {
    let Some(name) = folder_name else { return TitleBarText { folder: None, app: format!("simple-ide {version}") } };
    let deleted = if gone { " (deleted)" } else { "" };
    TitleBarText {
        folder: Some(format!("{}{deleted}", name.to_string_lossy())),
        app: format!(" - simple-ide {version}"),
    }
}

/// A path below the open folder by what is below it, any other by `display_path`.
pub fn path_in(path: &Path, folder: Option<&Path>, home: Option<&Path>) -> String {
    match folder.and_then(|folder| path.strip_prefix(folder).ok()) {
        Some(rest) if !rest.as_os_str().is_empty() => rest.display().to_string(),
        _ => display_path(path, home),
    }
}

/// A path under the home folder starts with `~`.
pub fn display_path(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// The no-folder sentence names only the parts that are on; `phrases` are their `NoFolderPhrase`s in id order.
/// What is seen reads "to see its files", what is worked in reads "to work in a terminal in it".
pub fn no_folder_sentence(phrases: &[&str]) -> String {
    match phrases {
        [] => "Open a folder to work in it.".into(),
        [first, ..] => {
            let verb = if first.starts_with("its ") { "see" } else { "work in" };
            format!("Open a folder to {verb} {}.", phrases.join(" and "))
        }
    }
}

const MAX_SHOWN: usize = 3;

#[derive(Default)]
pub struct Notices {
    shown: Vec<Notice>,
    next_id: u64,
    /// Apart from `shown`: the cap on notices never drops a question.
    questions: Vec<Question>,
}

impl Notices {
    /// Shows the notice and returns its id; the same words again return the id of the one shown.
    pub fn push(&mut self, mut notice: Notice) -> u64 {
        if let Some(shown) = self.shown.iter().find(|n| n.title == notice.title && n.detail == notice.detail) {
            return shown.id;
        }
        let id = self.next_id;
        notice.id = id;
        self.next_id += 1;
        self.shown.push(notice);
        if self.shown.len() > MAX_SHOWN {
            self.shown.remove(0);
        }
        id
    }

    /// Oldest first; the newest is shown at the bottom.
    pub fn shown(&self) -> &[Notice] {
        &self.shown
    }

    pub fn dismiss(&mut self, id: u64) {
        self.shown.retain(|n| n.id != id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(title: &str) -> Notice {
        Notice { id: 0, title: title.into(), detail: String::new(), path: None, detail_path: None }
    }

    fn titles(notices: &Notices) -> Vec<&str> {
        notices.shown().iter().map(|n| n.title.as_str()).collect()
    }

    #[test]
    fn a_path_under_home_starts_with_tilde_and_a_sibling_prefix_does_not() {
        let home = Path::new("/home/ann");
        assert_eq!(display_path(Path::new("/home/ann/work/x"), Some(home)), "~/work/x");
        assert_eq!(display_path(home, Some(home)), "~");
        assert_eq!(display_path(Path::new("/home/anna/x"), Some(home)), "/home/anna/x");
        assert_eq!(display_path(Path::new("/srv/x"), None), "/srv/x");
    }

    #[test]
    fn the_texts_are_worded_so() {
        let home = Path::new("/home/ann");
        let denied = FolderError {
            path: "/home/ann/secret".into(),
            kind: FolderErrorKind::Io(std::io::ErrorKind::PermissionDenied),
        };
        let n = Notice::cannot_open_folder(&denied, Some(home));
        assert_eq!(n.title, "Cannot open folder ~/secret: permission denied.");
        assert_eq!(n.detail, "The window keeps its folder. Check the folder's permissions, then open it again.");
        let missing = FolderError { path: "/home/ann/projcet".into(), kind: FolderErrorKind::NotFound };
        let n = Notice::cannot_open_from_command_line(&missing, Some(home), RecentChoice::None);
        assert_eq!(n.title, "Cannot open ~/projcet from the command line: no such folder.");
        assert_eq!(n.detail, "Choose a folder with Open Folder…");
    }

    // Breaks (bug): a question about another text shows the old text over the new buttons.
    #[test]
    fn only_the_same_words_share_a_notice() {
        let mut notices = Notices::default();
        let first = notices.push(Notice { detail: "ls".into(), ..notice("Allow?") });
        assert_eq!(notices.push(Notice { detail: "ls".into(), ..notice("Allow?") }), first);
        assert_ne!(notices.push(Notice { detail: "rm".into(), ..notice("Allow?") }), first);
    }

    #[test]
    fn a_portal_without_a_file_chooser_gets_its_own_hint_and_the_other_reasons_keep_theirs() {
        let n = Notice::cannot_show_folder_dialog(
            &folder_dialog_reason("org.freedesktop.DBus.Error.UnknownMethod"),
            RecentChoice::None,
        );
        assert_eq!(n.title, "Cannot show the folder dialog: the desktop portal has no file chooser.");
        assert_eq!(
            n.detail,
            "Install a portal backend with a file chooser (for example xdg-desktop-portal-gtk), or run simple-ide <folder>."
        );
        let n = Notice::cannot_show_folder_dialog("no xdg-desktop-portal is running", RecentChoice::None);
        assert_eq!(n.detail, "Start your desktop's portal service, or run simple-ide <folder>.");
    }

    #[test]
    fn only_a_missing_portal_or_bus_reads_as_no_portal_running() {
        let zbus = "ZBus Error: Failed to connect to address `unix:path=/x`: No such file or directory (os error 2)";
        let service = "org.freedesktop.DBus.Error.ServiceUnknown: The name is not activatable";
        let service_alone = "org.freedesktop.DBus.Error.ServiceUnknown";
        let owner = "org.freedesktop.DBus.Error.NameHasNoOwner: no owner";
        let gpui = "Couldn't open file picker due to missing xdg-desktop-portal implementation.";
        for raw in [zbus, service, service_alone, owner, gpui] {
            assert_eq!(folder_dialog_reason(raw), "no xdg-desktop-portal is running", "{raw}");
        }
    }

    #[test]
    fn a_running_portal_without_a_file_chooser_reads_as_that() {
        for raw in [
            "No such interface \"org.freedesktop.portal.FileChooser\" on object at path /org/freedesktop/portal/desktop",
            "org.freedesktop.DBus.Error.UnknownInterface: no FileChooser",
            "org.freedesktop.DBus.Error.UnknownMethod: no OpenFile",
        ] {
            assert_eq!(folder_dialog_reason(raw), "the desktop portal has no file chooser", "{raw}");
        }
    }

    #[test]
    fn a_real_error_from_a_running_portal_keeps_its_text() {
        for raw in [
            "Portal request failed: the backend refused",
            "Portal request didn't receive a response",
            "D-Bus error",
            "the dialog was closed without an answer",
        ] {
            assert_eq!(folder_dialog_reason(raw), raw);
        }
    }

    #[test]
    fn the_folder_dialog_reason_keeps_its_case_and_ends_with_one_full_stop() {
        let n = Notice::cannot_show_folder_dialog("D-Bus did not answer.", RecentChoice::None);
        assert_eq!(n.title, "Cannot show the folder dialog: D-Bus did not answer.");
    }

    #[test]
    fn the_path_start_is_where_the_title_shows_the_path_even_when_a_word_matches_first() {
        let n = Notice::cannot_start_shell("sh", std::io::ErrorKind::PermissionDenied);
        assert_eq!(&n.title[n.path.clone().unwrap()], "sh");
        assert_eq!(n.path.unwrap().start, "Cannot start the shell ".len());
        let home = Path::new("/home/ann");
        let error = FolderError { path: "/home/ann/x".into(), kind: FolderErrorKind::NotFound };
        let n = Notice::cannot_open_folder(&error, Some(home));
        assert_eq!(&n.title[n.path.unwrap()], "~/x");
        let n = Notice::cannot_open_from_command_line(&error, Some(home), RecentChoice::None);
        assert_eq!(&n.title[n.path.unwrap()], "~/x");
    }

    #[test]
    fn a_shell_that_cannot_start_names_the_program_and_the_fix() {
        let n = Notice::cannot_start_shell("/usr/bin/fish", std::io::ErrorKind::NotFound);
        assert_eq!(n.title, "Cannot start the shell /usr/bin/fish: no such file.");
        assert_eq!(
            n.detail,
            "Install or repair it, then try again. Or fix the SHELL variable (when it is not set, /bin/sh is used), \
             then open simple-ide again."
        );
        let n = Notice::cannot_start_shell("/bin/x", std::io::ErrorKind::PermissionDenied);
        assert_eq!(n.title, "Cannot start the shell /bin/x: permission denied.");
        let n = Notice::cannot_start_shell("/bin/x", std::io::ErrorKind::Other);
        assert_eq!(n.title, "Cannot start the shell /bin/x: an unexpected error.");
    }

    #[test]
    fn the_advice_for_a_shell_that_cannot_start_is_the_systems_own() {
        assert_eq!(shell_advice(System::Windows), "Repair it, then try again. Or install PowerShell 7, then open simple-ide again.");
        for system in [System::Linux, System::Macos] {
            assert_eq!(
                shell_advice(system),
                "Install or repair it, then try again. Or fix the SHELL variable (when it is not set, /bin/sh is used), \
                 then open simple-ide again."
            );
        }
    }

    #[test]
    fn at_most_three_are_shown_and_the_oldest_drops() {
        let mut notices = Notices::default();
        for t in ["a", "b", "c", "d"] {
            notices.push(notice(t));
        }
        assert_eq!(titles(&notices), ["b", "c", "d"]);
    }

    #[test]
    fn the_same_text_is_shown_once() {
        let mut notices = Notices::default();
        notices.push(notice("a"));
        notices.push(notice("a"));
        assert_eq!(titles(&notices), ["a"]);
    }

    #[test]
    fn dismiss_removes_only_that_notice() {
        let mut notices = Notices::default();
        notices.push(notice("a"));
        notices.push(notice("b"));
        let id = notices.shown()[0].id;
        notices.dismiss(id);
        assert_eq!(titles(&notices), ["b"]);
    }

    #[test]
    fn the_no_folder_sentence_names_only_the_parts_that_are_on() {
        let both = no_folder_sentence(&["its files", "a terminal in it"]);
        assert_eq!(both, "Open a folder to see its files and a terminal in it.");
        assert_eq!(no_folder_sentence(&["its files"]), "Open a folder to see its files.");
        assert_eq!(no_folder_sentence(&["a terminal in it"]), "Open a folder to work in a terminal in it.");
        assert_eq!(no_folder_sentence(&[]), "Open a folder to work in it.");
    }

    // Breaks: another text when a row can be chosen.
    #[test]
    fn with_a_row_to_choose_the_three_details_offer_it() {
        let home = Path::new("/home/ann");
        let missing = FolderError { path: "/home/ann/x".into(), kind: FolderErrorKind::NotFound };
        let n = Notice::cannot_open_from_command_line(&missing, Some(home), RecentChoice::Row);
        assert_eq!(n.detail, "Choose a recent project, or a folder with Open Folder…");
        let n = Notice::cannot_show_folder_dialog("no xdg-desktop-portal is running", RecentChoice::Row);
        assert_eq!(
            n.detail,
            "Start your desktop's portal service, run simple-ide <folder>, or choose a recent project."
        );
        let n = Notice::cannot_show_folder_dialog(&folder_dialog_reason("UnknownMethod"), RecentChoice::Row);
        assert_eq!(
            n.detail,
            "Install a portal backend with a file chooser (for example xdg-desktop-portal-gtk), run simple-ide <folder>, or choose a recent project."
        );
    }

    fn rows(this_window: Option<&str>, checks: &[(&str, Option<FolderErrorKind>)]) -> Rows {
        let mut list = crate::recent::RecentList::default();
        for (i, (path, _)) in checks.iter().enumerate() {
            list.opened(Path::new(path), 100 + i as u64);
        }
        let checks =
            checks.iter().map(|(path, kind)| (std::path::PathBuf::from(path), kind.map_or(Ok(()), Err))).collect();
        Rows::new(&list, "", None, this_window.map(Path::new), &checks)
    }

    // Breaks: a row known to be missing, or the window's own project, counted as a row to choose; an
    // unchecked or ready row not counted.
    #[test]
    fn only_a_row_not_known_missing_and_not_this_window_is_a_choice() {
        assert_eq!(RecentChoice::of(&rows(None, &[])), RecentChoice::None);
        let gone = Some(FolderErrorKind::NotFound);
        assert_eq!(RecentChoice::of(&rows(None, &[("/a", gone), ("/b", gone)])), RecentChoice::None);
        assert_eq!(RecentChoice::of(&rows(None, &[("/a", gone), ("/b", None)])), RecentChoice::Row);
        assert_eq!(RecentChoice::of(&rows(Some("/b"), &[("/b", None)])), RecentChoice::None);
        assert_eq!(RecentChoice::of(&rows(Some("/b"), &[("/b", None), ("/a", None)])), RecentChoice::Row);
        let unchecked = Rows::new(
            &{
                let mut l = crate::recent::RecentList::default();
                l.opened(Path::new("/a"), 1);
                l
            },
            "",
            None,
            None,
            &Default::default(),
        );
        assert_eq!(RecentChoice::of(&unchecked), RecentChoice::Row);
    }
}

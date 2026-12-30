//! The words of a terminal that cannot run, told at the launch, or does not start, told at a press.

use std::ops::Range;
use std::path::Path;

use super::{NotBuilt, Notice, display_path};

pub const TERMINAL_NOT_BUILT: NotBuilt<'static> = NotBuilt {
    feature: "Terminal",
    cannot: "open a terminal or an agent",
    lacks: "has no terminals",
    kept: "The rest of simple-ide works without them.",
};

/// Terminal's own launch check: the reason and the fix where the system cannot start a shell.
pub const TERMINAL_CANNOT_RUN: (&str, &str) =
    ("terminals do not work on this system yet", "Terminal is off in this window. Everything else works as usual.");

/// Why the runtime folder, where the terminal host's socket goes, cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeFault<'a> {
    NotAFolder(&'a Path),
    AnotherUsers(&'a Path),
    /// With the system's text of the error, without the path.
    Refused(&'a Path, &'a str),
    PathTooLong(&'a Path),
    /// No home is known, so there is no folder to name.
    NoHome,
    OpenToOthers(&'a Path),
    Link(&'a Path),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostLaunchFault<'a> {
    HelperMissing,
    /// Not a file, or not executable.
    HelperUnusable,
    Runtime(RuntimeFault<'a>),
    NotOnThisSystem,
    StartedAsAdministrator,
    /// Windows did not say whether the window runs as administrator.
    CannotTellRights,
}

/// Why the window's terminal host did not start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostFault<'a> {
    /// With the exit status as the system writes it.
    Ended(&'a str),
    /// Another program answered in its place.
    Peer,
    /// With the system's text.
    System(&'a str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalStartFault<'a> {
    Host(HostFault<'a>),
    /// The terminal did not start, in time or at all; a folder that hangs looks the same.
    NotStarted,
    /// The host's socket is gone while the host still runs terminals.
    NoNewTerminals,
    Runtime(RuntimeFault<'a>),
    Limit,
    /// The installed host is another version's.
    OtherVersion,
}

impl TerminalStartFault<'_> {
    /// Whether a second try can give another answer.
    pub fn try_again_helps(self) -> bool {
        match self {
            TerminalStartFault::Runtime(fault) => runtime_words(fault, |_| String::new()).try_again_helps,
            TerminalStartFault::OtherVersion => false,
            _ => true,
        }
    }
}

/// The reason and the fix that `Notice::cannot_run_component` takes, the folder with `~` below `home`.
pub fn host_cannot_run(fault: HostLaunchFault, home: Option<&Path>) -> (String, String) {
    const INSTALL: &str = "Install simple-ide again, then restart it.";
    let restart_ends_them = |fix: &str| format!("The terminals work, but a restart or an update ends them. {fix}");
    let (reason, fix): (String, String) = match fault {
        HostLaunchFault::HelperMissing => ("the terminal host is missing".into(), restart_ends_them(INSTALL)),
        HostLaunchFault::HelperUnusable => ("the terminal host cannot be started".into(), restart_ends_them(INSTALL)),
        HostLaunchFault::NotOnThisSystem => {
            ("this system has no terminal host yet".into(), "The terminals work, but a restart or an update ends them.".into())
        }
        HostLaunchFault::StartedAsAdministrator => (
            "simple-ide runs as administrator".into(),
            restart_ends_them("To keep them, close simple-ide and open it without administrator rights."),
        ),
        HostLaunchFault::CannotTellRights => (
            "Windows did not say whether simple-ide runs as administrator".into(),
            restart_ends_them("Close simple-ide and open it again."),
        ),
        HostLaunchFault::Runtime(fault) => {
            let words = runtime_words(fault, |folder| display_path(folder, home));
            (words.reason.text, restart_ends_them(&format!("{}, then restart simple-ide.", words.action.text)))
        }
    };
    (reason, fix)
}

/// The subject of a notice's title for the terminals of `labels`, at least one.
fn which_are(labels: &[String]) -> String {
    match labels {
        [label] => format!("{label} is"),
        _ => format!("{} terminals are", labels.len()),
    }
}

impl Notice {
    /// For the kept terminals that a restart has not brought back yet; `labels` are their titles, at least one.
    pub fn terminals_not_back(labels: &[String]) -> Notice {
        Notice {
            id: 0,
            title: format!("{} not back yet: the terminals' background process does not answer.", which_are(labels)),
            detail: "The computer may be overloaded, or that process may be stuck. Try Again tries now.".into(),
            path: None,
            detail_path: None,
        }
    }

    /// For the kept terminals that a take left with the window that restarted; `labels` are their titles, at least one.
    pub fn terminals_in_old_window(labels: &[String]) -> Notice {
        Notice {
            id: 0,
            title: format!("{} still in the old window: the terminals' background process did not answer.", which_are(labels)),
            detail: "The computer may be overloaded, or that process may be stuck. Try Again moves them here, and the \
                     old window closes."
                .into(),
            path: None,
            detail_path: None,
        }
    }

    /// As `terminals_in_old_window`, where that window has ended.
    pub fn terminals_not_taken(labels: &[String]) -> Notice {
        let them = if labels.len() == 1 { "it" } else { "them" };
        Notice {
            id: 0,
            title: format!("{} not back yet: the terminals' background process did not answer.", which_are(labels)),
            detail: format!(
                "The computer may be overloaded, or that process may be stuck. Try Again brings {them} back."
            ),
            path: None,
            detail_path: None,
        }
    }

    pub fn cannot_start_terminal(fault: TerminalStartFault) -> Notice {
        const CANNOT: &str = "Cannot start a terminal: ";
        let (title, detail) = match fault {
            TerminalStartFault::Host(fault) => {
                let reason = match fault {
                    HostFault::Ended(status) => format!("it ended at once ({status})"),
                    HostFault::Peer => "another program answered in its place".into(),
                    HostFault::System(text) => system_reason(text),
                };
                (
                    Sentence::plain(format!("Cannot start the terminal host: {reason}.")),
                    Sentence::plain("Try again. If it keeps failing, install simple-ide again."),
                )
            }
            TerminalStartFault::NotStarted => (
                Sentence::plain("Cannot start a terminal: it did not start."),
                Sentence::plain("Try again in a moment."),
            ),
            TerminalStartFault::NoNewTerminals => (
                Sentence::plain("Cannot start a terminal: the terminal host of this window takes no new terminals."),
                Sentence::plain("The open terminals keep working. Close them all, then try again."),
            ),
            TerminalStartFault::Runtime(fault) => {
                let words = runtime_words(fault, |folder| folder.display().to_string());
                let then = if words.try_again_helps { ", then try again." } else { ", then restart simple-ide." };
                (words.reason.between(CANNOT, "."), words.action.between("", then))
            }
            TerminalStartFault::Limit => (
                Sentence::plain("Cannot start a terminal: this window has 128 terminals already."),
                Sentence::plain("Close another terminal, then try again."),
            ),
            TerminalStartFault::OtherVersion => (
                Sentence::plain(
                    "Cannot start a terminal: another version of simple-ide was installed after this window opened.",
                ),
                Sentence::plain(
                    "Use Restart to Update in the title bar, or close this window and open simple-ide again. If it \
                     happens again, install simple-ide again.",
                ),
            ),
        };
        Notice { id: 0, title: title.text, detail: detail.text, path: title.path, detail_path: detail.path }
    }
}

/// The system's words as the other notices show them: in lower case, without the error's number.
fn system_reason(text: &str) -> String {
    let words = text.rsplit_once(" (os error ").map_or(text, |(words, _)| words);
    words.to_lowercase()
}

/// A part of a line and where it shows the folder.
struct Sentence {
    text: String,
    path: Option<Range<usize>>,
}

impl Sentence {
    fn plain(text: impl Into<String>) -> Sentence {
        Sentence { text: text.into(), path: None }
    }

    fn around(before: &str, folder: &str, after: &str) -> Sentence {
        let path = before.len()..before.len() + folder.len();
        Sentence { text: format!("{before}{folder}{after}"), path: Some(path) }
    }

    fn between(self, prefix: &str, suffix: &str) -> Sentence {
        let path = self.path.map(|path| path.start + prefix.len()..path.end + prefix.len());
        Sentence { text: format!("{prefix}{}{suffix}", self.text), path }
    }
}

/// What the launch check and a start both say of a runtime folder's problem; each ends the sentences its own way.
struct RuntimeWords {
    reason: Sentence,
    action: Sentence,
    try_again_helps: bool,
}

fn runtime_words(fault: RuntimeFault, show: impl Fn(&Path) -> String) -> RuntimeWords {
    let delete = |folder: &str| Sentence::around("Delete or rename ", folder, "");
    let (reason, action, try_again_helps) = match fault {
        RuntimeFault::NotAFolder(folder) => {
            let folder = show(folder);
            (Sentence::around("", &folder, " is not a folder"), delete(&folder), true)
        }
        RuntimeFault::AnotherUsers(folder) => {
            let folder = show(folder);
            (Sentence::around("", &folder, " belongs to another user"), delete(&folder), true)
        }
        RuntimeFault::Refused(folder, text) => {
            let folder = show(folder);
            (
                Sentence::around("cannot use ", &folder, &format!(" ({})", system_reason(text))),
                Sentence::around("Check that you can write to ", &folder, ""),
                true,
            )
        }
        RuntimeFault::PathTooLong(folder) => (
            Sentence::around("the path ", &show(folder), " is too long"),
            Sentence::plain("Set XDG_RUNTIME_DIR to a folder with a shorter path"),
            false,
        ),
        RuntimeFault::NoHome => (
            Sentence::plain("the home folder is unknown"),
            Sentence::plain("Set the HOME variable to your home folder"),
            false,
        ),
        RuntimeFault::OpenToOthers(folder) => {
            let folder = show(folder);
            (Sentence::around("other users of this computer can open ", &folder, ""), delete(&folder), true)
        }
        RuntimeFault::Link(folder) => {
            let folder = show(folder);
            (Sentence::around("", &folder, " is a link to another place"), delete(&folder), true)
        }
    };
    RuntimeWords { reason, action, try_again_helps }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUN: &str = "/run/user/1000/simple-ide";

    // Breaks: a word of the accepted launch texts changed, or a case given another case's words.
    #[test]
    fn every_case_of_the_launch_has_its_two_lines() {
        use RuntimeFault as R;
        use HostLaunchFault as L;
        let run = Path::new(RUN);
        let install =
            "The terminals work, but a restart or an update ends them. Install simple-ide again, then restart it.";
        let delete = "The terminals work, but a restart or an update ends them. Delete or rename /run/user/1000/simple-ide, then restart \
                      simple-ide.";
        let rows = [
            (L::HelperMissing, "Background terminals cannot run: the terminal host is missing.", install),
            (L::HelperUnusable, "Background terminals cannot run: the terminal host cannot be started.", install),
            (L::Runtime(R::NotAFolder(run)), "Background terminals cannot run: /run/user/1000/simple-ide is not a folder.", delete),
            (
                L::Runtime(R::AnotherUsers(run)),
                "Background terminals cannot run: /run/user/1000/simple-ide belongs to another user.",
                delete,
            ),
            (
                L::Runtime(R::Refused(run, "Permission denied (os error 13)")),
                "Background terminals cannot run: cannot use /run/user/1000/simple-ide (permission denied).",
                "The terminals work, but a restart or an update ends them. Check that you can write to \
                 /run/user/1000/simple-ide, then restart simple-ide.",
            ),
            (
                L::Runtime(R::PathTooLong(run)),
                "Background terminals cannot run: the path /run/user/1000/simple-ide is too long.",
                "The terminals work, but a restart or an update ends them. Set XDG_RUNTIME_DIR to a folder with a shorter path, then restart \
                 simple-ide.",
            ),
            (
                L::NotOnThisSystem,
                "Background terminals cannot run: this system has no terminal host yet.",
                "The terminals work, but a restart or an update ends them.",
            ),
            (
                L::Runtime(R::NoHome),
                "Background terminals cannot run: the home folder is unknown.",
                "The terminals work, but a restart or an update ends them. Set the HOME variable to your home folder, then restart simple-ide.",
            ),
            (
                L::StartedAsAdministrator,
                "Background terminals cannot run: simple-ide runs as administrator.",
                "The terminals work, but a restart or an update ends them. To keep them, close simple-ide and open it \
                 without administrator rights.",
            ),
            (
                L::CannotTellRights,
                "Background terminals cannot run: Windows did not say whether simple-ide runs as administrator.",
                "The terminals work, but a restart or an update ends them. Close simple-ide and open it again.",
            ),
            (
                L::Runtime(R::OpenToOthers(run)),
                "Background terminals cannot run: other users of this computer can open /run/user/1000/simple-ide.",
                delete,
            ),
            (
                L::Runtime(R::Link(run)),
                "Background terminals cannot run: /run/user/1000/simple-ide is a link to another place.",
                delete,
            ),
        ];
        for (fault, first, second) in rows {
            let (reason, fix) = host_cannot_run(fault, Some(Path::new("/home/ann")));
            let notice = Notice::cannot_run_component("Background terminals", &reason, &fix);
            assert_eq!((notice.title.as_str(), notice.detail.as_str()), (first, second), "{fault:?}");
            assert!(!reason.ends_with('.'), "{fault:?}");
        }
    }

    #[test]
    fn a_system_without_terminals_has_terminals_own_two_lines() {
        let (reason, fix) = TERMINAL_CANNOT_RUN;
        let notice = Notice::cannot_run_component("Terminal", reason, fix);
        assert_eq!(
            (notice.title.as_str(), notice.detail.as_str()),
            (
                "Terminal cannot run: terminals do not work on this system yet.",
                "Terminal is off in this window. Everything else works as usual.",
            )
        );
    }

    #[test]
    fn a_folder_below_home_is_shown_with_a_tilde_at_the_launch() {
        let fault = HostLaunchFault::Runtime(RuntimeFault::NotAFolder(Path::new("/home/ann/.local/run")));
        let (reason, fix) = host_cannot_run(fault, Some(Path::new("/home/ann")));
        assert_eq!(reason, "~/.local/run is not a folder");
        assert_eq!(
            fix,
            "The terminals work, but a restart or an update ends them. Delete or rename ~/.local/run, then restart simple-ide."
        );
    }

    // Breaks: a word of the accepted start texts changed, or a case given another case's words.
    #[test]
    fn every_case_of_a_start_has_its_two_lines() {
        use HostFault as H;
        use RuntimeFault as R;
        use TerminalStartFault as S;
        let run = Path::new(RUN);
        let host = "Try again. If it keeps failing, install simple-ide again.";
        let delete = "Delete or rename /run/user/1000/simple-ide, then try again.";
        let rows = [
            (
                S::Host(H::Ended("exit status: 1")),
                "Cannot start the terminal host: it ended at once (exit status: 1).",
                host,
            ),
            (S::Host(H::Peer), "Cannot start the terminal host: another program answered in its place.", host),
            (
                S::Host(H::System("Exec format error (os error 8)")),
                "Cannot start the terminal host: exec format error.",
                host,
            ),
            (S::NotStarted, "Cannot start a terminal: it did not start.", "Try again in a moment."),
            (
                S::NoNewTerminals,
                "Cannot start a terminal: the terminal host of this window takes no new terminals.",
                "The open terminals keep working. Close them all, then try again.",
            ),
            (
                S::Runtime(R::NotAFolder(run)),
                "Cannot start a terminal: /run/user/1000/simple-ide is not a folder.",
                delete,
            ),
            (
                S::Runtime(R::AnotherUsers(run)),
                "Cannot start a terminal: /run/user/1000/simple-ide belongs to another user.",
                delete,
            ),
            (
                S::Runtime(R::Refused(run, "Read-only file system (os error 30)")),
                "Cannot start a terminal: cannot use /run/user/1000/simple-ide (read-only file system).",
                "Check that you can write to /run/user/1000/simple-ide, then try again.",
            ),
            (
                S::Runtime(R::PathTooLong(run)),
                "Cannot start a terminal: the path /run/user/1000/simple-ide is too long.",
                "Set XDG_RUNTIME_DIR to a folder with a shorter path, then restart simple-ide.",
            ),
            (
                S::Runtime(R::NoHome),
                "Cannot start a terminal: the home folder is unknown.",
                "Set the HOME variable to your home folder, then restart simple-ide.",
            ),
            (
                S::Limit,
                "Cannot start a terminal: this window has 128 terminals already.",
                "Close another terminal, then try again.",
            ),
            (
                S::OtherVersion,
                "Cannot start a terminal: another version of simple-ide was installed after this window opened.",
                "Use Restart to Update in the title bar, or close this window and open simple-ide again. If it happens \
                 again, install simple-ide again.",
            ),
        ];
        for (fault, first, second) in rows {
            let notice = Notice::cannot_start_terminal(fault);
            assert_eq!((notice.title.as_str(), notice.detail.as_str()), (first, second), "{fault:?}");
            if !matches!(fault, S::Runtime(_)) {
                assert_eq!((notice.path, notice.detail_path), (None, None), "{fault:?}");
            }
        }
    }

    // Breaks: the mono font on other words than the folder, or counted in characters instead of bytes.
    #[test]
    fn the_marked_ranges_cut_out_exactly_the_folder() {
        use RuntimeFault as R;
        for folder in [RUN, "/home/ann/données/ü"] {
            let path = Path::new(folder);
            let rows = [
                (R::NotAFolder(path), true),
                (R::AnotherUsers(path), true),
                (R::Refused(path, "Permission denied"), true),
                (R::PathTooLong(path), false),
                (R::OpenToOthers(path), true),
                (R::Link(path), true),
            ];
            for (fault, second_line_shows_it) in rows {
                let notice = Notice::cannot_start_terminal(TerminalStartFault::Runtime(fault));
                assert_eq!(notice.path.map(|range| &notice.title[range]), Some(folder), "{fault:?}");
                let second = notice.detail_path.map(|range| &notice.detail[range]);
                assert_eq!(second, second_line_shows_it.then_some(folder), "{fault:?}");
            }
        }
        let notice = Notice::cannot_start_terminal(TerminalStartFault::Runtime(R::NoHome));
        assert_eq!((notice.path, notice.detail_path), (None, None));
    }
}

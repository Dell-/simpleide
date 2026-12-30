//! A shell that did not start: its notice, one for one reason however many tabs, and Try Again.

use std::cell::RefCell;
use std::path::PathBuf;
use std::{fmt, io};

use contract::{Notice, NoticeAction, NoticeKey, NoticeRun, PostNotice, RuntimeProblem, Tone};
use gpui_kit::App;
use terminal::{LinkError, StartError, StartFault};
use workbench::{HostFault, RuntimeFault, TerminalStartFault};


pub(crate) enum Failure {
    FolderGone(PathBuf),
    /// It is there and cannot be entered.
    FolderClosed(PathBuf, io::ErrorKind),
    Start(StartError),
    /// The window's host did not start, or was lost under a start.
    NoHost(NoHost),
    /// It did not start in time.
    NotStarted,
    /// The shell the tab waited for ended with its host.
    HostGone,
    /// The take did not move the shell the tab waited for.
    InOldWindow,
    /// The other window's host no longer has the shell.
    NotKept,
    /// Another program took the window's shells before the tab had its screen.
    Taken,
}

/// A failure of the window's link to its host as a whole.
#[derive(Clone)]
pub(crate) enum NoHost {
    Link { runtime: PathBuf, error: LinkError },
    Runtime(RuntimeProblem),
    PathTooLong(PathBuf),
    Lost,
    /// It took the request for its first shell and never answered.
    Unanswered,
}

/// For the log: the folder and the reason.
impl fmt::Display for NoHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NoHost::Link { runtime, error } => {
                write!(f, "in {}: {error}", runtime.display())?;
                match error {
                    // The link's text leaves out what the last connection said.
                    LinkError::Start(StartFault::Silent { connect }) => {
                        write!(f, " ({})", connect.as_deref().unwrap_or("no socket appeared"))
                    }
                    _ => Ok(()),
                }
            }
            NoHost::Runtime(problem) => write!(f, "{problem:?}"),
            NoHost::PathTooLong(folder) => write!(f, "the path {} is too long for a socket", folder.display()),
            NoHost::Lost => f.write_str("lost during a start"),
            NoHost::Unanswered => f.write_str("no answer to the start of its only terminal"),
        }
    }
}

#[derive(Default)]
pub(crate) struct StartFailed {
    reasons: RefCell<Vec<Reason>>,
}

/// The tabs one notice speaks for, told apart by its first line.
struct Reason {
    title: String,
    key: NoticeKey,
    rows: Vec<u64>,
    notices: PostNotice,
}

impl StartFailed {
    /// Posts even when the notice of this reason shows, which leaves it as it is: after its x it shows again.
    /// `try_again` gets the notice's title, by which `tabs_of` finds its tabs at the press.
    pub(crate) fn tell(
        &self,
        row: u64,
        failure: &Failure,
        try_again: impl Fn(&str, &mut App) + 'static,
        notices: &PostNotice,
        cx: &mut App,
    ) {
        let (mut notice, retry) = notice(failure);
        let title = notice.title.clone();
        if retry {
            let title = title.clone();
            let run = NoticeRun::new(move |cx| try_again(&title, cx));
            notice.actions.push(try_again_action(run));
        }
        let key = notices.post(notice, cx);
        let mut reasons = self.reasons.borrow_mut();
        match reasons.iter_mut().find(|reason| reason.title == title) {
            Some(reason) => {
                reason.key = key;
                reason.rows.push(row);
            }
            None => reasons.push(Reason { title, key, rows: vec![row], notices: notices.clone() }),
        }
    }

    /// The tab is closed or starts again; a notice that speaks for no tab goes.
    pub(crate) fn forget(&self, row: u64, cx: &mut App) {
        let mut unneeded = Vec::new();
        self.reasons.borrow_mut().retain_mut(|reason| {
            reason.rows.retain(|of| *of != row);
            if reason.rows.is_empty() {
                unneeded.push((reason.notices.clone(), reason.key));
            }
            !reason.rows.is_empty()
        });
        for (notices, key) in unneeded {
            notices.dismiss(key, cx);
        }
    }

    /// The tabs that still have no shell for this reason, in the order they were made.
    pub(crate) fn tabs_of(&self, title: &str) -> Vec<u64> {
        let reasons = self.reasons.borrow();
        let mut rows = reasons.iter().find(|reason| reason.title == title).map_or_else(Vec::new, |r| r.rows.clone());
        rows.sort_unstable();
        rows
    }
}

/// The one notice for the kept terminals that are in one state.
#[derive(Default)]
pub(crate) struct KeptNotice(RefCell<Option<(String, NoticeKey)>>);

impl KeptNotice {
    /// `labels` are the titles of their tabs, `said` words them. The notice is replaced when its title changes and
    /// goes with the last; after its x it stays away while the title is the same.
    pub(crate) fn tell(
        &self,
        labels: &[String],
        said: fn(&[String]) -> workbench::Notice,
        try_again: impl Fn(&mut App) + 'static,
        notices: &PostNotice,
        cx: &mut App,
    ) {
        let notice = (!labels.is_empty()).then(|| Notice { tone: Tone::Info, ..words(said(labels)) });
        let title = notice.as_ref().map(|notice| notice.title.clone());
        if self.0.borrow().as_ref().map(|(shown, _)| shown) == title.as_ref() {
            return;
        }
        if let Some((_, key)) = self.0.take() {
            notices.dismiss(key, cx);
        }
        let Some((mut notice, title)) = notice.zip(title) else { return };
        notice.actions.push(try_again_action(NoticeRun::new(try_again)));
        self.0.replace(Some((title, notices.post(notice, cx))));
    }
}

fn try_again_action(run: NoticeRun) -> NoticeAction {
    NoticeAction { label: "Try Again".into(), primary: true, run }
}

fn words(notice: workbench::Notice) -> Notice {
    Notice {
        title: notice.title,
        detail: notice.detail,
        path: notice.path,
        detail_path: notice.detail_path,
        tone: Tone::Error,
        actions: Vec::new(),
    }
}

/// The notice and whether trying again can help.
fn notice(failure: &Failure) -> (Notice, bool) {
    let fault = match failure {
        Failure::FolderGone(folder) => {
            return (words(workbench::Notice::cannot_start_terminal_in_gone_folder(folder)), false);
        }
        Failure::FolderClosed(folder, kind) => {
            return (words(workbench::Notice::cannot_start_terminal_in_closed_folder(folder, *kind)), true);
        }
        Failure::Start(StartError::Shell { program, kind }) => {
            return (words(workbench::Notice::cannot_start_shell(program, *kind)), true);
        }
        Failure::Start(StartError::Limit) => TerminalStartFault::Limit,
        // `crates/terminal` gets `NotFound` only from the connect to the host's socket.
        Failure::Start(StartError::Host { kind: io::ErrorKind::NotFound }) => TerminalStartFault::NoNewTerminals,
        Failure::Start(StartError::Host { .. })
        | Failure::NotStarted
        | Failure::HostGone
        | Failure::InOldWindow
        | Failure::NotKept
        | Failure::Taken => TerminalStartFault::NotStarted,
        Failure::NoHost(fault) => no_host(fault),
    };
    (words(workbench::Notice::cannot_start_terminal(fault)), fault.try_again_helps())
}

fn no_host(fault: &NoHost) -> TerminalStartFault<'_> {
    let host = TerminalStartFault::Host;
    match fault {
        NoHost::Link { error: LinkError::Start(StartFault::Ended { status }), .. } => host(HostFault::Ended(status)),
        NoHost::Link { error: LinkError::Start(StartFault::System(text)) | LinkError::Io(text), .. } => {
            host(HostFault::System(text))
        }
        NoHost::Link { error: LinkError::Peer, .. } => host(HostFault::Peer),
        NoHost::Link { error: LinkError::Refused { .. }, .. } => TerminalStartFault::OtherVersion,
        NoHost::Link { runtime, error: LinkError::Runtime { reason } } => {
            // The link's text begins with the folder, which the words name themselves.
            let text = reason.strip_prefix(&format!("{} ", runtime.display())).unwrap_or(reason);
            TerminalStartFault::Runtime(RuntimeFault::Refused(runtime, text))
        }
        NoHost::Runtime(problem) => TerminalStartFault::Runtime(runtime_fault(problem)),
        NoHost::PathTooLong(folder) => TerminalStartFault::Runtime(RuntimeFault::PathTooLong(folder)),
        // A start is silent only when its closed window gave it up, so nobody reads these words.
        // Only a take says `Gone`, and a take's failure is not told here.
        NoHost::Link { error: LinkError::Start(StartFault::Silent { .. }) | LinkError::Gone, .. }
        | NoHost::Lost
        | NoHost::Unanswered => TerminalStartFault::NotStarted,
    }
}

fn runtime_fault(problem: &RuntimeProblem) -> RuntimeFault<'_> {
    match problem {
        RuntimeProblem::NoPlace => RuntimeFault::NoHome,
        RuntimeProblem::Unusable { folder, fault } => match fault {
            contract::RuntimeFault::NotAFolder => RuntimeFault::NotAFolder(folder),
            contract::RuntimeFault::AnotherUsers => RuntimeFault::AnotherUsers(folder),
            contract::RuntimeFault::Refused(text) => RuntimeFault::Refused(folder, text),
        },
    }
}

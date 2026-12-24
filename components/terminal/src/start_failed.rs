//! A shell that did not start: its notice, one for one reason however many tabs, and Try Again.

use std::cell::RefCell;
use std::io;
use std::path::PathBuf;

use contract::{Notice, NoticeAction, NoticeKey, NoticeRun, PostNotice, Tone};
use gpui_kit::App;
use terminal::StartError;

pub(crate) enum Failure {
    FolderGone(PathBuf),
    /// It is there and cannot be entered.
    FolderClosed(PathBuf, io::ErrorKind),
    Start(StartError),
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
            notice.actions.push(NoticeAction { label: "Try Again".into(), primary: true, run });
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

/// The notice and whether trying again can help.
fn notice(failure: &Failure) -> (Notice, bool) {
    let words = |notice: workbench::Notice| Notice {
        title: notice.title,
        detail: notice.detail,
        path: notice.path,
        detail_path: notice.detail_path,
        tone: Tone::Error,
        actions: Vec::new(),
    };
    let own = |title: &str, detail: &str| Notice {
        title: title.into(),
        detail: detail.into(),
        path: None,
        detail_path: None,
        tone: Tone::Error,
        actions: Vec::new(),
    };
    match failure {
        Failure::FolderGone(folder) => (words(workbench::Notice::cannot_start_terminal_in_gone_folder(folder)), false),
        Failure::FolderClosed(folder, kind) => {
            (words(workbench::Notice::cannot_start_terminal_in_closed_folder(folder, *kind)), true)
        }
        Failure::Start(StartError::Shell { kind: io::ErrorKind::Unsupported, .. }) => {
            (words(workbench::Notice::terminals_do_not_work_here()), false)
        }
        Failure::Start(StartError::Shell { program, kind }) => {
            (words(workbench::Notice::cannot_start_shell(program, *kind)), true)
        }
        Failure::Start(StartError::Limit) => {
            let title = "Cannot start a terminal: this window has 128 terminals already.";
            (own(title, "Close another terminal, then try again."), true)
        }
        Failure::Start(StartError::Host { .. }) => {
            let title = "Cannot start a terminal: no answer from the terminal host.";
            (own(title, "Try again in a moment."), true)
        }
    }
}

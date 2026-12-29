//! The error toast of the tree's acts.

use contract::{Notice, NoticeAction, NoticeRun, Tone};
use file_tree::ops::Refused;
use gpui_kit::App;
use workbench::{NotBuilt, NotHere};

pub(crate) fn post_error(ports: &contract::Ports, title: String, detail: String, cx: &mut App) {
    ports.notices.post(error(title, detail, Vec::new()), cx);
}

pub(crate) fn post_refused(ports: &contract::Ports, title: String, refused: Refused, cx: &mut App) {
    ports.notices.post(refused_notice(title, refused, workbench::not_built_here), cx);
}

/// `title` heads a failure only; `said` writes what is not built.
pub fn refused_notice(title: String, refused: Refused, said: fn(NotBuilt<'_>) -> NotHere) -> Notice {
    let lack = match refused {
        Refused::NotHere(lack) => lack,
        Refused::Failed(detail) => return error(title, detail, Vec::new()),
    };
    let [feature, cannot, lacks, kept] = file_tree::not_built(lack);
    let NotHere { title, detail, issue_title, issue_body } = said(NotBuilt { feature, cannot, lacks, kept });
    let page = update::new_issue_page(&issue_title, &issue_body);
    let report = NoticeAction {
        label: workbench::REPORT.into(),
        primary: true,
        run: NoticeRun::new(move |cx| cx.open_url(&page)),
    };
    error(title, detail, vec![report])
}

fn error(title: String, detail: String, actions: Vec<NoticeAction>) -> Notice {
    Notice { title, detail, path: None, detail_path: None, tone: Tone::Error, actions }
}

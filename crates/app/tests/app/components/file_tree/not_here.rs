//! The tree's notice of what is not built for a system.

use contract::{Notice, Tone};
use gpui_kit::SharedString;
use file_tree_component::test_support::{Lack, Refused, refused_notice};
use workbench::shortcuts::System;
use workbench::{NotBuilt, NotHere, not_here};

use super::*;
use crate::frame::test_kind::TKIND_ALONE;

const PATH_TITLE: &str = "Cannot paste /home/ann/secret/link";

fn on_windows(what: NotBuilt<'_>) -> NotHere {
    not_here(what, System::Windows, "1.2.3")
}

fn of(lack: Lack) -> Notice {
    refused_notice(PATH_TITLE.into(), Refused::NotHere(lack), on_windows)
}

fn page_of(notice: &Notice, cx: &mut TestAppContext) -> String {
    cx.update(|cx| notice.actions[0].run.run(cx));
    cx.opened_url().unwrap()
}

// Breaks (bug): the old sentence without a way to report, a value with another's words, a path in the issue.
#[gpui_kit::test]
fn what_is_not_built_is_said_with_a_report(cx: &mut TestAppContext) {
    for (lack, title, detail, feature) in [
        (
            Lack::Trash,
            "Cannot delete or replace: simple-ide cannot use the Recycle Bin on Windows yet.",
            "Nothing was deleted or replaced. Please report it on GitHub, so that we know it is needed.",
            "Trash",
        ),
        (
            Lack::LinkCopy,
            "Cannot paste a symbolic link: simple-ide cannot copy such links on Windows yet.",
            "The copy stopped at the link. Please report it on GitHub, so that we know it is needed.",
            "Copying a link",
        ),
    ] {
        let notice = of(lack);
        assert_eq!((notice.title.as_str(), notice.detail.as_str()), (title, detail));
        assert_eq!(notice.tone, Tone::Error);
        assert_eq!((notice.actions[0].label.as_str(), notice.actions[0].primary), ("Report on GitHub", true));
        assert_eq!(notice.actions.len(), 1);
        let body = format!("Feature: {feature}\nSystem: Windows\nsimple-ide: 1.2.3");
        assert_eq!(page_of(&notice, cx), update::new_issue_page(&format!("[{feature}] Not built for Windows"), &body));
    }
}

// Breaks (bug): every failure is called "not built".
#[test]
fn another_failure_is_told_as_before() {
    let notice = refused_notice(PATH_TITLE.into(), Refused::Failed("no room".into()), on_windows);
    let expected = Notice {
        title: PATH_TITLE.into(),
        detail: "no room".into(),
        path: None,
        detail_path: None,
        tone: Tone::Error,
        actions: Vec::new(),
    };
    assert_eq!(notice, expected);
}

// Breaks (bug): three notices for one Delete of three marked files.
#[gpui_kit::test]
fn three_refusals_show_one_notice_whose_button_opens_the_report(cx: &mut TestAppContext) {
    let app = open_list(cx, TKIND_ALONE, None);
    let ports = app.ports(cx);
    for _ in 0..3 {
        let notice = of(Lack::Trash);
        cx.update(|cx| ports.notices.post(notice, cx));
    }
    cx.run_until_parked();
    let shown = app.shown_notices(cx);
    assert_eq!(shown.len(), 1, "{shown:?}");
    app.frame(cx);
    app.click(SharedString::from(format!("toast-action-{}-Report on GitHub", shown[0].id)), cx);
    let body = "Feature: Trash\nSystem: Windows\nsimple-ide: 1.2.3";
    assert_eq!(cx.opened_url(), Some(update::new_issue_page("[Trash] Not built for Windows", body)));
}

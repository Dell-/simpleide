//! The frame's answer to a part that asks for a terminal in a folder.

use contract::{NoticeAction, NoticeRun, Tone};
use gpui_kit::Context;
use workbench::{Notice, TERMINAL_NOT_BUILT};

use super::AppWindow;
use crate::work_area::NewAt;

impl AppWindow {
    pub(super) fn watch_terminal_here(cx: &mut Context<Self>) {
        cx.observe_global::<contract::renames::TerminalHere>(Self::terminal_here).detach();
    }

    fn terminal_here(&mut self, cx: &mut Context<Self>) {
        let asked = cx.global::<contract::renames::TerminalHere>().log.last().cloned();
        let Some((folder, line)) = asked else { return };
        if self.folder.is_gone() || !self.folder.path().is_some_and(|open| folder.starts_with(open)) {
            return;
        }
        let kinds = self.kinds.clone();
        let Some(kind) = kinds.all().iter().find(|kind| kind.opens_with_folder).map(|kind| kind.id) else {
            if self.registry.terminals_not_built() {
                self.tell_no_terminals();
                cx.notify();
            }
            return;
        };
        let target = self.work.read(cx).first_panel_of(kind).map_or(NewAt::Open, NewAt::Tab);
        let made = self.add_item(kind, folder, target, None, cx);
        let shell = made.and_then(|item| self.work.read(cx).terminal_of(item));
        if let (Some(shell), Some(line)) = (shell, line) {
            let terminals = self.ports.terminals.clone();
            // The port reads this window. The terminal keeps the line until its shell is there.
            cx.defer(move |cx| {
                if terminals.paste(&shell, &line, cx).is_ok() {
                    let _ = terminals.enter(&shell, cx);
                }
            });
        }
    }

    pub(super) fn tell_no_terminals(&mut self) {
        let said = workbench::not_built_here(TERMINAL_NOT_BUILT);
        let page = update::new_issue_page(&said.issue_title, &said.issue_body);
        let report = NoticeAction {
            label: workbench::REPORT.into(),
            primary: true,
            run: NoticeRun::new(move |cx| cx.open_url(&page)),
        };
        let notice = Notice { id: 0, title: said.title, detail: said.detail, path: None, detail_path: None };
        self.post_own(notice, Tone::Error, vec![report]);
    }
}

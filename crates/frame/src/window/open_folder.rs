//! The choice of the folder to open: the dialog, the checks of the list's rows and what a checked folder leads to.

use std::path::PathBuf;

use gpui_kit::*;
use workbench::project_notices::cannot_open_project;
use workbench::{FolderError, Notice, OpenDecision, check_folder, folder_dialog_reason};

use super::AppWindow;
use super::close_guard::Leave;
use crate::recent::Origin;

impl AppWindow {
    pub(super) fn open_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open Folder".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let chosen = match rx.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Ok(None)) => return, // cancelled: nothing changes
                failed => {
                    let reason = match failed {
                        Ok(Err(error)) => folder_dialog_reason(&error.to_string()),
                        _ => "the dialog was closed without an answer".into(),
                    };
                    let _ = this.update(cx, |this, cx| this.dialog_failed(&reason, cx));
                    return;
                }
            };
            let Some(chosen) = chosen else { return };
            let checked = cx.background_spawn(async move { check_folder(&chosen) }).await;
            let _ = this.update(cx, |this, cx| this.decided(checked, cx));
        })
        .detach();
    }

    /// The folders of the list are checked while the list is the screen (each check on a thread of its own).
    pub(super) fn check_list(&mut self, cx: &mut Context<Self>) {
        if self.folder.path().is_some() && self.popup.is_none() {
            return;
        }
        // The popup's own row says "This window" and is never checked.
        let own = self.folder.path();
        let paths: Vec<PathBuf> = self
            .recent
            .read(cx)
            .list()
            .entries()
            .iter()
            .map(|entry| entry.path.clone())
            .filter(|path| Some(path.as_path()) != own)
            .collect();
        self.checker.update(cx, |checker, cx| checker.start(paths, cx));
    }

    /// The check of a chosen row ended: the folder opens, or a notice says why not (the row turned muted by itself).
    pub(super) fn chosen_checked(&mut self, checked: Result<PathBuf, FolderError>, cx: &mut Context<Self>) {
        if let Err(error) = &checked {
            self.notices.push(cannot_open_project(error, self.home.as_deref()));
            cx.notify();
            return;
        }
        self.decided(checked, cx);
    }

    pub(super) fn decided(&mut self, checked: Result<PathBuf, FolderError>, cx: &mut Context<Self>) {
        match self.folder.decide(checked, self.home.as_deref()) {
            OpenDecision::Here(path) => self.leave_after_question(Leave::Open(path, Origin::ByUser), cx),
            OpenDecision::NewInstance(path) => {
                if let Err(e) = (self.start_instance)(&path) {
                    let error = FolderError::io(&path, e.kind());
                    self.notices.push(Notice::cannot_open_folder(&error, self.home.as_deref()));
                }
            }
            OpenDecision::Reject(notice) => {
                self.notices.push(notice);
            }
        }
        cx.notify();
    }
}

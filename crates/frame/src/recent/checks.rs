//! The checks of the recent projects' folders (AR-21): each on a plain thread of its own, never on the UI
//! thread or GPUI's pool. MC-14 keeps `check_folder` and the pools out of this module's neighbours.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::base::async_util::unbounded;
use gpui_kit::{Context, EventEmitter};
use workbench::project_list::Checks;
use workbench::{FolderError, FolderErrorKind};

use super::CheckFolder;

/// The real check of a folder (the default of `ProjectsSetup.check`); blocks on the disk, so it runs on a thread.
pub fn check_folder(path: &Path) -> Result<PathBuf, FolderError> {
    workbench::check_folder(path)
}

/// The check `ProjectsSetup::none` starts with.
pub fn real() -> CheckFolder {
    Arc::new(check_folder)
}

/// What a check brings to the window.
pub enum CheckEvent {
    /// A row's answer changed what the list shows.
    Changed,
    /// The folder of the row the user chose is checked: open it, or tell why not.
    Chosen(Result<PathBuf, FolderError>),
}

/// The checks of the shown list: what each path's last check said and which are in flight.
pub struct Checker {
    check: CheckFolder,
    running: HashSet<PathBuf>,
    states: Checks,
    /// The row whose answer opens the folder; a later choice replaces it.
    chosen: Option<PathBuf>,
}

impl EventEmitter<CheckEvent> for Checker {}

impl Checker {
    pub fn new(check: CheckFolder) -> Self {
        Checker { check, running: HashSet::new(), states: Checks::new(), chosen: None }
    }

    pub fn states(&self) -> &Checks {
        &self.states
    }

    /// Checks every path that has no check in flight.
    pub fn start(&mut self, paths: impl IntoIterator<Item = PathBuf>, cx: &mut Context<Self>) {
        for path in paths {
            if self.running.insert(path.clone()) {
                self.spawn(path, cx);
            }
        }
    }

    /// The user chose `path`: it opens when its check (the one in flight, else a new one) finds the folder.
    pub fn choose(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.chosen = Some(path.clone());
        self.start([path], cx);
    }

    fn spawn(&self, path: PathBuf, cx: &mut Context<Self>) {
        let (sender, answers) = unbounded();
        let check = self.check.clone();
        let folder = path.clone();
        std::thread::spawn(move || {
            let _ = sender.try_send(check(&folder));
        });
        cx.spawn(async move |this, cx| {
            // A check that panicked sends nothing: the path is free for a new check.
            let answer = answers.recv().await.ok();
            let _ = this.update(cx, |this, cx| this.answered(path, answer, cx));
        })
        .detach();
    }

    fn answered(&mut self, path: PathBuf, answer: Option<Result<PathBuf, FolderError>>, cx: &mut Context<Self>) {
        self.running.remove(&path);
        let Some(answer) = answer else {
            if self.chosen.as_ref() == Some(&path) {
                self.chosen = None;
            }
            return;
        };
        let state: Result<(), FolderErrorKind> = answer.as_ref().map(|_| ()).map_err(|error| error.kind);
        self.states.insert(path.clone(), state);
        cx.emit(CheckEvent::Changed);
        if self.chosen.as_ref() == Some(&path) {
            self.chosen = None;
            cx.emit(CheckEvent::Chosen(answer));
        }
    }
}

//! Files the program was started with: the window that has their project open shows them, a new window opens
//! the project first.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use contract::{FileRequest, Opening};
use gpui_kit::base::async_util::unbounded;
use gpui_kit::*;
use window_link::Listener;
use workbench::{FolderError, Notice, resolve_cli_argument};

use super::AppWindow;

/// Hands the file of `simple-ide <file>` to the window that has it in its folder; false when `arg` is no file or none has.
pub(crate) fn hand_over(home: &Path, arg: &OsStr) -> bool {
    let file = Path::new(arg);
    file.is_file()
        && file.canonicalize().is_ok_and(|file| window_link::open(&home.join(window_link::FOLDER), &file))
}

impl AppWindow {
    /// The command-line path. The first frame does not wait for the disk.
    pub(super) fn open_argument(&mut self, arg: OsString, cx: &mut Context<Self>) {
        let cwd = std::env::current_dir().unwrap_or_default();
        cx.spawn(async move |this, cx| {
            let checked = cx.background_spawn(async move { resolve_cli_argument(&arg, &cwd) }).await;
            let _ = this.update(cx, |this, cx| match checked {
                Ok((folder, file)) => {
                    this.open_here(folder, this.origin, cx);
                    file.into_iter().for_each(|file| this.show_file(file, cx));
                }
                Err(error) => this.cannot_open_from_command_line(error, cx),
            });
        })
        .detach();
    }

    /// The list was not read before the window opened: the toast waits for it, to say whether it offers a row.
    fn cannot_open_from_command_line(&mut self, error: FolderError, cx: &mut Context<Self>) {
        // The record is of that folder's window, so no folder chosen later gets it.
        self.adoption.pending = None;
        let read = self.recent.update(cx, |recent, cx| recent.refresh(cx));
        cx.spawn(async move |this, cx| {
            read.await;
            let _ = this.update(cx, |this, cx| {
                let choice = this.recent_choice(cx);
                this.notices.push(Notice::cannot_open_from_command_line(&error, this.home.as_deref(), choice));
                cx.notify();
            });
        })
        .detach();
    }

    /// From now on the files of this folder come here. Files and the network are off the UI thread.
    pub(super) fn listen_for_files(&mut self, folder: &Path, cx: &mut Context<Self>) {
        let old = self.listener.take();
        let Some(dir) = self.app_home.as_ref().map(|home| home.join(window_link::FOLDER)) else { return };
        let folder = folder.to_path_buf();
        let (send, files) = unbounded();
        self.listening = cx.spawn(async move |this, cx| {
            let started = cx.background_spawn(async move {
                drop(old);
                Listener::start(&dir, &folder, move |file| drop(send.try_send(file)))
            });
            match started.await {
                Ok(listener) => {
                    if this.update(cx, |this, _| this.listener = Some(listener)).is_err() {
                        return;
                    }
                }
                Err(error) => return log::warn!("files from outside open in a window of their own: {error}"),
            }
            while let Ok(file) = files.recv().await {
                let shown = this.update(cx, |this, cx| {
                    this.show_file(file, cx);
                    this.handle
                });
                let Ok(handle) = shown else { return };
                let _ = cx.update(|cx| {
                    cx.activate(true);
                    handle.update(cx, |_, window, _| window.activate_window())
                });
            }
        });
    }

    /// Opens a tab for the file, once the tabs of the folder are back.
    pub(super) fn show_file(&mut self, file: PathBuf, cx: &mut Context<Self>) {
        self.files_to_show.push(file);
        if !self.restoring {
            self.show_files(cx);
        }
    }

    /// The folder's tabs are back.
    pub(super) fn restored(&mut self, cx: &mut Context<Self>) {
        self.restoring = false;
        self.show_files(cx);
    }

    fn show_files(&mut self, cx: &mut Context<Self>) {
        let (files, open_file) = (std::mem::take(&mut self.files_to_show), self.ports.open_file.clone());
        // The port reads the window, which is being changed now.
        cx.defer(move |cx| {
            for path in files {
                open_file(FileRequest { path, at: None, opening: Opening::Keep }, cx);
            }
        });
    }

    /// The window closes: its file goes before the program ends.
    pub(super) fn stop_listening(&mut self) {
        self.listening = Task::ready(());
        self.listener = None;
    }
}

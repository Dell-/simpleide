//! The expanded folders of the open folder, kept in a file of the state folder and brought back from it.

use std::io::{ErrorKind, Read as _};

use file_tree::{KEPT_BYTES, read_kept, write_kept};
use workbench::private_file::write_file;

use super::*;

pub(super) struct Kept {
    file: PathBuf,
    /// What the file holds; none until it is read, and nothing is written before that.
    held: Option<String>,
    pending: Option<String>,
    writing: bool,
}

/// The folders `file` names and the text it holds; no folders for one that is absent or not ours. None for a file that
/// cannot be read: it is not written over.
fn read(file: &Path) -> Option<(Vec<PathBuf>, String)> {
    let mut bytes = Vec::new();
    let read = std::fs::File::open(file).and_then(|file| file.take(KEPT_BYTES as u64 + 1).read_to_end(&mut bytes));
    match read {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            log::warn!("cannot read the kept tree {}: {error}", file.display());
            return None;
        }
        _ => {}
    }
    Some(match read_kept(&bytes) {
        Some(folders) => (folders, String::from_utf8(bytes).unwrap_or_default()),
        None => (Vec::new(), write_kept(&[])),
    })
}

impl TreeView {
    /// Expands the folders `file` names, and keeps in it those the user sees expanded from now on.
    pub(crate) fn keep_folders_in(&mut self, file: PathBuf, cx: &mut Context<Self>) {
        self.kept = Some(Kept { file: file.clone(), held: None, pending: None, writing: false });
        let read = cx.background_spawn(async move { read(&file) });
        cx.spawn(async move |this, cx| {
            let found = read.await;
            let _ = this.update(cx, |this, cx| {
                let Some((folders, held)) = found else {
                    this.kept = None;
                    return;
                };
                if let Some(kept) = &mut this.kept {
                    kept.held = Some(held);
                }
                this.expand_kept(folders, cx);
            });
        })
        .detach();
    }

    /// Expands those of the kept folders that can be already; the scroll stays where the user has it.
    fn expand_kept(&mut self, folders: Vec<PathBuf>, cx: &mut Context<Self>) {
        let requests = self.tree.bring_back(folders);
        self.sync_watch();
        for request in requests {
            self.load(request, None, cx);
        }
        self.build_rows();
        self.keep_folders(cx);
        cx.notify();
    }

    /// Writes the expanded folders when they are not what the file holds.
    pub(super) fn keep_folders(&mut self, cx: &mut Context<Self>) {
        let Some(Kept { held: Some(held), pending, .. }) = &mut self.kept else { return };
        let Some(folders) = self.tree.expanded_folders() else { return };
        let text = write_kept(&folders);
        if text == *held {
            return;
        }
        held.clone_from(&text);
        *pending = Some(text);
        self.write_kept_folders(cx);
    }

    /// Writes the newest pending text off the UI thread, one write at a time.
    fn write_kept_folders(&mut self, cx: &mut Context<Self>) {
        let Some(kept) = &mut self.kept else { return };
        if kept.writing {
            return;
        }
        let Some(text) = kept.pending.take() else { return };
        kept.writing = true;
        let file = kept.file.clone();
        let write = cx.background_spawn(async move {
            if let Err(error) = write_file(&file, &text) {
                log::warn!("cannot keep the tree in {}: {error}", file.display());
            }
        });
        cx.spawn(async move |this, cx| {
            write.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(kept) = &mut this.kept {
                    kept.writing = false;
                }
                this.write_kept_folders(cx);
            });
        })
        .detach();
    }
}

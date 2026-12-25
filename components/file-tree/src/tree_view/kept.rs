//! The expanded folders of the project, kept in the file `tree` of its `.side` and brought back from it.

use std::io::{ErrorKind, Read as _};

use file_tree::{KEPT_BYTES, read_kept, write_kept};
use workbench::side::{self, Document, SideError};

use super::*;

const TREE: &str = "tree";
const HEADER: &str = "# simple-ide: the folders expanded in this project's tree";
const KEYS: [&str; 1] = ["folder"];

pub(super) struct Kept {
    project: PathBuf,
    /// What the file holds; none until it is read, and nothing is written before that.
    held: Option<String>,
    pending: Option<String>,
    writing: bool,
}

/// The kept folders and their text. None for a file that cannot be read: it is not written over.
fn read(project: &Path, older: Option<&Path>) -> Option<(Vec<PathBuf>, String)> {
    let text = match side::read(project, TREE) {
        Ok(Some(document)) => {
            let folders = document.pairs().into_iter().filter(|(key, _)| KEYS.contains(&key.as_str()));
            folders.fold(write_kept(&[]).into_bytes(), |mut text, (_, folder)| {
                text.extend(folder);
                text.push(b'\n');
                text
            })
        }
        Ok(None) => older.map(read_older).unwrap_or_default(),
        Err(error) => {
            log::warn!("cannot read the kept tree {}: {}", error.path().display(), error.reason());
            match error {
                SideError::Read { .. } => return None,
                _ => Vec::new(),
            }
        }
    };
    Some(match read_kept(&text) {
        Some(folders) => (folders, String::from_utf8(text).unwrap_or_default()),
        None => (Vec::new(), write_kept(&[])),
    })
}

/// What an older build kept in `file`; nothing when it cannot be read.
fn read_older(file: &Path) -> Vec<u8> {
    let mut bytes = Vec::new();
    let read = std::fs::File::open(file).and_then(|file| file.take(KEPT_BYTES as u64 + 1).read_to_end(&mut bytes));
    match read {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            log::warn!("cannot read the kept tree {}: {error}", file.display());
            Vec::new()
        }
        _ => bytes,
    }
}

fn document(text: &str) -> Document {
    let folders = text.lines().skip(1).map(|line| (KEYS[0].to_string(), line.as_bytes().to_vec()));
    Document::new(HEADER, &KEYS, folders.collect())
}

impl TreeView {
    /// Expands the folders kept in `project`, or in the file `older` while it has none, and keeps those the user sees
    /// expanded from now on.
    pub(crate) fn keep_folders_of(&mut self, project: PathBuf, older: Option<PathBuf>, cx: &mut Context<Self>) {
        self.kept = Some(Kept { project: project.clone(), held: None, pending: None, writing: false });
        let read = cx.background_spawn(async move { read(&project, older.as_deref()) });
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
        let project = kept.project.clone();
        let write = cx.background_spawn(async move {
            if let Err(error) = side::write(&project, TREE, &document(&text), None) {
                log::warn!("cannot keep the tree in {}: {}", error.path().display(), error.reason());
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

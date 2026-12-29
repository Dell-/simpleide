//! The expanded folders of the project, kept in the file `tree` of its `.side` and brought back from it.

use std::io::{ErrorKind, Read as _};

use contract::{SideChoice, SideFiles};
use file_tree::{KEPT_BYTES, read_kept, write_kept};
use workbench::places::Places;
use workbench::side::{Document, SideError, Written};
use workbench::signed::{self, Read};

use super::*;

const TREE: &str = "tree";
const HEADER: &str = "# simple-ide: the folders expanded in this project's tree";
const KEYS: [&str; 1] = ["folder"];

pub(super) struct Kept {
    places: Places,
    project: PathBuf,
    side_files: SideFiles,
    /// What the file holds; none until it is read, and nothing is written before that.
    held: Option<String>,
    pending: Option<String>,
    writing: bool,
}

struct Found {
    folders: Vec<PathBuf>,
    held: String,
    unsigned: bool,
}

/// None for a file that is not to be written over.
fn read(places: &Places, project: &Path, older: Option<&Path>) -> Option<Found> {
    let mut unsigned = false;
    let text = match signed::read(places, project, TREE) {
        Ok(Read::File(document)) => {
            let folders = document.pairs().into_iter().filter(|(key, _)| KEYS.contains(&key.as_str()));
            folders.fold(write_kept(&[]).into_bytes(), |mut text, (_, folder)| {
                text.extend(folder);
                text.push(b'\n');
                text
            })
        }
        Ok(Read::Missing { was_here: false }) => older.map(read_older).unwrap_or_default(),
        Ok(Read::Refused | Read::Missing { was_here: true }) => Vec::new(),
        Err(error) => {
            log::warn!("cannot read the kept tree {}: {}", error.path().display(), error.reason());
            match error {
                SideError::Format { .. } | SideError::Newer { .. } => Vec::new(),
                SideError::Unsigned { .. } => {
                    unsigned = true;
                    Vec::new()
                }
                _ => return None,
            }
        }
    };
    Some(match read_kept(&text) {
        Some(folders) => Found { folders, held: String::from_utf8(text).unwrap_or_default(), unsigned },
        None => Found { folders: Vec::new(), held: write_kept(&[]), unsigned },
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
    pub(crate) fn keep_folders_of(
        &mut self,
        places: Places,
        project: PathBuf,
        older: Option<PathBuf>,
        side_files: SideFiles,
        cx: &mut Context<Self>,
    ) {
        let this = cx.weak_entity();
        let chosen = move |choice, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.carry_out(choice, cx));
        };
        side_files.keeps(TREE, chosen, cx);
        self.kept = Some(Kept {
            places: places.clone(),
            project: project.clone(),
            side_files,
            held: None,
            pending: None,
            writing: false,
        });
        let read = cx.background_spawn(async move { read(&places, &project, older.as_deref()) });
        cx.spawn(async move |this, cx| {
            let found = read.await;
            let _ = this.update(cx, |this, cx| {
                let Some(found) = found else {
                    this.kept = None;
                    return;
                };
                // The frame answered meanwhile that the file is not to be used.
                let Some(kept) = &mut this.kept else { return };
                kept.held = Some(found.held);
                if found.unsigned {
                    kept.side_files.arrived(cx);
                }
                this.expand_kept(found.folders, cx);
            });
        })
        .detach();
    }

    fn carry_out(&mut self, choice: SideChoice, cx: &mut Context<Self>) {
        match choice {
            SideChoice::Restore => {
                if let Some(held) = self.kept.as_mut().and_then(|kept| kept.held.as_mut()) {
                    held.clear();
                }
                self.keep_folders(cx);
            }
            SideChoice::Leave => self.kept = None,
            // What the user has expanded stays; the next opening shows the file.
            SideChoice::Read => {}
        }
    }

    /// Expands those of the kept folders that can be already; the scroll stays where the user has it.
    fn expand_kept(&mut self, folders: Vec<PathBuf>, cx: &mut Context<Self>) {
        let requests = self.tree.bring_back(folders);
        self.sync_watch();
        for request in requests {
            self.load(request, None, cx);
        }
        self.build_rows(cx);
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
        let (places, project) = (kept.places.clone(), kept.project.clone());
        let write = cx.background_spawn(async move { signed::write(&places, &project, TREE, &document(&text), None) });
        cx.spawn(async move |this, cx| {
            let written = write.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(kept) = &mut this.kept {
                    kept.writing = false;
                    match written {
                        Ok(Written::Restored(_)) => kept.side_files.restored(TREE, cx),
                        Ok(_) => {}
                        Err(SideError::Unsigned { .. }) => kept.side_files.arrived(cx),
                        Err(error) => {
                            log::warn!("cannot keep the tree in {}: {}", error.path().display(), error.reason());
                        }
                    }
                }
                this.write_kept_folders(cx);
            });
        })
        .detach();
    }
}

//! Keeps the work area's layout between launches: one file per folder in the user's state folder.

use std::collections::HashMap;
use std::io::{self, ErrorKind};
use std::time::Duration;

use contract::points::RestoreItem;
use contract::{FileRequest, LaunchFacts, Opening};
use workbench::private_file::{self, make_private_folder, write_file};

use super::*;
use crate::work_area::keep::{self, Kept};

fn layout_file(facts: &dyn LaunchFacts, folder: &Path) -> Option<PathBuf> {
    private_file::folder_file(&|name| facts.var(name), "layouts", folder)
}

/// A kept layout with at least one tab.
struct KeptLayout {
    side: Option<f32>,
    tree: Kept,
    labels: HashMap<usize, String>,
}

/// What `read_layout` found.
enum Found {
    Layout(KeptLayout),
    /// No file, an empty tree (every tab was closed) or a damaged file, now set aside.
    Nothing,
    /// The file is there and must not be written over.
    Unreadable,
}

fn read_layout(file: &Path) -> Found {
    let bytes = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Found::Nothing,
        Err(error) => {
            log::warn!("cannot read the kept layout {}: {error}", file.display());
            return Found::Unreadable;
        }
    };
    let reason = match parse_layout(&bytes) {
        Ok(found) => return found,
        Err(reason) => reason,
    };
    log::warn!("the kept layout {} is damaged: {reason}", file.display());
    match set_aside(file, &bytes) {
        Ok(()) => Found::Nothing,
        Err(error) => {
            log::warn!("cannot set aside the kept layout {}: {error}", file.display());
            Found::Unreadable
        }
    }
}

/// `Err` says why the file is damaged.
fn parse_layout(bytes: &[u8]) -> Result<Found, &'static str> {
    let text = std::str::from_utf8(bytes).map_err(|_| "it is not UTF-8")?;
    let (side, body) = match text.split_once('\n') {
        Some((first, rest)) if first.starts_with("side ") => (first["side ".len()..].parse::<f32>().ok(), rest),
        _ => (None, text),
    };
    if body.lines().all(str::is_empty) {
        return Ok(Found::Nothing);
    }
    let tree = keep::parse(body).ok_or("its tree does not parse")?;
    let mut tabs = Vec::new();
    tabs_of(&tree, &mut tabs);
    if tabs.is_empty() {
        return Ok(Found::Nothing);
    }
    Ok(Found::Layout(KeptLayout { side, tree, labels: keep::parse_labels(body) }))
}

/// Renames a damaged file out of the way, unless another window of the folder replaced it since it was read.
fn set_aside(file: &Path, damaged: &[u8]) -> io::Result<()> {
    match std::fs::read(file) {
        Ok(now) if now == damaged => {}
        Ok(_) => return Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    }
    make_private_folder(file)?;
    let aside = file.with_extension("damaged");
    std::fs::rename(file, &aside)?;
    workbench::set_mode(&aside, 0o600)
}

/// Each tab of the tree as its kind's key and its path, in the order of the tab lines.
fn tabs_of(kept: &Kept, out: &mut Vec<(String, Option<String>)>) {
    match kept {
        Kept::Split(_, children) => children.iter().for_each(|(child, _)| tabs_of(child, out)),
        Kept::Panel { kind, tabs, .. } => out.extend(tabs.iter().map(|tab| (kind.clone(), tab.clone()))),
    }
}

impl AppWindow {
    /// Writes the layout when it changed since the last write; nothing while a kept one is being brought back.
    pub(super) fn keep_layout(&mut self, cx: &mut Context<Self>) {
        if self.restoring || self.leave_kept_file || self.folder.is_gone() {
            return;
        }
        let Some(folder) = self.folder.path() else { return };
        let text = format!("side {}\n{}", self.side_width, self.work.read(cx).keep_text(cx));
        if text == self.kept_text {
            return;
        }
        if let Some(file) = layout_file(self.registry.facts(), folder) {
            self.layout_pending = Some((file, text.clone()));
            self.write_layout(cx);
        }
        self.kept_text = text;
    }

    /// Writes the newest pending text off the UI thread; one write at a time, so a drag that changes the text on every
    /// move costs one write per finished write, not one per move.
    fn write_layout(&mut self, cx: &mut Context<Self>) {
        if self.layout_writing {
            return;
        }
        let Some((file, text)) = self.layout_pending.take() else { return };
        self.layout_writing = true;
        let write = cx.background_spawn(async move {
            if let Err(error) = write_file(&file, &text) {
                log::warn!("cannot keep the layout in {}: {error}", file.display());
            }
        });
        cx.spawn(async move |this, cx| {
            write.await;
            let _ = this.update(cx, |this, cx| {
                this.layout_writing = false;
                this.write_layout(cx);
            });
        })
        .detach();
    }

    /// Brings back the folder's kept layout: reads it off the UI thread, makes its items, waits for its files, then
    /// builds its tree. When there is none, the kinds that open with a folder open as before.
    pub(super) fn restore_layout(&mut self, folder: &Path, cx: &mut Context<Self>) {
        self.restoring = true;
        self.leave_kept_file = false;
        let folder = folder.to_path_buf();
        let work = self.work.clone();
        let read = layout_file(self.registry.facts(), &folder)
            .map(|file| cx.background_spawn(async move { read_layout(&file) }));
        cx.spawn(async move |this, cx| {
            let found = match read {
                Some(read) => read.await,
                None => Found::Nothing,
            };
            let _ = this.update(cx, |this, cx| {
                // Another folder was opened while the file was read.
                if this.work != work {
                    return;
                }
                match found {
                    Found::Layout(layout) => this.bring_back(&folder, layout, cx),
                    Found::Nothing | Found::Unreadable => {
                        this.leave_kept_file = matches!(found, Found::Unreadable);
                        this.open_folder_items(&folder, cx);
                        this.restored(cx);
                    }
                }
            });
        })
        .detach();
    }

    fn bring_back(&mut self, folder: &Path, layout: KeptLayout, cx: &mut Context<Self>) {
        let KeptLayout { side, tree, mut labels } = layout;
        let mut tabs = Vec::new();
        tabs_of(&tree, &mut tabs);
        if let Some(width) = side {
            self.side_width = width.clamp(160., 2000.);
        }
        // A kind this launch lacks may be back at the next one, when the part that cannot run does.
        let unknown_kind = tabs.iter().any(|(key, _)| self.kinds.by_key(key).is_none());
        self.leave_kept_file = self.registry.lacks_a_part() && unknown_kind;
        self.work.update(cx, |work, _| work.restoring = true);
        let mut made: HashMap<usize, ItemId> = HashMap::new();
        let mut files = Vec::new();
        for (number, (key, path)) in tabs.into_iter().enumerate() {
            let Some(kind) = self.kinds.by_key(&key).map(|kind| kind.id) else { continue };
            match path {
                Some(path) => files.push(PathBuf::from(path)),
                None => {
                    let kept = labels
                        .remove(&number)
                        .map(|label| RestoreItem { label, later_labels: labels.values().cloned().collect() });
                    match self.add_item(kind, folder.to_path_buf(), NewAt::Open, kept.as_ref(), cx) {
                        Some(item) => {
                            made.insert(number, item);
                        }
                        None => self.leave_kept_file |= !self.kinds.get(kind).is_hint(),
                    }
                }
            }
        }
        let open_file = self.ports.open_file.clone();
        let restored_into = self.work.clone();
        let project = folder.to_path_buf();
        cx.spawn(async move |this, cx| {
            // A file that is gone is left out without a message. The others are asked for, and their opener
            // says why one does not open: so does one outside the project whose folder is missing too, which may
            // lie on a disk that is not mounted yet.
            let files = cx
                .background_spawn(async move {
                    let mut files = files;
                    files.retain(|path| {
                        !matches!(path.try_exists(), Ok(false))
                            || !path.starts_with(&project) && path.parent().is_some_and(|parent| !parent.exists())
                    });
                    files
                })
                .await;
            // Another folder was opened while the disk was asked.
            if !this.read_with(cx, |this, _| this.work == restored_into).unwrap_or(false) {
                return;
            }
            let expected = files.len();
            for path in files {
                let request = FileRequest { path, at: None, opening: Opening::Keep };
                cx.update(|cx| open_file(request, cx));
            }
            // The files are read off the UI thread: wait for their tabs, at most 5 s.
            for _ in 0..50 {
                let ready = this
                    .update(cx, |this, cx| this.work.read(cx).file_items(cx).len() >= expected)
                    .unwrap_or(true);
                if ready {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(100)).await;
            }
            let _ = this.update(cx, |this, cx| {
                // Another folder was opened while the files were read.
                if this.work != restored_into {
                    return;
                }
                let mut files = this.work.read(cx).file_items(cx);
                let kinds = this.kinds.clone();
                // An item closed while the files were read must not come back into the tree.
                let work = this.work.read(cx);
                made.retain(|_, item| work.holds(*item));
                let mut previews = Vec::new();
                let mut item_of = |number: usize, path: Option<&str>| match path {
                    Some(path) => {
                        let index = files.iter().position(|(_, p)| p == path)?;
                        Some(files.remove(index).0)
                    }
                    None => made.remove(&number),
                };
                match keep::to_saved(&tree, &kinds, &mut item_of, &mut previews) {
                    Some(saved) => this.work.update(cx, |work, cx| work.rebuild_layout(&saved, &previews, cx)),
                    None => this.work.update(cx, |work, _| work.restoring = false),
                }
                this.restored(cx);
                cx.notify();
            });
        })
        .detach();
    }
}

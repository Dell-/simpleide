//! Keeps the work area's layout between launches: the file `layout` in the project's `.side`.

use std::collections::HashMap;
use std::io::ErrorKind;
use std::time::Duration;

use contract::points::RestoreItem;
use contract::{FileRequest, LaunchFacts, Opening};
use gpui_kit::base::async_util::unbounded;
use workbench::places::Places;
use workbench::private_file;
use workbench::project_notices::{cannot_read_settings, cannot_save_layout};
use workbench::side::{self, Document, SideError, Written};
use workbench::signed::{self, Read};

use super::*;
use crate::work_area::keep::{self, Kept};

pub(super) const LAYOUT: &str = "layout";
const HEADER: &str = "# simple-ide: this project's window layout";
/// The first word of each line of the layout's text.
const KEYS: [&str; 6] = ["side", "split", "share", "panel", "tab", "label"];

/// The file an older build kept the layout of `folder` in; read only while the project has none of its own.
fn older_file(facts: &dyn LaunchFacts, folder: &Path) -> Option<PathBuf> {
    private_file::folder_file(&|name| facts.var(name), "layouts", folder)
}

fn document(text: &str) -> Document {
    let pairs = text.lines().filter_map(|line| line.split_once(' '));
    Document::new(HEADER, &KEYS, pairs.map(|(key, value)| (key.to_string(), value.as_bytes().to_vec())).collect())
}

/// The layout's text; the lines of a newer build are left out.
fn text_of(document: &Document) -> Option<String> {
    let mut text = String::new();
    for (key, value) in document.pairs() {
        if KEYS.contains(&key.as_str()) {
            let value = String::from_utf8(value).ok().filter(|value| !value.contains(['\n', '\r']))?;
            text.push_str(&format!("{key} {value}\n"));
        }
    }
    Some(text)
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
    /// No file, or an empty tree (every tab was closed).
    Nothing,
    /// Changed since the check.
    Unsigned,
    /// The project's file is there and is no layout.
    Unreadable(SideError),
}

fn read_layout(places: &Places, folder: &Path, older: Option<&Path>) -> Found {
    let document = match signed::read(places, folder, LAYOUT) {
        Ok(Read::File(document)) => document,
        Ok(Read::Missing { was_here: false }) => return older.map_or(Found::Nothing, read_older),
        Ok(Read::Refused | Read::Missing { was_here: true }) => return Found::Nothing,
        Err(SideError::Unsigned { .. }) => return Found::Unsigned,
        Err(error) => return Found::Unreadable(error),
    };
    let found = text_of(&document).and_then(|text| parse_layout(&text, |tree| tree.in_project(folder)));
    found.unwrap_or_else(|| {
        let path = side::file(folder, LAYOUT);
        Found::Unreadable(SideError::Format { path, line: 0, reason: "it is not a layout".into() })
    })
}

fn read_older(file: &Path) -> Found {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Found::Nothing,
        Err(error) => {
            log::warn!("cannot read the kept layout {}: {error}", file.display());
            return Found::Nothing;
        }
    };
    parse_layout(&text, Some).unwrap_or(Found::Nothing)
}

/// `None` when the text is damaged; `whole` gives the tree its full paths.
fn parse_layout(text: &str, whole: impl FnOnce(Kept) -> Option<Kept>) -> Option<Found> {
    let (side, body) = match text.split_once('\n') {
        Some((first, rest)) if first.starts_with("side ") => (first["side ".len()..].parse::<f32>().ok(), rest),
        _ => (None, text),
    };
    if body.lines().all(str::is_empty) {
        return Some(Found::Nothing);
    }
    let tree = whole(keep::parse(body)?)?;
    let mut tabs = Vec::new();
    tabs_of(&tree, &mut tabs);
    if tabs.is_empty() {
        return Some(Found::Nothing);
    }
    Some(Found::Layout(KeptLayout { side, tree, labels: keep::parse_labels(body) }))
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
        // A line that is being dragged would leave a version in the record at each move.
        let dragged = self.side_drag || self.work.read(cx).is_divider_dragged();
        if self.restoring
            || self.leave_kept_file
            || self.folder.is_gone()
            || dragged
            || self.asking.is_asking_again_about(LAYOUT)
        {
            return;
        }
        let Some(folder) = self.folder.path().filter(|_| self.app_home.is_some()).map(Path::to_path_buf) else {
            return;
        };
        let text = self.layout_text(&folder, cx);
        if text == self.kept_text {
            return;
        }
        self.kept_text.clone_from(&text);
        self.layout_pending = Some((folder, text));
        self.write_layout(cx);
    }

    fn layout_text(&self, folder: &Path, cx: &App) -> String {
        format!("side {:.0}\n{}", self.side_width, self.work.read(cx).keep_text(folder, cx))
    }

    /// What is on the screen now is no change of the user's: nothing is written into the project for it.
    pub(super) fn take_as_kept(&mut self, folder: &Path, cx: &mut Context<Self>) {
        self.kept_text = self.layout_text(folder, cx);
    }

    /// `keep_layout`, answered when the newest text is on disk.
    pub(super) fn keep_layout_now(&mut self, cx: &mut Context<Self>) -> Task<()> {
        self.keep_layout(cx);
        if !self.layout_writing {
            return Task::ready(());
        }
        let (waiter, written) = unbounded::<()>();
        self.layout_waiters.push(waiter);
        // Nothing is sent: the answer is the sender's drop.
        cx.background_spawn(async move {
            let _ = written.recv().await;
        })
    }

    /// Writes the newest pending text off the UI thread; one write at a time, so a drag that changes the text on every
    /// move costs one write per finished write, not one per move.
    fn write_layout(&mut self, cx: &mut Context<Self>) {
        if self.layout_writing {
            return;
        }
        let Some(places) = self.places() else {
            self.layout_waiters.clear();
            return;
        };
        let Some((folder, text)) = self.layout_pending.take() else {
            self.layout_waiters.clear();
            return;
        };
        self.layout_writing = true;
        let project = folder.clone();
        let write =
            cx.background_spawn(async move { signed::write(&places, &project, LAYOUT, &document(&text), None) });
        cx.spawn(async move |this, cx| {
            let written = write.await;
            let _ = this.update(cx, |this, cx| {
                this.layout_writing = false;
                // What a notice or a question says is about the folder that the window shows.
                let still_open = this.folder.path() == Some(folder.as_path());
                match written {
                    Ok(Written::Restored(_)) if still_open => this.tell_restored(LAYOUT, cx),
                    Ok(_) => {}
                    // A file changed outside is no failure to save.
                    Err(SideError::Unsigned { .. }) => {
                        if still_open {
                            this.settings_arrived(cx);
                        }
                    }
                    Err(error) => {
                        log::warn!("cannot keep the layout in {}: {}", error.path().display(), error.reason());
                        if !std::mem::replace(&mut this.layout_notice_shown, true) {
                            this.notices.push(cannot_save_layout(&folder, &error, this.home.as_deref()));
                            cx.notify();
                        }
                    }
                }
                this.write_layout(cx);
            });
        })
        .detach();
    }

    /// Brings back the folder's kept layout: reads it off the UI thread, makes its items, waits for its files, then
    /// builds its tree. When there is none, or `.side` is not to be `read`, the kinds that open with a folder open
    /// as before.
    pub(super) fn restore_layout(&mut self, folder: &Path, read: bool, cx: &mut Context<Self>) {
        self.restoring = true;
        self.leave_kept_file = false;
        let folder = folder.to_path_buf();
        let work = self.work.clone();
        let read = self.places().filter(|_| read).map(|places| {
            let (folder, older) = (folder.clone(), older_file(self.registry.facts(), &folder));
            cx.background_spawn(async move { read_layout(&places, &folder, older.as_deref()) })
        });
        let pending = self.pending_for(&folder);
        cx.spawn(async move |this, cx| {
            let found = match read {
                Some(read) => read.await,
                None => Found::Nothing,
            };
            let committed = match pending {
                Some(pending) => pending.committed(cx.background_executor().clone()).await,
                None => None,
            };
            // One update: the parts have their state before any item of the layout is brought back.
            cx.update(|cx| {
                if let Some(committed) = committed {
                    committed.adopt(&this, cx);
                }
                let _ = this.update(cx, |this, cx| {
                    // Another folder was opened while the file was read.
                    if this.work != work {
                        return;
                    }
                    match found {
                        Found::Layout(layout) => this.bring_back(&folder, layout, cx),
                        Found::Nothing | Found::Unsigned | Found::Unreadable(_) => {
                            let unsigned = matches!(found, Found::Unsigned);
                            if let Found::Unreadable(error) = found {
                                let notice = cannot_read_settings(error.path(), &error.reason(), this.home.as_deref());
                                this.notices.push(notice);
                                cx.notify();
                            }
                            this.open_folder_items(&folder, cx);
                            this.take_as_kept(&folder, cx);
                            this.restored(cx);
                            if unsigned {
                                this.settings_arrived(cx);
                            }
                        }
                    }
                });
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
        self.leave_kept_file = self.registry.lacks_a_kind() && unknown_kind;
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
            let within = project.clone();
            // A file that is gone is left out without a message. The others are asked for, and their opener
            // says why one does not open: so does one outside the project whose folder is missing too, which may
            // lie on a disk that is not mounted yet.
            let files = cx
                .background_spawn(async move {
                    let mut files = files;
                    files.retain(|path| {
                        !matches!(path.try_exists(), Ok(false))
                            || !path.starts_with(&within) && path.parent().is_some_and(|parent| !parent.exists())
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
                let ready =
                    this.update(cx, |this, cx| this.work.read(cx).file_items(cx).len() >= expected).unwrap_or(true);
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
                this.take_as_kept(&project, cx);
                this.restored(cx);
                cx.notify();
            });
        })
        .detach();
    }
}

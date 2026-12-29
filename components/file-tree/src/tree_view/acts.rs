//! What the menu's Rename, Delete, Copy and Paste do, for the menu and for their keys.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use file_tree::ops;
use gpui_kit::*;

use super::TreeView;
use crate::notice::post_refused;

actions!(file_tree, [Rename, Delete, CopyFiles, PasteFiles]);

/// A release followed by a press sooner than this is the system repeating a held key, not a hand.
const REPEAT_GAP: Duration = Duration::from_millis(30);

/// Lets one press of the key that deletes take one row: held down, it would take one after another as the selection
/// moves on. The action says neither which key it came from nor whether that key is held, and a held key may come as
/// presses with no release between them, or with one right before.
#[derive(Default)]
pub(super) struct DeleteKey {
    /// Set by a Delete until the next one is known to be a new press; holds when a key was last released since.
    spent: Option<Option<Instant>>,
    platform_down: bool,
    /// The last key the tree heard go down, until it is let go.
    heard: Option<String>,
}

impl DeleteKey {
    /// Whether this Delete is a new press.
    pub(super) fn take(&mut self, now: Instant, platform: bool) -> bool {
        // The tree hears no modifier that went down while the keyboard was elsewhere.
        self.platform_down = platform;
        let new = self.spent.is_none_or(|released| released.is_some_and(|at| now - at >= REPEAT_GAP));
        // A release too close to this press is used up: a later repeat without one must not count from it.
        self.spent = Some(None);
        new
    }

    /// A key of the tree that is not Delete's.
    pub(super) fn pressed(&mut self, key: &str) {
        self.arm();
        self.heard = Some(key.to_string());
    }

    pub(super) fn released(&mut self, key: &str, now: Instant) {
        // A key that was down before a Delete and is let go after it says nothing about Delete's own key.
        if self.heard.take_if(|heard| heard == key).is_some() {
            return;
        }
        if let Some(released) = &mut self.spent {
            *released = Some(now);
        }
    }

    pub(super) fn modifiers_changed(&mut self, platform: bool) {
        // No release of a key is sent while this modifier is down, so its own release has to do.
        if self.platform_down && !platform {
            self.arm();
        }
        self.platform_down = platform;
    }

    /// The next Delete is a new press.
    pub(super) fn arm(&mut self) {
        self.spent = None;
    }
}

impl TreeView {
    pub(super) fn with_acts<E: InteractiveElement>(root: E, cx: &mut Context<Self>) -> E {
        root.on_action(cx.listener(|this, _: &Rename, window, cx| {
            this.delete_key.arm();
            if let Some((path, _)) = this.row_of_key() {
                this.rename_row(&path, window, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &Delete, window, cx| {
            if this.delete_key.take(cx.background_executor().now(), window.modifiers().platform)
                && let Some(path) = this.row_of_key_with_marks()
            {
                this.delete_rows(&path, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &CopyFiles, _, cx| {
            this.delete_key.arm();
            if let Some(path) = this.row_of_key_with_marks() {
                this.copy_rows(&path, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &PasteFiles, window, cx| {
            this.delete_key.arm();
            if let Some((path, folder)) = this.row_of_key() {
                this.paste(this.folder_of(&path, folder), window, cx);
            }
        }))
    }

    fn row_of_key(&mut self) -> Option<(PathBuf, bool)> {
        self.revealing = None;
        if self.creating.is_some() || self.menu.is_some() || self.picking.is_some() {
            return None;
        }
        let row = self.rows.iter().find(|row| row.selected && row.message.is_none())?;
        Some((row.path.clone(), row.kind.is_folder()))
    }

    /// The row for Delete and Copy: a selected row outside the marked ones looks like them, so it cannot be told which
    /// are meant.
    fn row_of_key_with_marks(&mut self) -> Option<PathBuf> {
        let (path, _) = self.row_of_key()?;
        (self.marked.is_empty() || self.marked.contains(&path)).then_some(path)
    }

    pub(super) fn rename_row(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        // However the bar ends, the next key acts on the row it was for.
        self.tree.select(path);
        self.marked.clear();
        self.changed(None, cx);
        self.start_rename(self.root.join(path), window, cx);
    }

    pub(super) fn copy_rows(&self, path: &Path, cx: &mut Context<Self>) {
        let all = self.covered(path).iter().map(|p| p.display().to_string()).collect::<Vec<_>>();
        super::create::copy(all.join("\n"), cx);
    }

    pub(super) fn folder_of(&self, path: &Path, folder: bool) -> PathBuf {
        let row = self.root.join(path);
        if folder { row } else { row.parent().unwrap_or(&self.root).to_path_buf() }
    }

    pub(super) fn delete_rows(&mut self, path: &Path, cx: &mut Context<Self>) {
        for path in self.covered(path) {
            self.trash(path, cx);
        }
        self.marked.clear();
    }

    /// Moves `path` to the desktop's trash; a failure is told in a notice. The tree follows the disk, so the row stays
    /// until the next listing: a repeated key must not move it again.
    fn trash(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.is_trashing(&path) {
            return;
        }
        self.trashing.insert(path.clone(), false);
        let task = cx.background_spawn({
            let path = path.clone();
            async move { ops::to_trash(&path) }
        });
        // The failure is told also when the tree is gone by then.
        let ports = self.ports.clone();
        cx.spawn(async move |this, cx| {
            let moved = task.await;
            let _ = this.update(cx, |this, _| match moved {
                Ok(()) => _ = this.trashing.insert(path.clone(), true),
                Err(_) => _ = this.trashing.remove(&path),
            });
            if let Err(refused) = moved {
                cx.update(|cx| post_refused(&ports, format!("Cannot move {} to the trash", path.display()), refused, cx));
            }
        })
        .detach();
    }

    /// Delete took `path` or a folder above it.
    pub(super) fn is_trashing(&self, path: &Path) -> bool {
        path.ancestors().any(|moving| self.trashing.contains_key(moving))
    }

    /// `dir` was listed again: what was moved out of it is no longer waited for.
    pub(super) fn trash_listed(&mut self, dir: &Path) {
        self.trashing.retain(|path, moved| !*moved || path.parent() != Some(dir));
    }
}

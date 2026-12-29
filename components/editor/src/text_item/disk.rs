//! A tab and its file on disk: the look at the path and what the tab takes over from it.

use editor::disk;
use editor::file;
use editor::reload::{self, Found, Moves};
use gpui_kit::component::input::EditorState;
use gpui_kit::*;

use super::place::Change;
use super::{Content, TextView};
use crate::follow;
use crate::hold;
use crate::large_item::LargeView;

impl TextView {
    /// Reads what is at the path off the UI thread and follows it: a tab with no edits shows the new text, one with
    /// edits keeps them, a file that is not there marks the tab.
    pub(super) fn look_at_disk(&mut self, cx: &mut Context<Self>) {
        match self.content {
            Content::Loading => return,
            Content::Large(_) => return self.look_at_large(cx),
            Content::Text => {}
        }
        // A save in flight changes what the tab holds; it looks again when it ends.
        if self.looking || self.saving.is_some() {
            self.look_again = true;
            return;
        }
        self.looking = true;
        self.look_again = false;
        let (path, seen, shown) = (self.path.clone(), self.seen.clone(), self.saved.clone());
        let wanted = self.wanted_by_compare(&path, cx);
        let (disk_read, patching) = (hold::gate(hold::Step::DiskRead, cx), hold::gate(hold::Step::Patch, cx));
        let gate = hold::gate(hold::Step::Look, cx);
        cx.spawn(async move |this, cx| {
            let (target, held) = (path.clone(), seen.clone());
            let (found, folder, change, compared) = cx
                .background_spawn(async move {
                    let found = reload::look(&target, &held);
                    let folder = follow::nearest_folder(&target);
                    let change = match &found {
                        Found::Read { text, seen, .. } if seen.hash != held.hash => {
                            Some((reload::moves(&shown, text), disk::writable(&target), file::wraps(text)))
                        }
                        _ => None,
                    };
                    let compared = match wanted {
                        Some(wanted) => wanted.read(&target, disk_read, patching).await,
                        None => None,
                    };
                    gate.await;
                    (found, folder, change, compared)
                })
                .await;
            cx.update(|cx| {
                let Ok((reload, window)) = this.update(cx, |this, cx| {
                    this.looking = false;
                    // A save or a rename meanwhile makes the answer old.
                    if this.saving.is_some() || this.path != path || this.seen != seen {
                        this.look_again = true;
                        return (None, this.window);
                    }
                    if let Some(folder) = folder {
                        this.watches.watch(cx.entity_id(), &folder, this.look.clone(), cx);
                    }
                    let reload = this.follow(found, change, cx);
                    this.follow_compare(compared, cx);
                    (reload, this.window)
                }) else {
                    return;
                };
                if let (Some((editor, moves, text)), Some(window)) = (reload, window) {
                    let _ = window.update(cx, |_, window, cx| {
                        let _ = this
                            .update(cx, |this, cx| this.replace_span(&editor, &moves, &text, Change::Disk, window, cx));
                    });
                }
                let _ = this.update(cx, |this, cx| {
                    if this.look_again && this.saving.is_none() {
                        this.look_at_disk(cx);
                    }
                });
            });
        })
        .detach();
    }

    /// A large file is not read here: its folder is watched anew and the tab's thread looks.
    fn look_at_large(&mut self, cx: &mut Context<Self>) {
        let path = self.path.clone();
        cx.spawn(async move |this, cx| {
            let target = path.clone();
            let folder = cx.background_spawn(async move { follow::nearest_folder(&target) }).await;
            let _ = this.update(cx, |this, cx| {
                // A rename meanwhile has asked for its own look.
                if this.path != path {
                    return;
                }
                if let Some(folder) = folder {
                    this.watches.watch(cx.entity_id(), &folder, this.look.clone(), cx);
                }
                if let Content::Large(large) = &this.content {
                    large.view.read(cx).look();
                }
            });
        })
        .detach();
    }

    /// The deleted mark and the notice go by what the view's thread found and copied.
    pub(super) fn follow_large(&mut self, view: Entity<LargeView>, cx: &mut Context<Self>) {
        let (gone, len, cut) = (view.read(cx).gone(), view.read(cx).len(), view.read(cx).copy_cut());
        let Content::Large(large) = &mut self.content else { return };
        if (gone, len, cut) != (self.gone, large.bytes, large.copy_cut) {
            (self.gone, large.bytes, large.copy_cut) = (gone, len, cut);
            cx.notify();
        }
    }

    /// Takes over what was found at the path. Returns the change to make to the editor's text, if any.
    fn follow(
        &mut self,
        found: Found,
        change: Option<(Option<Moves>, bool, bool)>,
        cx: &mut Context<Self>,
    ) -> Option<(Entity<EditorState>, Moves, String)> {
        // Says nothing about whether the text is back: a deleted file's mark stays.
        if found == Found::Unreadable {
            return None;
        }
        let gone = found == Found::Gone;
        if self.gone != gone {
            self.gone = gone;
            self.save_what_is_left(cx);
            cx.notify();
        }
        if gone {
            return None;
        }
        let Some((moves, writable, wrap)) = change else {
            if let Found::Read { seen, .. } = found {
                self.seen = seen;
            }
            // Every change keeps `dirty`: without it the editor shows `saved`, which the disk holds.
            if self.save_failed && !self.dirty {
                self.mark_saved(cx);
            }
            return None;
        };
        let Found::Read { text, format, seen } = found else { return None };
        if self.undrawn.as_ref().is_some_and(|edits| *edits != text) {
            return None;
        }
        // An unfinished composition sends no change, so `dirty` does not know of it.
        let held = self.editor.as_ref().filter(|editor| self.is_unsaved() || editor.read(cx).is_composing());
        if held.is_some_and(|editor| *editor.read(cx).text() != *text.as_str()) {
            return None;
        }
        let shows_it = held.is_some();
        self.seen = seen;
        if self.format != format {
            self.blame.text_changed();
        }
        self.format = format;
        self.writable = writable;
        self.wrap = wrap;
        self.saved = text.clone().into();
        self.mark_saved(cx);
        // An editor that already shows the disk's text keeps its history as it is.
        if shows_it {
            return None;
        }
        Some((self.editor.clone()?, moves?, text))
    }

    /// The disk holds the text of the tab.
    pub(super) fn mark_saved(&mut self, cx: &mut Context<Self>) {
        self.dirty = false;
        self.comparing = None;
        self.save_failed = false;
        self.undrawn = None;
        self.keep_later(cx);
        self.withdraw_toasts(cx);
        self.end_compare(cx);
        cx.notify();
    }
}

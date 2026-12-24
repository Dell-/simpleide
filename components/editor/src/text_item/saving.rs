//! Saving a text tab: one write at a time, what a save asked for meanwhile gets, and the toasts about it.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use contract::{FileRequest, NoticeAction, NoticeRun, Opening, Saved, Tone};
use editor::disk::{self, Seen};
use editor::file;
use editor::reload::{self, Place};
use editor::save::{self, Base, SaveError, SaveMode, SaveReason};
use editor::text;
use gpui_kit::base::async_util::{Sender, unbounded};
use gpui_kit::*;

use super::{Content, TextView};
use super::unsaved::differs;
use crate::hold;

/// Who wants the save.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum By {
    User,
    /// Nobody asked for it: a file that is gone is not written again.
    Itself,
}

pub(super) struct Saving {
    pub(super) written: SharedString,
    /// The number of the text written, as `Keeping` counts them.
    text: u64,
    /// The editor has another text by now. Its undo may have made it the one saved before, which the disk is losing.
    pub(super) outrun: bool,
    by: By,
    /// Half a character was being composed: the text written has it, and one given up sends no change.
    composing: bool,
    /// Set once the user has left the edits behind: the file then stays as it is.
    given_up: Arc<AtomicBool>,
    waiting: Vec<Sender<Saved>>,
    /// Asked for during the write and not answered by it: saved again after it.
    next: Option<Next>,
    /// The write is Compare's Overwrite.
    over_shown: bool,
    /// Compare's Overwrite was clicked during the write.
    pub(super) then_overwrite_shown: bool,
}

struct Next {
    mode: SaveMode,
    by: By,
    waiting: Vec<Sender<Saved>>,
}

enum Written {
    /// It already holds the text.
    Nothing,
    Inexact,
    /// Another program deleted or moved the file, and no user asked to write it again.
    Deleted,
    /// The version written, and whether the user can write it.
    File(Seen, bool),
}

impl TextView {
    /// Writes the text through `save::save` on the background executor (AR-22). Done without a write only while the
    /// file is at its path: a file that is gone is written again, also from a tab with no edits.
    pub(super) fn save(&mut self, mode: SaveMode, cx: &mut Context<Self>) -> Task<Saved> {
        self.answered_save(mode, By::User, cx)
    }

    /// The save nobody asked for.
    pub(super) fn save_by_itself(&mut self, cx: &mut Context<Self>) -> Task<Saved> {
        self.answered_save(SaveMode::Checked, By::Itself, cx)
    }

    fn answered_save(&mut self, mode: SaveMode, by: By, cx: &mut Context<Self>) -> Task<Saved> {
        let (done, answer) = unbounded();
        self.request_save(mode, by, None, vec![done], cx);
        cx.background_spawn(async move { answer.recv().await.unwrap_or(Saved::Refused) })
    }

    /// Has `asking` answered with the outcome of the write that covers what they ask for. `shown` is the version a
    /// checked save may replace instead of the one the tab holds.
    pub(super) fn request_save(
        &mut self,
        mode: SaveMode,
        by: By,
        shown: Option<Seen>,
        asking: Vec<Sender<Saved>>,
        cx: &mut Context<Self>,
    ) {
        // No text in the tab: a write would empty the file. The dropped `asking` answers `Refused`.
        if !matches!(self.content, Content::Text) {
            return;
        }
        if let Some(saving) = &mut self.saving {
            // Text typed since the write began is not in it: a close that goes on its answer would drop that text.
            let covered = mode == SaveMode::Checked
                && saving.next.is_none()
                && !saving.given_up.load(Ordering::SeqCst)
                && (by == By::Itself || saving.by == By::User)
                && !self.editor.as_ref().is_some_and(|editor| differs(editor.read(cx).text(), &saving.written));
            if covered {
                saving.waiting.extend(asking);
            } else {
                let next = saving.next.get_or_insert(Next { mode, by, waiting: Vec::new() });
                if mode == SaveMode::Overwrite {
                    next.mode = mode;
                }
                if by == By::User {
                    next.by = by;
                }
                next.waiting.extend(asking);
            }
            return;
        }
        // An unchanged file would be replaced for nothing.
        let unchanged = mode == SaveMode::Checked && !self.is_unsaved() && !self.gone;
        // A tab never drawn has no editor yet and no edits.
        let written = match &self.editor {
            Some(editor) => editor.read(cx).value(),
            None => self.undrawn.as_ref().unwrap_or(&self.saved).clone(),
        };
        let (path, format) = (self.path.clone(), self.format);
        let over_shown = shown.is_some();
        let seen = shown.unwrap_or_else(|| self.seen.clone());
        let to_write = written.clone();
        let text = self.keeping.text();
        let given_up = Arc::new(AtomicBool::new(false));
        self.saving = Some(Saving {
            written,
            text,
            outrun: false,
            by,
            composing: self.is_composing(cx),
            given_up: given_up.clone(),
            waiting: asking,
            next: None,
            over_shown,
            then_overwrite_shown: false,
        });
        let gate = hold::gate(hold::Step::Write, cx);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let base = match reload::place(&path) {
                        Place::File(_) if unchanged => return Ok(Written::Nothing),
                        // Writing it would put U+FFFD in place of the bytes that were not read.
                        _ if !format.exact => return Ok(Written::Inexact),
                        Place::Gone if by == By::Itself => return Ok(Written::Deleted),
                        Place::Gone => Base::Gone,
                        Place::File(_) | Place::Unknown => Base::Seen(seen),
                    };
                    gate.await;
                    match save::save_unless(&given_up, &path, &file::encode(&to_write, &format), base, mode) {
                        Ok(seen) => Ok(Written::File(seen, disk::writable(&path))),
                        // It went between the look and the write.
                        Err(_) if by == By::Itself && matches!(reload::place(&path), Place::Gone) => {
                            Ok(Written::Deleted)
                        }
                        Err(error) => {
                            // A file that may be written, or is not there, is not what refused.
                            let by_folder = error.reason == SaveReason::PermissionDenied
                                && (disk::writable(&error.path) || !error.path.exists());
                            // Nothing below a closed folder can be looked at, only the folder itself.
                            let closed = error.path.ancestors().skip(1).find(|folder| folder.exists());
                            let closed = closed.filter(|_| by_folder).map(Path::to_path_buf);
                            Err((error, closed))
                        }
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| this.save_ended(mode, result, cx));
        })
        .detach();
    }

    /// The user leaves the edits behind: a save nobody asked for must not bring them to the disk any more. One the user
    /// asked for goes on.
    pub(super) fn give_up_save(&mut self) {
        if let Some(saving) = self.saving.as_mut().filter(|saving| saving.by == By::Itself) {
            saving.given_up.store(true, Ordering::SeqCst);
            // Dropped, they answer `Refused`.
            saving.next = None;
        }
    }

    /// A refused permission that is a folder's comes with that folder: the file's, or one further up.
    fn save_ended(
        &mut self,
        mode: SaveMode,
        result: Result<Written, (SaveError, Option<PathBuf>)>,
        cx: &mut Context<Self>,
    ) {
        let Some(saving) = self.saving.take() else { return };
        let Saving { written, text, composing, waiting, next, over_shown, then_overwrite_shown, .. } = saving;
        let deleted = matches!(result, Ok(Written::Deleted));
        let given_up = matches!(&result, Err((error, _)) if error.reason == SaveReason::GivenUp);
        let saved = match result {
            Ok(Written::Nothing) => Saved::Done,
            Ok(Written::Deleted) => {
                self.gone = true;
                // It may be back by now, or the tab be about to hear its new name.
                self.look_again = true;
                self.keep_later(cx);
                cx.notify();
                Saved::Refused
            }
            Ok(Written::Inexact) => {
                self.save_failed = true;
                self.keep_later(cx);
                cx.notify();
                let toast = text::cannot_save(&self.path.display().to_string(), "it was not read exactly");
                self.refuse(toast, cx)
            }
            Ok(Written::File(seen, writable)) => {
                self.seen = seen;
                self.saved = written;
                self.gone = false;
                self.writable = writable;
                self.save_failed = false;
                // The first draw takes what is saved.
                self.undrawn = None;
                // A long text is not compared for nothing: until the answer the tab would count as edited and be saved again.
                let same = self.keeping.text() == text && !composing && !self.is_composing(cx);
                if same {
                    (self.dirty, self.comparing) = (false, None);
                }
                self.keep_anew(cx);
                if !same {
                    self.compare(cx);
                }
                self.withdraw_toasts(cx);
                self.end_compare(cx);
                cx.notify();
                Saved::Done
            }
            // The user's own wish: nothing failed.
            Err(_) if given_up => Saved::Refused,
            Err((error, closed)) => {
                self.save_failed = true;
                self.keep_later(cx);
                cx.notify();
                // The click on Overwrite closed the toast: its failure asks again.
                let is_folder = error.reason == SaveReason::Other(ErrorKind::IsADirectory);
                if error.reason == SaveReason::ChangedOnDisk || (mode == SaveMode::Overwrite && !is_folder) {
                    self.ask_overwrite(over_shown, cx);
                }
                // An open compare view has to show what refused the save, also where no watch reports it. An edit
                // undone meanwhile leaves the mark to the look, as in `compare`.
                self.look_again |= self.compare.is_some() || !self.dirty;
                if error.reason != SaveReason::ChangedOnDisk {
                    let path = self.path.display().to_string();
                    let folder = closed.as_deref().or(error.path.parent()).unwrap_or(&error.path).display().to_string();
                    let toast = text::save_failed(&path, &error.reason, &folder, closed.is_some());
                    self.refuse(toast, cx);
                }
                Saved::Refused
            }
        };
        answer(waiting, saved);
        if let Some(Next { mode, by, waiting }) = next {
            // A checked save would be refused again for the same reason; a deleted file is written when the user asks.
            if mode == SaveMode::Overwrite || saved == Saved::Done || given_up || (deleted && by == By::User) {
                self.request_save(mode, by, None, waiting, cx);
            } else {
                answer(waiting, saved);
            }
        }
        if then_overwrite_shown {
            self.overwrite_shown(cx);
        }
        if self.look_again {
            self.look_at_disk(cx);
        }
        self.save_what_is_left(cx);
    }

    fn refuse(&mut self, toast: text::Toast, cx: &mut Context<Self>) -> Saved {
        self.failures.push(self.ports.notices.post(crate::error_notice(toast), cx));
        Saved::Refused
    }

    /// Asks what to do with the changed file; the frame shows one toast for the same text.
    /// Over an open Compare the toast has no buttons: the view's own answer it, for the version it shows.
    pub(super) fn ask_overwrite(&mut self, over_shown: bool, cx: &mut Context<Self>) {
        let path = self.path.display().to_string();
        if self.shown().is_some() {
            let toast = if over_shown { text::changed_again(&path) } else { text::changed_under_compare(&path) };
            let mut notice = crate::error_notice(toast);
            notice.tone = Tone::Warning;
            self.withdraw_question(cx);
            self.conflict = Some(self.ports.notices.post(notice, cx));
            return;
        }
        let (view, open) = (cx.weak_entity(), self.ports.open_file.clone());
        let compare = NoticeRun::new(move |cx| {
            let Ok(path) = view.update(cx, |view, cx| {
                view.open_compare(cx);
                view.path.clone()
            }) else {
                return;
            };
            // The toast may be a background tab's: the request activates it.
            open(FileRequest { path, at: None, opening: Opening::Keep }, cx);
        });
        let view = cx.weak_entity();
        let overwrite = NoticeRun::new(move |cx| {
            let _ = view.update(cx, |view, cx| view.save(SaveMode::Overwrite, cx).detach());
        });
        let mut notice = crate::error_notice(text::changed_on_disk(&path));
        notice.tone = Tone::Warning;
        notice.actions = vec![
            NoticeAction { label: text::COMPARE.into(), primary: false, run: compare },
            NoticeAction { label: text::OVERWRITE.into(), primary: true, run: overwrite },
        ];
        self.conflict = Some(self.ports.notices.post(notice, cx));
    }

    pub(super) fn withdraw_question(&mut self, cx: &mut App) {
        if let Some(key) = self.conflict.take() {
            self.ports.notices.dismiss(key, cx);
        }
    }

    /// The disk holds the text: the question and the failures about it are answered.
    pub(super) fn withdraw_toasts(&mut self, cx: &mut App) {
        self.withdraw_question(cx);
        for key in self.failures.drain(..) {
            self.ports.notices.dismiss(key, cx);
        }
    }
}

fn answer(asking: Vec<Sender<Saved>>, saved: Saved) {
    for one in asking {
        // Nobody waits for a save nobody asked the outcome of.
        let _ = one.try_send(saved);
    }
}

//! Edits that no save has written: kept beside the user's files while the user types, brought back by the next tab of the
//! file; and the save that comes by itself once the hands rest.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use editor::disk::{self, Seen};
use editor::file;
use editor::kept::{Edits, Found, Keeper};
use editor::reload;
use gpui_kit::component::input::Rope;
use gpui_kit::*;

use super::place::Change;
use super::{Content, TextView};

/// How much typing a crash can lose, and how long the hands rest before the save (VS Code: 1,000 ms).
const REST: Duration = Duration::from_secs(1);
/// A long text is kept less often: at most a tenth of the time goes to it. Not a short one: a busy disk takes most of a
/// second for any write, and its edits would then be kept every ten seconds.
const REST_FOR_WRITE: u32 = 10;
const LONG_TEXT: usize = 1 << 20;
/// A close waits no longer for a disk that hangs; it asks then.
const CLOSE_LIMIT: Duration = Duration::from_secs(2);
/// The window a restart replaces has the edits until it is gone, a moment after this one is up.
const HANDED_OVER_WITHIN: Duration = Duration::from_secs(10);
const LOOK_AGAIN: Duration = Duration::from_millis(200);

/// Where a window keeps the edits.
#[derive(Default)]
pub(crate) struct Home {
    /// The app's folder; none: nothing is kept, and every close asks.
    dir: RefCell<Option<PathBuf>>,
}

impl Home {
    pub(crate) fn set(&self, dir: Option<PathBuf>) {
        *self.dir.borrow_mut() = dir;
    }

    pub(crate) fn dir(&self) -> Option<PathBuf> {
        self.dir.borrow().clone()
    }
}

/// The keeper with the number of the last order it took: a slow write must not come after the order that followed it.
pub(crate) struct Desk {
    keeper: Keeper,
    order: u64,
}

pub(crate) type SharedDesk = Arc<Mutex<Desk>>;

enum Order {
    Keep { path: PathBuf, base: u64, text: Rope },
    Forget,
}

impl Order {
    /// Blocks. An order older than the last one taken does nothing.
    fn run(self, number: u64, desk: &SharedDesk) -> std::io::Result<()> {
        let mut desk = desk.lock().unwrap_or_else(PoisonError::into_inner);
        if number <= desk.order {
            return Ok(());
        }
        desk.order = number;
        match self {
            Order::Keep { path, base, text } => desk.keeper.keep(&disk::identity(&path), base, text.chunks()),
            Order::Forget => desk.keeper.forget(),
        }
    }
}

/// What the background read of a file found kept of it.
pub(crate) struct KeptEdits {
    desk: SharedDesk,
    of: PathBuf,
    edits: Option<Edits>,
    elsewhere: bool,
}

/// Blocks.
pub(crate) fn find(home: &Path, identity: &Path) -> KeptEdits {
    let mut keeper = Keeper::new(home.join("unsaved"));
    let (edits, elsewhere) = match keeper.find(identity) {
        Found::Edits(edits) => (Some(edits), false),
        Found::Elsewhere => (None, true),
        Found::Nothing => (None, false),
    };
    let desk = Arc::new(Mutex::new(Desk { keeper, order: 0 }));
    KeptEdits { desk, of: identity.to_path_buf(), edits, elsewhere }
}

pub(super) struct Keeping {
    home: Rc<Home>,
    desk: Option<SharedDesk>,
    /// The number of the last order given.
    order: u64,
    /// Counts the texts the editor had.
    text: u64,
    /// The text that is kept.
    kept: Option<u64>,
    /// Something may be kept.
    holds: bool,
    /// The user gave the edits up: they are not kept again until the next one.
    given_up: bool,
    wrote_in: Duration,
    warned: bool,
    next: Option<Task<()>>,
    save: Option<Task<()>>,
    handed_over: Option<Task<()>>,
}

impl Keeping {
    pub(super) fn new(home: Rc<Home>) -> Self {
        Self {
            home,
            desk: None,
            order: 0,
            text: 0,
            kept: None,
            holds: false,
            given_up: false,
            wrote_in: Duration::ZERO,
            warned: false,
            next: None,
            save: None,
            handed_over: None,
        }
    }

    /// The number of the text the editor has.
    pub(super) fn text(&self) -> u64 {
        self.text
    }

    fn order(&mut self) -> u64 {
        self.order += 1;
        self.order
    }
}

impl TextView {
    /// The file was read: its kept edits are the tab's text again.
    pub(super) fn bring_back(&mut self, found: Option<KeptEdits>, cx: &mut Context<Self>) {
        let Some(KeptEdits { desk, of, edits, elsewhere }) = found else { return };
        self.keeping.desk = Some(desk);
        if let Some(edits) = edits {
            self.take_edits(edits, cx);
        }
        if elsewhere {
            self.wait_for_edits(of, cx);
        }
    }

    fn take_edits(&mut self, Edits { text, base }: Edits, cx: &mut Context<Self>) {
        self.keeping.holds = true;
        if text == self.saved.as_ref() {
            return self.keep_later(cx);
        }
        // Another version than the edited one is on the disk: a save has to ask, as for a change seen while editing.
        if base != self.seen.hash {
            self.seen = Seen::not_read();
        }
        self.wrap |= file::wraps(&text);
        self.dirty = true;
        self.keeping.kept = Some(self.keeping.text);
        self.save_later(cx);
        cx.notify();
        let (Some(editor), Some(window)) = (self.editor.clone(), self.window) else {
            self.undrawn = Some(text.into());
            return;
        };
        let Some(moves) = reload::moves(&self.saved, &text) else { return };
        // Deferred: the window may be the one being updated.
        cx.spawn(async move |this, cx| {
            let _ = window.update(cx, |_, window, cx| {
                this.update(cx, |this, cx| this.replace_span(&editor, &moves, &text, Change::Disk, window, cx))
            });
        })
        .detach();
    }

    /// A window that is about to close still has edits of the file.
    fn wait_for_edits(&mut self, identity: PathBuf, cx: &mut Context<Self>) {
        let Some(home) = self.keeping.home.dir() else { return };
        let until = cx.background_executor().now() + HANDED_OVER_WITHIN;
        self.keeping.handed_over = Some(cx.spawn(async move |this, cx| {
            while cx.background_executor().now() < until {
                cx.background_executor().timer(LOOK_AGAIN).await;
                let (home, identity) = (home.clone(), identity.clone());
                let found = cx.background_spawn(async move { find(&home, &identity) }).await;
                if found.elsewhere {
                    continue;
                }
                let _ = this.update(cx, |this, cx| {
                    // Edits made here meanwhile are not replaced; the others stay kept.
                    if this.is_unsaved() || this.saving.is_some() {
                        return;
                    }
                    this.keeping.desk = Some(found.desk);
                    (this.keeping.order, this.keeping.holds) = (0, false);
                    if let Some(edits) = found.edits {
                        this.take_edits(edits, cx);
                    }
                });
                return;
            }
        }));
    }

    /// The editor has another text; `compare` then tells whether it is unsaved.
    pub(super) fn edited(&mut self, cx: &mut Context<Self>) {
        self.keeping.text += 1;
        self.keeping.given_up = false;
        self.save_later(cx);
    }

    /// The tab has another path or version of the file: what is kept, or being written, names the old one.
    pub(super) fn keep_anew(&mut self, cx: &mut Context<Self>) {
        self.keeping.text += 1;
        self.keep_later(cx);
    }

    /// Has what is kept follow what is unsaved.
    pub(super) fn keep_later(&mut self, cx: &mut Context<Self>) {
        if !self.is_unsaved() {
            self.keeping.next = None;
            return self.forget_kept(cx);
        }
        let long = self.edits(cx).len() > LONG_TEXT;
        let keeping = &mut self.keeping;
        if keeping.desk.is_none() || keeping.given_up || keeping.next.is_some() || keeping.kept == Some(keeping.text) {
            return;
        }
        let rest = if long { REST.max(keeping.wrote_in * REST_FOR_WRITE) } else { REST };
        keeping.next = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(rest).await;
            let Ok(keep) = this.update(cx, |this, cx| this.keep_now(cx)) else { return };
            keep.await;
            let _ = this.update(cx, |this, cx| {
                this.keeping.next = None;
                // A disk that refused is asked again with the next edit.
                if this.keeping.kept.is_some() {
                    this.keep_later(cx);
                }
            });
        }));
    }

    fn keep_order(&self, cx: &App) -> Order {
        Order::Keep { path: self.path.clone(), base: self.seen.hash, text: self.edits(cx) }
    }

    fn keep_now(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let Some(desk) = self.keeping.desk.clone() else { return Task::ready(()) };
        let order = self.keep_order(cx);
        let (number, text) = (self.keeping.order(), self.keeping.text);
        self.keeping.holds = true;
        let write = cx.background_spawn(async move {
            let started = Instant::now();
            (order.run(number, &desk), started.elapsed())
        });
        cx.spawn(async move |this, cx| {
            let (done, took) = write.await;
            let _ = this.update(cx, |this, _| {
                if number != this.keeping.order {
                    return;
                }
                this.keeping.wrote_in = took;
                match done {
                    Ok(()) => (this.keeping.kept, this.keeping.warned) = (Some(text), false),
                    Err(error) => {
                        this.keeping.kept = None;
                        if !std::mem::replace(&mut this.keeping.warned, true) {
                            log::warn!("cannot keep the unsaved edits of {}: {error}", this.path.display());
                        }
                    }
                }
            });
        })
    }

    /// Edits that no key follows and that can save themselves now: the file is back, or a save ended with older text.
    pub(super) fn save_what_is_left(&mut self, cx: &mut Context<Self>) {
        if self.keeping.save.is_none() && self.saving.is_none() && self.saves_itself() {
            self.save_later(cx);
        }
    }

    fn save_later(&mut self, cx: &mut Context<Self>) {
        self.keeping.save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REST).await;
            let _ = this.update(cx, |this, cx| {
                this.keeping.save = None;
                if !this.saves_itself() {
                    return;
                }
                // Half a composed character is no text yet, and one given up sends no change.
                if this.is_composing(cx) {
                    return this.save_later(cx);
                }
                this.save_by_itself(cx).detach();
            });
        }));
    }

    /// The text is unsaved and gets to the disk without the user. Not after a refused save, which has told them why and
    /// waits for Ctrl+S, not for a deleted file, and not beside Compare, which asks what to do with the text. A window
    /// without the app's folder has only Ctrl+S.
    pub(super) fn saves_itself(&self) -> bool {
        let text = matches!(self.content, Content::Text) && self.shown().is_none();
        let wanted = (self.dirty || self.outruns_save()) && !self.save_failed && !self.gone && !self.keeping.given_up;
        text && wanted && self.keeping.home.dir().is_some()
    }

    /// The window goes: saves what saves itself and keeps the text in case that is refused or takes too long.
    pub(super) fn save_or_keep(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let keep = self.keep_for_close(cx);
        if !self.saves_itself() {
            return keep;
        }
        let save = self.save_by_itself(cx);
        let save = within(
            CLOSE_LIMIT,
            async move {
                let _ = save.await;
            },
            cx,
        );
        cx.spawn(async move |_, _| {
            keep.await;
            save.await;
        })
    }

    /// Keeps the text as it is now; `is_kept` then tells whether that worked in time.
    pub(super) fn keep_for_close(&mut self, cx: &mut Context<Self>) -> Task<()> {
        if self.is_kept() || self.gone || !self.is_unsaved() {
            return Task::ready(());
        }
        let keep = self.keep_now(cx);
        within(CLOSE_LIMIT, keep, cx)
    }

    /// The next tab of the file brings the text back. Not for a deleted file: its tab does not come back by itself.
    pub(super) fn is_kept(&self) -> bool {
        self.keeping.kept == Some(self.keeping.text) && !self.gone && !self.keeping.given_up
    }

    /// The user closes without saving.
    pub(super) fn give_up(&mut self, cx: &mut Context<Self>) {
        self.keeping.given_up = true;
        self.keeping.next = None;
        self.give_up_save();
        self.forget_kept(cx);
    }

    fn forget_kept(&mut self, cx: &mut Context<Self>) {
        self.keeping.kept = None;
        let Some(desk) = self.keeping.desk.clone().filter(|_| std::mem::take(&mut self.keeping.holds)) else { return };
        let number = self.keeping.order();
        let path = self.path.clone();
        // Detached: the tab may be closing.
        cx.background_spawn(async move {
            if let Err(error) = Order::Forget.run(number, &desk) {
                log::warn!("cannot delete the kept edits of {}: {error}", path.display());
            }
        })
        .detach();
    }

    /// The window goes at once: what was typed since the last write, for `keep_all`.
    pub(crate) fn keep_at_the_end(&mut self, cx: &App) -> Option<impl FnOnce() + Send + 'static + use<>> {
        if !self.is_unsaved() || self.keeping.given_up || self.keeping.kept == Some(self.keeping.text) {
            return None;
        }
        let (desk, order) = (self.keeping.desk.clone()?, self.keep_order(cx));
        let number = self.keeping.order();
        Some(move || {
            if let Err(error) = order.run(number, &desk) {
                log::warn!("cannot keep unsaved edits: {error}");
            }
        })
    }
}

/// Answers when `done` does, and after `limit` at the latest.
fn within(limit: Duration, done: impl Future<Output = ()> + 'static, cx: &App) -> Task<()> {
    let limit = cx.background_executor().timer(limit);
    cx.spawn(async move |_| {
        let (mut done, mut limit) = (std::pin::pin!(done), std::pin::pin!(limit));
        std::future::poll_fn(|cx| match done.as_mut().poll(cx) {
            std::task::Poll::Pending => limit.as_mut().poll(cx),
            ready => ready,
        })
        .await;
    })
}

/// Runs the last writes off this thread and waits at most `limit` for them.
pub(crate) fn keep_all(writes: Vec<impl FnOnce() + Send + 'static>, limit: Duration) {
    if writes.is_empty() {
        return;
    }
    let (done, wait) = mpsc::channel();
    std::thread::spawn(move || {
        writes.into_iter().for_each(|write| write());
        let _ = done.send(());
    });
    // A disk that hangs does not hold the window.
    let _ = wait.recv_timeout(limit);
}

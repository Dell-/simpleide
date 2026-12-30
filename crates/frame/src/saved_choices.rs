//! What the program knows of the components file while it runs, for the page Components and the question it asks.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::task::{Poll, Waker};

use component_set::Choices;
use gpui_kit::*;
use workbench::components_file::FileError;

use crate::choices::{apply, read, switch};
use crate::registry::Launch;
use crate::work_area::{SAVING_LIMIT, within};

/// Why the last look at the file or the last switch is something to tell the user.
pub(crate) enum Trouble {
    NotSaved(FileError),
    /// There is no folder for the program's own files.
    NoFolder(String),
    NotRead(FileError),
    SetAside { kept: PathBuf },
}

/// What was last read of the file. It reads and writes one at a time, in the order asked.
pub(crate) struct SavedChoices {
    home: Result<PathBuf, String>,
    /// Why the folder that is there cannot be had; said at each showing.
    refused: Option<String>,
    pub(crate) choices: Choices,
    pub(crate) trouble: Option<Trouble>,
    /// The switches not yet written.
    pending: VecDeque<(&'static str, bool)>,
    last: Task<()>,
    /// Who waits for `pending` to be empty.
    waiting: Vec<Waker>,
}

struct Shared(Entity<SavedChoices>);

impl Global for Shared {}

impl SavedChoices {
    /// The one of this process, which starts with what the launch read.
    pub(crate) fn shared(cx: &mut App) -> Entity<SavedChoices> {
        if let Some(shared) = cx.try_global::<Shared>() {
            return shared.0.clone();
        }
        let launch = cx.global::<Launch>();
        let (home, choices) = (launch.app_home_or_why(), launch.choices().clone());
        let refused = home.as_ref().err().filter(|why| launch.refused_folder(why)).cloned();
        let saved =
            cx.new(|_| SavedChoices { home, refused, choices, trouble: None, pending: VecDeque::new(), last: Task::ready(()), waiting: Vec::new() });
        cx.set_global(Shared(saved.clone()));
        saved
    }

    /// Answers once no switch is left to write, or after `SAVING_LIMIT`. It only waits: the writes belong to the
    /// entity, so a caller that drops the wait loses none.
    pub(crate) fn written(cx: &mut App) -> Task<()> {
        let saved = Self::shared(cx);
        let written = cx.spawn(async move |cx| {
            std::future::poll_fn(|task| {
                saved.update(cx, |saved, _| {
                    if saved.pending.is_empty() {
                        return Poll::Ready(());
                    }
                    saved.waiting.push(task.waker().clone());
                    Poll::Pending
                })
            })
            .await
        });
        let written = within(SAVING_LIMIT, written, cx);
        cx.spawn(async move |_| _ = written.await)
    }

    pub(crate) fn read_again(&mut self, cx: &mut Context<Self>) {
        self.trouble = self.refused.clone().map(Trouble::NoFolder);
        if self.home.is_ok() {
            self.then(None, cx);
        }
        cx.notify();
    }

    /// The choices as they will be once the clicks not yet written are.
    pub(crate) fn asked(&self) -> Choices {
        let mut choices = self.choices.clone();
        apply(&mut choices, self.pending.iter().copied());
        choices
    }

    /// Why the file does not have what the user switched; `None`: it does.
    pub(crate) fn unwritten(&self) -> Option<String> {
        if !self.pending.is_empty() {
            return Some("a switch is still being saved".into());
        }
        match &self.trouble {
            Some(Trouble::NotSaved(error)) => Some(format!("cannot save {}: {}", error.path.display(), error.reason)),
            _ => None,
        }
    }

    /// The write asked next never ends, as on a hung disk.
    #[cfg(feature = "test-support")]
    pub(crate) fn hang(&mut self, cx: &mut Context<Self>) {
        self.last = cx.spawn(async |_, _| std::future::pending().await);
    }

    /// Saves the part's switch as on (`true`) or off.
    pub(crate) fn set(&mut self, id: &'static str, on: bool, cx: &mut Context<Self>) {
        self.trouble = None;
        match &self.home {
            Ok(_) => {
                self.pending.push_back((id, on));
                self.then(Some((id, on)), cx);
            }
            Err(reason) => self.trouble = Some(Trouble::NoFolder(reason.clone())),
        }
        cx.notify();
    }

    /// Writes `switched`, when there is one, and reads the file, after what was asked before.
    fn then(&mut self, switched: Option<(&'static str, bool)>, cx: &mut Context<Self>) {
        let Ok(home) = self.home.clone() else { return };
        let before = std::mem::replace(&mut self.last, Task::ready(()));
        self.last = cx.spawn(async move |this, cx| {
            before.await;
            let done = cx.background_spawn(async move {
                let written = switched.map(|switched| switch(&home, &[switched]));
                (written, read(&home))
            });
            let (written, found) = done.await;
            _ = this.update(cx, |this, cx| this.done(written, found, cx));
        });
    }

    fn done(
        &mut self,
        written: Option<Result<Option<PathBuf>, FileError>>,
        found: Result<Choices, FileError>,
        cx: &mut Context<Self>,
    ) {
        match written {
            Some(written) => {
                self.pending.pop_front();
                if self.pending.is_empty() {
                    self.waiting.drain(..).for_each(Waker::wake);
                }
                match written {
                    Ok(Some(kept)) => self.trouble = Some(Trouble::SetAside { kept }),
                    Ok(None) => {}
                    Err(error) => self.trouble = Some(Trouble::NotSaved(error)),
                }
            }
            // What a switch had to say stays.
            None => _ = self.trouble.take_if(|trouble| matches!(trouble, Trouble::NotRead(_))),
        }
        match found {
            Ok(choices) => self.choices = choices,
            // The rows keep what was last read: an unreadable file does not say that every part is on.
            Err(error) => {
                self.trouble.get_or_insert(Trouble::NotRead(error));
            }
        }
        cx.notify();
    }
}

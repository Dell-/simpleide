//! Whether the text of a tab is the saved one.

use gpui_kit::component::input::Rope;
use gpui_kit::*;

use super::TextView;
use crate::hold;

/// A longer text is compared off the keystroke: a keystroke has 2 ms for it, and 49 MiB took 6 ms.
const INLINE_COMPARE: usize = 8 << 20;

/// Whether `text` is not `saved`: unequal lengths answer at once and nothing is copied.
pub fn differs(text: &Rope, saved: &str) -> bool {
    if text.len() != saved.len() {
        return true;
    }
    let mut rest = saved.as_bytes();
    text.chunks().any(|chunk| match rest.strip_prefix(chunk.as_bytes()) {
        Some(left) => {
            rest = left;
            false
        }
        None => true,
    })
}

impl TextView {
    /// The text is not the one a save in flight writes.
    pub(super) fn outruns_save(&self) -> bool {
        self.saving.as_ref().is_some_and(|saving| saving.outrun)
    }

    pub(super) fn is_composing(&self, cx: &App) -> bool {
        self.editor.as_ref().is_some_and(|editor| editor.read(cx).is_composing())
    }

    /// Settles `dirty` for the editor's text. Until the answer of a compare in the background is there, the tab counts
    /// as edited: an edited text is never taken for the saved one.
    pub(super) fn compare(&mut self, cx: &mut Context<Self>) {
        self.comparing = None;
        if let (Some(saving), Some(editor)) = (&mut self.saving, &self.editor) {
            let text = editor.read(cx).text();
            // Of a long text only the length is asked: one save too many is better than a text lost.
            saving.outrun =
                text.len() != saving.written.len() || text.len() > INLINE_COMPARE || differs(text, &saving.written);
        }
        let Some(editor) = &self.editor else {
            self.dirty = self.undrawn.as_ref().is_some_and(|text| *text != self.saved);
            return self.keep_later(cx);
        };
        let text = editor.read(cx).text();
        if text.len() != self.saved.len() || text.len() <= INLINE_COMPARE {
            self.dirty = differs(text, &self.saved);
            // A refused save left the tab's mark: a look at the disk tells whether it holds the text that is back.
            if !self.dirty && self.save_failed {
                self.look_at_disk(cx);
            }
            return self.keep_later(cx);
        }
        let (text, saved) = (text.clone(), self.saved.clone());
        let gate = hold::gate(hold::Step::Compare, cx);
        self.dirty = true;
        self.keep_later(cx);
        self.comparing = Some(cx.spawn(async move |this, cx| {
            let dirty = cx
                .background_spawn(async move {
                    let dirty = differs(&text, &saved);
                    gate.await;
                    dirty
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.dirty = dirty;
                this.keep_later(cx);
                cx.notify();
                // A change on disk seen meanwhile was left alone as if the tab had edits.
                if !dirty {
                    this.look_at_disk(cx);
                }
            });
        }));
    }
}

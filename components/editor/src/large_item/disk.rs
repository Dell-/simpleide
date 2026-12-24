//! The large view and its file on disk: the look the tab's thread is asked for, and what the view does on its answer.

use std::fs::File;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use editor::large::{self, Anchor, Looked, Place, Refresh, Request, Source, open_file};
use gpui_kit::Context;

use super::LargeView;

/// Makes what the thread reads from the file it opened (`LargeSetup::wrap`).
pub(super) type Wrap = Arc<dyn Fn(File) -> Box<dyn Source + Send> + Send + Sync>;

pub(super) fn opening(path: PathBuf, wrap: Wrap) -> large::Open {
    Box::new(move || open_file(&path).map(|(file, stamp)| (wrap(file), stamp)))
}

impl LargeView {
    /// Asks the thread to open the file at the tab's path anew and take over what is there.
    pub(crate) fn look(&self) {
        let Some(thread) = &self.thread else { return };
        thread.request(Request::Look { open: opening(self.path.borrow().clone(), self.wrap.clone()) });
    }

    /// The file was not at its path at the last look: the rows shown are all there is.
    pub(crate) fn gone(&self) -> bool {
        self.gone
    }

    pub(crate) fn len(&self) -> u64 {
        self.len
    }

    /// A read that stops short may be a change not yet heard of: the look tells, before anything is said.
    pub(super) fn doubt(&mut self, kind: io::ErrorKind) {
        self.doubt = Some(kind);
        self.look();
    }

    pub(super) fn looked(&mut self, looked: Looked, cx: &mut Context<Self>) {
        let doubt = self.doubt.take();
        match looked {
            Looked::Same => {
                if let Some(kind) = doubt {
                    self.tell(kind, cx);
                }
            }
            Looked::Gone => {
                self.gone = true;
                self.drop_old_marks();
                (self.at, self.move_by, self.reveal) = (Anchor::Row(self.top), 0, None);
                cx.notify();
            }
            Looked::Changed { refresh, len } => {
                self.find_in_changed(refresh, cx);
                (self.gone, self.scan_failed, self.told) = (false, false, false);
                self.len = len;
                self.gutter_digits = large::gutter_digits(len);
                if refresh != Refresh::Kept {
                    (self.lines, self.cut_lines) = (None, false);
                }
                if refresh == Refresh::Rebuilt {
                    self.select.forget();
                    // A row start of the old version may lie inside a line of the new one.
                    if let Anchor::Row(Place { byte, .. }) | Anchor::Byte(byte) = self.at {
                        self.at = Anchor::Byte(byte.min(len));
                    }
                }
                self.request_rows();
                self.request_reveal();
                cx.notify();
            }
        }
    }
}

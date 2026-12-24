//! A click on the name of a file opens the file in the window. The pointer looks for a name where it stands;
//! only a name that has a file behind it takes the press from the program and from the selection.

use std::path::PathBuf;
use std::time::Duration;

use contract::{FileRequest, OpenFile, Opening, TextPosition};
use futures::future::{Either, select};
use gpui_kit::*;
use terminal::FileName;

#[cfg(feature = "test-support")]
use super::LINE_HEIGHT;
use super::TerminalView;

/// Where the files of a terminal open, and the folder of its window.
pub(crate) struct Files {
    pub open: OpenFile,
    pub folder: PathBuf,
}

/// The least time from one question to the disk to the next: of the names a moving pointer passes, few are asked for.
const STEP: Duration = Duration::from_millis(60);
/// A disk that has not answered for this long is not waited for: the next name may be asked.
const PATIENCE: Duration = Duration::from_secs(3);

/// The name under the pointer.
pub(super) struct Pointed {
    cell: (usize, usize),
    name: FileName,
    /// None while the disk is asked and when there is no such file.
    file: Option<PathBuf>,
}

/// A press on a file's name: a release in the same cell opens the file, a drag gives the press on.
pub(super) struct Held {
    press: MouseDownEvent,
    cell: (usize, usize),
    request: FileRequest,
}

impl TerminalView {
    #[cfg(feature = "test-support")]
    pub fn points_at_file(&self) -> bool {
        self.points_at_a_file()
    }

    /// The middle of a cell in the window.
    #[cfg(feature = "test-support")]
    pub fn middle_of(&self, row: usize, col: usize) -> Point<Pixels> {
        let grid = self.grid.get();
        let middle = |cell: usize| cell as f32 + 0.5;
        grid.origin + point(grid.cell_width * middle(col), px(LINE_HEIGHT) * middle(row))
    }

    pub(super) fn points_at_a_file(&self) -> bool {
        self.pointed.as_ref().is_some_and(|pointed| pointed.file.is_some())
    }

    /// The pointer stands on a cell. Every other cell asks the disk again: the program may have changed its folder.
    pub(super) fn point_at(&mut self, cell: (usize, usize), cx: &mut Context<Self>) {
        let name = self.session.file_name_at(cell.0, cell.1);
        let before = self.pointed.take();
        let had_file = before.as_ref().is_some_and(|before| before.file.is_some());
        let same = before.filter(|before| Some(&before.name) == name.as_ref());
        let asked = same.as_ref().is_some_and(|same| same.cell == cell);
        self.pointed = name.map(|name| Pointed { cell, name, file: same.and_then(|same| same.file) });
        if had_file && !self.points_at_a_file() {
            cx.notify();
        }
        let may_ask = self.pointed.as_ref().is_some_and(|pointed| self.unanswered.may_ask(&pointed.name));
        if may_ask && !asked && !self.looking {
            self.look(cx);
        }
    }

    /// Asks the disk for the name under the pointer, one name at a time. A folder that does not answer holds few
    /// threads (`Unanswered`), whatever the pointer passes.
    fn look(&mut self, cx: &mut Context<Self>) {
        self.looking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(STEP).await;
                let wanted = this.update(cx, |this, _| {
                    let pointed = this.pointed.as_ref();
                    this.looking = pointed.is_some();
                    pointed.map(|pointed| {
                        (pointed.cell, pointed.name.clone(), this.session.foreground_probe(), this.files.folder.clone())
                    })
                });
                // The view is gone, or the pointer left the name.
                let Ok(Some((cell, name, probe, folder))) = wanted else { return };
                let wish = name.clone();
                let answer = cx.background_spawn(async move { probe.file(&wish, folder) });
                let file = match select(answer, cx.background_executor().timer(PATIENCE)).await {
                    Either::Left((file, _)) => file,
                    Either::Right((_, answer)) => {
                        let again = this.update(cx, |this, cx| this.leave_unanswered(name, answer, cx));
                        if !matches!(again, Ok(true)) {
                            return;
                        }
                        continue;
                    }
                };
                let again = this.update(cx, |this, cx| {
                    let Some(pointed) = &mut this.pointed else {
                        this.looking = false;
                        return false;
                    };
                    if pointed.name == name && pointed.file != file {
                        pointed.file = file;
                        cx.notify();
                    }
                    this.looking = (pointed.cell, &pointed.name) != (cell, &name);
                    this.looking
                });
                if !matches!(again, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
    }

    /// Counts a question nobody waits for any more until its answer comes; whether the pointer is on another name that may
    /// be asked.
    fn leave_unanswered(&mut self, name: FileName, answer: Task<Option<PathBuf>>, cx: &mut Context<Self>) -> bool {
        self.unanswered.left(name.clone());
        cx.spawn(async move |this, cx| {
            answer.await;
            // The view may be gone.
            let _ = this.update(cx, |this, _| this.unanswered.answered(&name));
        })
        .detach();
        self.looking = self.pointed.as_ref().is_some_and(|pointed| self.unanswered.may_ask(&pointed.name));
        self.looking
    }

    /// Keeps a press on a file's name; false when it is not one.
    pub(super) fn hold(&mut self, press: &MouseDownEvent, cx: &mut Context<Self>) -> bool {
        self.held = None;
        if press.button != MouseButton::Left || press.modifiers.shift {
            return false;
        }
        let cell = self.grid.get().cell_at(press.position);
        // The screen may have changed under a pointer that stands still.
        self.point_at(cell, cx);
        let Some(Pointed { name, file: Some(file), .. }) = &self.pointed else { return false };
        let at = name.line.map(|line| TextPosition { line, column: name.column.unwrap_or(1) });
        let request = FileRequest { path: file.clone(), at, opening: Opening::Keep };
        self.held = Some(Held { press: press.clone(), cell, request });
        // The repaint registers the window-level motion listener of the held press.
        cx.notify();
        true
    }

    /// The pointer moved with the press held: true while the press is still a click.
    pub(super) fn still_held(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let cell = self.grid.get().cell_at(position);
        match self.held.take_if(|held| held.cell != cell) {
            Some(held) => {
                self.press(&held.press, cx);
                false
            }
            None => self.held.is_some(),
        }
    }

    /// The release of a held press opens the file; false when there is none.
    pub(super) fn open_held(&mut self, release: &MouseUpEvent, cx: &mut Context<Self>) -> bool {
        if release.button != MouseButton::Left || !self.still_held(release.position, cx) {
            return false;
        }
        let Some(held) = self.held.take() else { return false };
        self.session.select_clear();
        cx.notify();
        let open = self.files.open.clone();
        // The window moves the focus to the file, which asks this view.
        cx.defer(move |cx| {
            open(held.request, cx);
        });
        true
    }
}

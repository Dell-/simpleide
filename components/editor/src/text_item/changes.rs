//! Marks the lines that differ from the committed version of the current file.

use std::rc::Rc;
use std::time::Duration;

use editor::compare::{LineChange, LineHunk, line_hunks};
use editor::file;
use editor_points::{FileHistory, Version};
use gpui_kit::component::input::{GutterDecoration, GutterDecorationCollection};
use gpui_kit::*;

use super::TextView;

mod popup;

/// How often the committed version is asked for, while the file is on screen.
const REFRESH: Duration = Duration::from_secs(3);
/// A look may take this share of the time at most: a disk that answers slowly is asked less often.
const REST: u32 = 10;
const AFTER_EDIT: Duration = Duration::from_millis(150);

#[derive(Default)]
pub(super) struct ChangeMarks {
    base: Option<Base>,
    marks: Option<GutterDecorationCollection>,
    poll: Option<Task<()>>,
    diff: Option<Task<()>>,
    changes: Option<Rc<Changes>>,
    popup: Option<popup::OpenChange>,
}

#[derive(Clone)]
struct Base {
    text: SharedString,
    /// Why nothing can go back to this text: it is empty because the file is in no commit.
    not_committed: Option<&'static str>,
}

struct Changes {
    base: Base,
    current: SharedString,
    hunks: Vec<LineHunk>,
}

fn color(kind: LineChange) -> Rgba {
    rgb(match kind {
        LineChange::Added => theme::GIT_ADDED,
        LineChange::Modified => theme::LINK,
        LineChange::Deleted => theme::ERROR,
    })
}

/// Lives while its view is drawn in every frame.
pub(super) struct Drawn;

impl TextView {
    /// The first part that knows the history of files; none without such a part.
    pub(super) fn history(&self) -> Option<FileHistory> {
        self.ports.contributions.of::<FileHistory>().first().copied()
    }

    /// Called at each draw: a hidden tab is not drawn, and then nothing is asked for it.
    pub(super) fn note_drawn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let drawn = window.use_keyed_state(("drawn", cx.entity_id()), cx, |_, _| Drawn);
        self.drawn = Some(drawn.downgrade());
    }

    pub(super) fn on_screen(&self) -> bool {
        self.drawn.as_ref().is_some_and(|drawn| drawn.upgrade().is_some())
    }

    pub(super) fn restart_changes(&mut self, cx: &mut Context<Self>) {
        if let Some(marks) = self.changes.marks.take() {
            marks.dispose(cx);
        }
        self.changes = ChangeMarks::default();
        if self.editor.is_none() {
            return;
        }
        let Some(history) = self.history() else { return };
        let path = self.path.clone();
        self.changes.poll = Some(cx.spawn(async move |this, cx| {
            let mut previous = None;
            loop {
                match this.read_with(cx, |this, _| this.on_screen()) {
                    Ok(true) => {}
                    Ok(false) => {
                        cx.background_executor().timer(REFRESH).await;
                        continue;
                    }
                    Err(_) => break,
                }
                let path = path.clone();
                let started = cx.background_executor().now();
                let (answered, new_base) = cx
                    .background_spawn(async move {
                        let version = (history.version)(&path);
                        if version == previous {
                            return (version, None);
                        }
                        let (bytes, not_committed) = match &version {
                            Some(Version::Committed(name)) => ((history.read)(&path, name, file::LARGE_SIZE), None),
                            Some(Version::Added(why)) => (Some(Vec::new()), Some(*why)),
                            None => (None, None),
                        };
                        // Without its bytes the version is asked for again.
                        let answered = version.filter(|_| bytes.is_some());
                        let text = bytes.and_then(|bytes| file::committed_text(&bytes));
                        (answered, Some(text.map(|text| Base { text: text.into(), not_committed })))
                    })
                    .await;
                let took = cx.background_executor().now() - started;
                previous = answered;
                if let Some(base) = new_base
                    && this
                        .update(cx, |this, cx| {
                            this.changes.base = base;
                            this.update_changes(cx);
                        })
                        .is_err()
                {
                    break;
                }
                cx.background_executor().timer(REFRESH.max(took * REST)).await;
            }
        }));
    }

    pub(super) fn update_changes(&mut self, cx: &mut Context<Self>) {
        self.changes.diff = None;
        self.changes.changes = None;
        self.close_change(cx);
        let (Some(base), Some(state)) = (self.changes.base.clone(), self.editor.clone()) else {
            if let Some(marks) = self.changes.marks.take() {
                marks.dispose(cx);
            }
            return;
        };
        let text = state.read(cx).text().clone();
        self.changes.diff = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AFTER_EDIT).await;
            let (changes, marks) = cx
                .background_spawn(async move {
                    let current = SharedString::from(text.to_string());
                    let hunks = line_hunks(&base.text, &current);
                    let marks = hunks
                        .iter()
                        .map(|hunk| GutterDecoration::new(hunk.after.clone()).with_color(color(hunk.kind()).into()))
                        .collect::<Vec<_>>();
                    (Changes { base, current, hunks }, marks)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.changes.changes = (!changes.hunks.is_empty()).then(|| Rc::new(changes));
                if let Some(gutter) = &this.changes.marks {
                    gutter.set(marks, cx);
                } else if !marks.is_empty() {
                    this.changes.marks =
                        Some(state.update(cx, |state, cx| state.create_gutter_decorations_collection(marks, cx)));
                }
                cx.notify();
            });
        }));
    }
}

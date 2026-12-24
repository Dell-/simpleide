//! Which rows carry the bookmark of a file that has a tab in this window, and which of them is the file the
//! Editor shows.

use std::collections::{HashMap, HashSet};

use super::*;
use crate::TreeWindow;

#[derive(Default)]
pub(super) struct OpenMarks {
    /// Each open path with its row's path below the open folder, none while it has no row.
    placed: HashMap<PathBuf, Option<PathBuf>>,
    rows: HashSet<PathBuf>,
    shown: Option<PathBuf>,
    on_screen: bool,
}

impl TreeView {
    pub(super) fn has_tab(&self, row: &Row) -> bool {
        !row.kind.is_folder() && self.open_marks.rows.contains(&row.path)
    }

    pub(super) fn is_shown(&self, row: &Row) -> bool {
        self.open_marks.shown.as_ref() == Some(&row.path)
    }

    /// Whether the user has a file of this folder on screen in the Editor.
    pub(crate) fn can_locate(&self) -> bool {
        self.open_marks.on_screen
    }

    /// Takes the user to the row of the file on screen: its folders open, the row is selected and scrolled in, and the
    /// tree has the keys.
    pub(crate) fn locate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.open_marks.shown.clone().filter(|_| self.can_locate()) else { return };
        window.focus(&self.focus, cx);
        self.revealing = Some(row);
        self.continue_reveal(cx);
    }

    /// Gives the paths that came since the last call their rows. A path that reaches the open folder through a link
    /// (a link in a terminal may spell it so) is placed by the disk, off the UI thread.
    pub(super) fn follow_open_files(&mut self, cx: &mut Context<Self>) {
        let open = self.ports.open_files.read(cx);
        self.open_marks.placed.retain(|path, _| open.contains(path));
        let new = open.iter().filter(|path| !self.open_marks.placed.contains_key(*path));
        let came: Vec<PathBuf> = new.cloned().collect();
        let mut elsewhere = Vec::new();
        for path in came {
            let row = self.relative(&path);
            if row.is_none() {
                elsewhere.push(path.clone());
            }
            #[cfg(feature = "test-support")]
            {
                self.marks_placed += usize::from(row.is_some());
            }
            self.open_marks.placed.insert(path, row);
        }
        self.show_marks(cx);
        if elsewhere.is_empty() {
            return;
        }
        let root = self.root.clone();
        let found = cx.background_spawn(async move {
            let rows = elsewhere.into_iter().filter_map(|path| Some((below_linked_folder(&path, &root)?, path)));
            rows.collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |this, cx| {
                for (row, path) in found {
                    // The tab may have gone meanwhile.
                    if let Some(placed) = this.open_marks.placed.get_mut(&path) {
                        *placed = Some(row);
                    }
                }
                this.show_marks(cx);
            });
        })
        .detach();
    }

    pub(crate) fn show_marks(&mut self, cx: &mut Context<Self>) {
        let placed = &self.open_marks.placed;
        let rows: HashSet<PathBuf> = placed.values().flatten().cloned().collect();
        let window = self.parts.get::<TreeWindow>();
        let shown = window.shown.borrow().as_ref().and_then(|path| placed.get(path)?.clone());
        let on_screen = window.on_screen.get() && shown.is_some();
        let marks = &self.open_marks;
        if rows != marks.rows || shown != marks.shown || on_screen != marks.on_screen {
            self.open_marks.rows = rows;
            self.open_marks.shown = shown;
            self.open_marks.on_screen = on_screen;
            cx.notify();
        }
    }
}

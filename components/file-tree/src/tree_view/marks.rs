//! The marked rows: chosen with Ctrl and Shift, and what an act on one of them covers.

use super::*;

impl TreeView {
    /// Ctrl adds or removes the row, Shift takes the rows from the anchor to it; true when the click only marked. A plain
    /// click clears the marks and makes its row the anchor.
    pub(super) fn mark(&mut self, index: usize, modifiers: Modifiers, cx: &mut Context<Self>) -> bool {
        let Some(path) = self.rows.get(index).map(|row| row.path.clone()) else { return false };
        let selected = self.rows.iter().find(|row| row.selected).map(|row| row.path.clone());
        if modifiers.control || modifiers.platform {
            if self.marked.is_empty()
                && let Some(selected) = selected
            {
                self.marked.push(selected);
            }
            match self.marked.iter().position(|p| *p == path) {
                Some(at) => {
                    self.marked.remove(at);
                }
                None => self.marked.push(path.clone()),
            }
            self.anchor = Some(path);
        } else if modifiers.shift {
            let anchor = self.anchor.clone().or(selected);
            let from = anchor.and_then(|anchor| self.rows.iter().position(|row| row.path == anchor)).unwrap_or(index);
            let (low, high) = (from.min(index), from.max(index));
            self.marked = self.rows[low..=high].iter().filter(|row| row.message.is_none()).map(|row| row.path.clone()).collect();
        } else {
            self.marked.clear();
            self.anchor = Some(path);
            return false;
        }
        cx.notify();
        true
    }

    /// Takes the paths with no row out of the marks: an act must not reach what the user cannot see.
    pub(super) fn unmark_unlisted(&mut self) {
        if self.marked.is_empty() {
            return;
        }
        let listed: HashSet<&Path> = self.rows.iter().map(|row| row.path.as_path()).collect();
        self.marked.retain(|path| listed.contains(path.as_path()));
    }

    /// The paths a menu act on `path` covers: every marked row when `path` is one of them, else `path` alone. A row
    /// below a marked folder goes with its folder.
    pub(super) fn covered(&self, path: &Path) -> Vec<PathBuf> {
        if self.marked.len() > 1 && self.marked.iter().any(|p| p == path) {
            let marked: HashSet<&Path> = self.marked.iter().map(PathBuf::as_path).collect();
            let below_marked = |path: &Path| path.ancestors().skip(1).any(|above| marked.contains(above));
            self.marked.iter().filter(|p| !below_marked(p)).map(|p| self.root.join(p)).collect()
        } else {
            vec![self.root.join(path)]
        }
    }
}

//! The tree as data: only listed folders have children; commands return the listings they need.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::{DiskChange, Entry, EntryKind, ListError, RelPath};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadState {
    NotLoaded,
    Loading,
    Loaded,
    Unreadable,
}

/// A directory the caller must list and hand back with `FileTree::finish_load`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadRequest {
    pub path: RelPath,
    /// Listings can finish out of order: one older than the listing shown is ignored.
    ticket: u64,
}

/// What a finished listing means for the caller.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LoadOutcome {
    /// The listing changed what the tree shows (the caller repaints only then).
    pub changed: bool,
    /// The open folder itself cannot be found any more.
    pub root_gone: bool,
    /// The folder changed on disk while it was being listed, so the listing may miss the change: list it again.
    pub again: Option<LoadRequest>,
}

/// How far `FileTree::reveal` got.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reveal {
    /// The path is selected, or it is not in the tree and nothing more will come.
    Done,
    /// A folder above the path is being listed: ask again when a listing arrives. The request lists a folder not yet asked for.
    Waiting(Option<LoadRequest>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub path: RelPath,
    pub name: String,
    pub depth: usize,
    pub kind: EntryKind,
    pub expanded: bool,
    pub state: LoadState,
    pub selected: bool,
    /// Where a link points.
    pub target: Option<String>,
    /// Set on the one message row below an expanded folder that cannot be read: why.
    pub message: Option<std::io::ErrorKind>,
}

struct Folder {
    state: LoadState,
    expanded: bool,
    children: Vec<Entry>,
    /// The ticket of the latest request for this folder's listing.
    ticket: u64,
    /// The ticket of the request whose listing is shown; before the first, of the request that made this entry.
    shown: u64,
    /// Why the last listing failed (state Unreadable).
    error: Option<std::io::ErrorKind>,
    /// A disk change came while the folder was being listed (state Loading).
    changed_meanwhile: bool,
}

impl Folder {
    fn new(state: LoadState, expanded: bool, shown: u64) -> Self {
        Self { state, expanded, children: Vec::new(), ticket: 0, shown, error: None, changed_meanwhile: false }
    }
}

/// Folders by path relative to the open folder; a folder has an entry once it was asked for.
pub struct FileTree {
    folders: HashMap<RelPath, Folder>,
    selected: Option<RelPath>,
    next_ticket: u64,
    /// The kept folders still to expand, by the folder above them, whose listing each waits for.
    wanted: HashMap<RelPath, Vec<RelPath>>,
}

impl Default for FileTree {
    fn default() -> Self {
        Self::new()
    }
}

impl FileTree {
    pub fn new() -> Self {
        Self { folders: HashMap::new(), selected: None, next_ticket: 1, wanted: HashMap::new() }
    }

    /// Asks for the listing of the open folder itself.
    pub fn root_request(&mut self) -> LoadRequest {
        self.folders.insert(RelPath::new(), Folder::new(LoadState::Loading, true, self.next_ticket));
        self.request(Path::new(""))
    }

    /// A new request for a folder the tree has an entry for, now the latest asked for.
    fn request(&mut self, path: &Path) -> LoadRequest {
        let ticket = self.next_ticket;
        self.next_ticket += 1;
        if let Some(folder) = self.folders.get_mut(path) {
            folder.ticket = ticket;
        }
        LoadRequest { path: path.to_path_buf(), ticket }
    }

    /// A listing older than the one shown is ignored. One overtaken by a newer request still shows: a folder under
    /// steady change would otherwise never do so.
    pub fn finish_load(&mut self, request: &LoadRequest, result: Result<Vec<Entry>, ListError>) -> LoadOutcome {
        let path = request.path.as_path();
        if self.folders.get(path).is_none_or(|folder| request.ticket < folder.shown) {
            return LoadOutcome::default();
        }
        let root_gone =
            path.as_os_str().is_empty() && result.as_ref().is_err_and(|e| e.kind == std::io::ErrorKind::NotFound);
        if let Ok(children) = &result {
            self.forget_vanished(path, children);
        }
        let Some(folder) = self.folders.get_mut(path) else { return LoadOutcome::default() };
        let (children, state, error) = match result {
            Ok(children) => (children, LoadState::Loaded, None),
            Err(e) => (Vec::new(), LoadState::Unreadable, Some(e.kind)),
        };
        folder.shown = request.ticket;
        let changed = folder.children != children || folder.state != state || folder.error != error;
        folder.children = children;
        folder.state = state;
        folder.error = error;
        let again = std::mem::take(&mut folder.changed_meanwhile).then(|| self.request(path));
        LoadOutcome { changed, root_gone, again }
    }

    /// A folder that is no longer among the children of `dir` loses its state and everything below it.
    fn forget_vanished(&mut self, dir: &Path, children: &[Entry]) {
        let stays = |key: &RelPath| {
            let Some(first) = key.strip_prefix(dir).ok().and_then(|below| below.components().next()) else {
                return true;
            };
            children.iter().any(|e| e.kind.is_folder() && first.as_os_str() == e.name.as_str())
        };
        self.folders.retain(|key, _| stays(key));
        // What waits for the listing of a forgotten folder would wait for ever.
        self.wanted.retain(|above, _| stays(above));
    }

    /// Expands or collapses a folder; a folder never listed yet (or unreadable) returns the request to list it.
    pub fn toggle(&mut self, path: &Path) -> Option<LoadRequest> {
        if !self.is_folder(path) {
            return None;
        }
        let first = self.next_ticket;
        let new = || Folder::new(LoadState::NotLoaded, false, first);
        let folder = self.folders.entry(path.to_path_buf()).or_insert_with(new);
        if folder.expanded {
            folder.expanded = false;
            self.give_up(path);
            return None;
        }
        folder.expanded = true;
        if matches!(folder.state, LoadState::Loaded | LoadState::Loading) {
            return None;
        }
        folder.state = LoadState::Loading;
        Some(self.request(path))
    }

    fn is_folder(&self, path: &Path) -> bool {
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else { return false };
        let Some(folder) = self.folders.get(parent) else { return false };
        folder.children.iter().any(|e| e.kind.is_folder() && name == e.name.as_str())
    }

    /// The directories that are listed or being listed (and so watched), the open folder first.
    pub fn loaded_dirs(&self) -> Vec<RelPath> {
        let mut dirs: Vec<_> = self
            .folders
            .iter()
            .filter(|(_, f)| matches!(f.state, LoadState::Loaded | LoadState::Loading))
            .map(|(path, _)| path.clone())
            .collect();
        dirs.sort();
        dirs
    }

    /// The listings a disk change makes stale, and the expanded folders that could not be read when last asked (a
    /// failure may have been passing). The folders keep showing what they have until the result arrives. A folder still
    /// being listed shows that listing first and is listed again after it: steady changes never keep it from showing.
    pub fn refresh(&mut self, change: &DiskChange) -> Vec<LoadRequest> {
        let note = |folder: &mut Folder| folder.changed_meanwhile |= folder.state == LoadState::Loading;
        match change {
            DiskChange::Dir(dir) => self.folders.get_mut(dir).into_iter().for_each(note),
            DiskChange::Rescan => self.folders.values_mut().for_each(note),
        }
        let loaded = |path: &RelPath| self.folders.get(path).is_some_and(|f| f.state == LoadState::Loaded);
        let retry =
            |path: &RelPath| self.folders.get(path).is_some_and(|f| f.state == LoadState::Unreadable && f.expanded);
        let paths: Vec<RelPath> = match change {
            DiskChange::Dir(dir) => {
                let below = self.folders.keys().filter(|path| retry(path) && path.parent() == Some(dir.as_path()));
                loaded(dir).then(|| dir.clone()).into_iter().chain(below.cloned()).collect()
            }
            DiskChange::Rescan => self.folders.keys().filter(|path| loaded(path) || retry(path)).cloned().collect(),
        };
        paths.iter().map(|path| self.request(path)).collect()
    }

    /// Expands `folders` as the folders above them are listed. One the user has closed already stays closed, with what
    /// is below it.
    pub fn bring_back(&mut self, mut folders: Vec<RelPath>) -> Vec<LoadRequest> {
        // A folder sorts before what is below it. One whose folder above is not wanted could never be reached.
        folders.sort();
        let mut taken = HashSet::from([RelPath::new()]);
        for path in folders {
            let closed = self.folders.get(&path).is_some_and(|folder| !folder.expanded);
            let Some(above) = path.parent().filter(|above| !closed && taken.contains(*above)) else { continue };
            self.wanted.entry(above.to_path_buf()).or_default().push(path.clone());
            taken.insert(path);
        }
        let mut requests = Vec::new();
        let waited_for: Vec<RelPath> = self.wanted.keys().cloned().collect();
        for dir in waited_for {
            self.expand_wanted_in(&dir, &mut requests);
        }
        requests
    }

    /// The next step of `bring_back`, after the listing of `listed`: the folders to list now.
    pub fn continue_bringing_back(&mut self, listed: &Path) -> Vec<LoadRequest> {
        let mut requests = Vec::new();
        self.expand_wanted_in(listed, &mut requests);
        requests
    }

    /// Expands what is wanted directly in `dir` once it is listed. A wanted folder that is not there, is no folder or
    /// lies in one that cannot be read is given up with what is below it; not in the open folder, where a listing that
    /// failed would have the kept file written over with nothing.
    fn expand_wanted_in(&mut self, dir: &Path, requests: &mut Vec<LoadRequest>) {
        match self.folders.get(dir).map(|folder| folder.state) {
            Some(LoadState::Loaded) => {
                for path in self.wanted.remove(dir).unwrap_or_default() {
                    if !self.is_folder(&path) {
                        self.give_up(&path);
                        continue;
                    }
                    requests.extend(self.expand(&path));
                    // The user may have had it listed before the kept folders were read.
                    self.expand_wanted_in(&path, requests);
                }
            }
            Some(LoadState::Unreadable) if !dir.as_os_str().is_empty() => self.give_up(dir),
            _ => {}
        }
    }

    fn give_up(&mut self, path: &Path) {
        self.wanted.retain(|above, _| !above.starts_with(path));
    }

    /// The folders the user sees expanded; none while kept ones still come or before the open folder is listed.
    pub fn expanded_folders(&self) -> Option<Vec<RelPath>> {
        let listed = self.folders.get(Path::new("")).is_some_and(|f| f.state == LoadState::Loaded);
        if !listed || !self.wanted.is_empty() {
            return None;
        }
        let mut found = Vec::new();
        self.push_expanded(Path::new(""), &mut found);
        Some(found)
    }

    fn push_expanded(&self, dir: &Path, found: &mut Vec<RelPath>) {
        let Some(folder) = self.folders.get(dir) else { return };
        for entry in folder.children.iter().filter(|entry| entry.kind.is_folder()) {
            let path = dir.join(&entry.name);
            if self.folders.get(&path).is_some_and(|f| f.expanded) {
                found.push(path.clone());
                self.push_expanded(&path, found);
            }
        }
    }

    pub fn select(&mut self, path: &Path) {
        self.selected = Some(path.to_path_buf());
    }

    /// The entries that are visible, top to bottom.
    pub fn rows(&self) -> Vec<Row> {
        self.collect_rows(false)
    }

    /// The rows with the message rows of unreadable folders, top to bottom.
    pub fn visible_rows(&self) -> Vec<Row> {
        self.collect_rows(true)
    }

    fn collect_rows(&self, messages: bool) -> Vec<Row> {
        let mut rows = Vec::new();
        self.push_rows(Path::new(""), 0, messages, &mut rows);
        rows
    }

    fn push_rows(&self, dir: &Path, depth: usize, messages: bool, rows: &mut Vec<Row>) {
        let Some(folder) = self.folders.get(dir) else { return };
        if let (true, Some(kind)) = (messages, folder.error) {
            rows.push(self.message_row(dir, depth, kind));
            return;
        }
        for entry in &folder.children {
            let path = dir.join(&entry.name);
            let own = entry.kind.is_folder().then(|| self.folders.get(&path)).flatten();
            rows.push(Row {
                name: entry.name.clone(),
                depth,
                kind: entry.kind,
                expanded: own.is_some_and(|f| f.expanded),
                state: own.map_or(LoadState::NotLoaded, |f| f.state),
                selected: self.selected.as_deref() == Some(path.as_path()),
                target: entry.target.clone(),
                message: None,
                path: path.clone(),
            });
            if own.is_some_and(|f| f.expanded) {
                self.push_rows(&path, depth + 1, messages, rows);
            }
        }
    }

    /// The row's path ends in a name no file can have, so it never equals an entry's path.
    fn message_row(&self, dir: &Path, depth: usize, kind: std::io::ErrorKind) -> Row {
        let path = dir.join("\0");
        Row {
            name: String::new(),
            depth,
            kind: EntryKind::File,
            expanded: false,
            state: LoadState::Loaded,
            selected: self.selected.as_deref() == Some(path.as_path()),
            target: None,
            message: Some(kind),
            path,
        }
    }

    /// The open folder was listed and holds nothing.
    pub fn root_is_empty(&self) -> bool {
        self.folders.get(Path::new("")).is_some_and(|f| f.state == LoadState::Loaded && f.children.is_empty())
    }

    /// Moves the selection by `delta` visible rows and stops at the ends; with no selection both keys take the first
    /// row, the one the focused tree outlines.
    pub fn step(&mut self, delta: isize) {
        let rows = self.visible_rows();
        let Some(last) = rows.len().checked_sub(1) else { return };
        let target = match rows.iter().position(|r| r.selected) {
            Some(at) => at.saturating_add_signed(delta).min(last),
            None => 0,
        };
        self.selected = Some(rows[target].path.clone());
    }

    pub fn select_first(&mut self) {
        self.selected = self.visible_rows().first().map(|r| r.path.clone()).or(self.selected.take());
    }

    pub fn select_last(&mut self) {
        self.selected = self.visible_rows().last().map(|r| r.path.clone()).or(self.selected.take());
    }

    /// Right: expands the selected folder, or selects its first child when it is open already.
    pub fn right(&mut self) -> Option<LoadRequest> {
        let rows = self.visible_rows();
        let at = rows.iter().position(|r| r.selected)?;
        let row = &rows[at];
        if !row.kind.is_folder() || row.message.is_some() {
            return None;
        }
        if !row.expanded {
            return self.toggle(&row.path.clone());
        }
        if let Some(child) = rows.get(at + 1).filter(|next| next.depth > row.depth) {
            self.selected = Some(child.path.clone());
        }
        None
    }

    /// Left: collapses the selected folder, or selects the folder it is in.
    pub fn left(&mut self) {
        let rows = self.visible_rows();
        let Some(row) = rows.iter().find(|r| r.selected) else { return };
        if row.expanded {
            self.toggle(&row.path.clone());
        } else if let Some(parent) = row.path.parent().filter(|p| !p.as_os_str().is_empty()) {
            self.selected = Some(parent.to_path_buf());
        }
    }

    /// Opens the folders above `target` that are listed and selects it (a folder too, which it expands). A folder still
    /// being listed makes it wait; a path the listings do not hold changes nothing but the folders opened on the way.
    pub fn reveal(&mut self, target: &Path) -> Reveal {
        let mut dir = RelPath::new();
        let mut parts = target.components().peekable();
        while let Some(part) = parts.next() {
            let path = dir.join(part);
            let Some(listing) = self.folders.get(&dir) else { return Reveal::Done };
            if listing.state == LoadState::Loading {
                return Reveal::Waiting(None);
            }
            if !listing.children.iter().any(|e| part.as_os_str() == e.name.as_str()) {
                let asked = listing.shown < listing.ticket;
                return if asked { Reveal::Waiting(None) } else { Reveal::Done };
            }
            let last = parts.peek().is_none();
            if last {
                self.selected = Some(path.clone());
            }
            if !self.is_folder(&path) {
                return Reveal::Done;
            }
            let request = self.expand(&path);
            let state = self.folders.get(&path).map(|f| f.state);
            if last {
                return if request.is_some() { Reveal::Waiting(request) } else { Reveal::Done };
            }
            match state {
                Some(LoadState::Loaded) => dir = path,
                Some(LoadState::Unreadable) if request.is_none() => return Reveal::Done,
                _ => return Reveal::Waiting(request),
            }
        }
        Reveal::Done
    }

    /// Expands a folder that is collapsed; one never listed returns the request to list it.
    fn expand(&mut self, path: &Path) -> Option<LoadRequest> {
        if self.folders.get(path).is_some_and(|f| f.expanded) { None } else { self.toggle(path) }
    }

    /// Enter / Space: toggles the selected folder; a file does nothing.
    pub fn toggle_selected(&mut self) -> Option<LoadRequest> {
        let path = self.selected.clone()?;
        self.toggle(&path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EntryKind::*;
    use std::path::PathBuf;

    fn entry(name: &str, kind: EntryKind) -> Entry {
        Entry { name: name.into(), kind, target: None }
    }

    fn loaded_root() -> FileTree {
        let mut tree = FileTree::new();
        let request = tree.root_request();
        assert_eq!(request.path, PathBuf::new());
        finish(&mut tree, &request.path, Ok(vec![entry("src", Folder), entry("a.txt", File)]));
        tree
    }

    /// Hands the listing back for the latest request of `path`, as the view does with a request that is not stale.
    fn finish(tree: &mut FileTree, path: &Path, result: Result<Vec<Entry>, ListError>) -> bool {
        let ticket = tree.folders.get(path).map_or(0, |f| f.ticket);
        tree.finish_load(&LoadRequest { path: path.to_path_buf(), ticket }, result).changed
    }

    fn denied() -> Result<Vec<Entry>, ListError> {
        Err(ListError { path: "src".into(), kind: std::io::ErrorKind::PermissionDenied })
    }

    fn names(tree: &FileTree) -> Vec<(String, usize)> {
        tree.rows().into_iter().map(|r| (r.name, r.depth)).collect()
    }

    #[test]
    fn expanding_lists_that_folder_only_and_shows_its_children_one_level_deeper() {
        let mut tree = loaded_root();
        let request = tree.toggle(Path::new("src")).expect("first expansion lists the folder");
        assert_eq!(request.path, PathBuf::from("src"));
        assert_eq!(tree.rows()[0].state, LoadState::Loading);
        finish(&mut tree, &request.path, Ok(vec![entry("main.rs", File)]));
        assert_eq!(names(&tree), [("src".to_string(), 0), ("main.rs".to_string(), 1), ("a.txt".to_string(), 0)]);
        assert!(tree.rows()[0].expanded);
    }

    #[test]
    fn collapse_hides_children_and_expanding_again_needs_no_listing_and_keeps_inner_expansion() {
        let mut tree = loaded_root();
        tree.toggle(Path::new("src"));
        finish(&mut tree, Path::new("src"), Ok(vec![entry("deep", Folder)]));
        tree.toggle(Path::new("src/deep"));
        finish(&mut tree, Path::new("src/deep"), Ok(vec![entry("x", File)]));
        assert_eq!(tree.rows().len(), 4);

        assert_eq!(tree.toggle(Path::new("src")), None);
        assert_eq!(tree.rows().len(), 2);
        assert_eq!(tree.toggle(Path::new("src")), None);
        assert_eq!(tree.rows().len(), 4);
    }

    #[test]
    fn an_unreadable_folder_is_marked_and_expanding_again_retries() {
        let mut tree = loaded_root();
        tree.toggle(Path::new("src"));
        finish(&mut tree, Path::new("src"), denied());
        assert_eq!(tree.rows()[0].state, LoadState::Unreadable);
        assert_eq!(names(&tree).len(), 2);
        tree.toggle(Path::new("src")); // collapse
        let retry = tree.toggle(Path::new("src"));
        assert_eq!(retry.map(|r| r.path), Some(PathBuf::from("src")));
    }

    #[test]
    fn a_link_to_a_folder_expands_like_a_folder() {
        let mut tree = FileTree::new();
        let root = tree.root_request();
        finish(&mut tree, &root.path, Ok(vec![entry("loop", LinkToFolder)]));
        let request = tree.toggle(Path::new("loop")).unwrap();
        finish(&mut tree, &request.path, Ok(vec![entry("loop", LinkToFolder)]));
        let again = tree.toggle(Path::new("loop/loop")).unwrap();
        assert_eq!(again.path, PathBuf::from("loop/loop"));
    }

    fn expanded_src_with_deep() -> FileTree {
        let mut tree = loaded_root();
        tree.toggle(Path::new("src"));
        finish(&mut tree, Path::new("src"), Ok(vec![entry("deep", Folder), entry("m.rs", File)]));
        tree.toggle(Path::new("src/deep"));
        finish(&mut tree, Path::new("src/deep"), Ok(vec![entry("x", File)]));
        tree
    }

    #[test]
    fn the_loaded_directories_are_the_root_and_every_listed_folder() {
        let mut dirs = expanded_src_with_deep().loaded_dirs();
        dirs.sort();
        assert_eq!(dirs, [PathBuf::new(), PathBuf::from("src"), PathBuf::from("src/deep")]);
        assert_eq!(loaded_root().loaded_dirs(), [PathBuf::new()]);
    }

    #[test]
    fn a_change_of_a_loaded_directory_asks_for_that_listing_only() {
        let mut tree = expanded_src_with_deep();
        let got: Vec<_> = tree.refresh(&DiskChange::Dir("src".into())).into_iter().map(|r| r.path).collect();
        assert_eq!(got, [PathBuf::from("src")]);
        assert!(tree.refresh(&DiskChange::Dir("never/listed".into())).is_empty());
    }

    #[test]
    fn a_rescan_asks_for_every_loaded_directory() {
        let mut tree = expanded_src_with_deep();
        let mut got: Vec<_> = tree.refresh(&DiskChange::Rescan).into_iter().map(|r| r.path).collect();
        got.sort();
        assert_eq!(got, [PathBuf::new(), PathBuf::from("src"), PathBuf::from("src/deep")]);
    }

    #[test]
    fn a_refreshed_listing_shows_created_and_deleted_entries_and_keeps_expansion_and_selection() {
        let mut tree = expanded_src_with_deep();
        tree.select(Path::new("src/m.rs"));
        finish(&mut tree, Path::new("src"), Ok(vec![entry("deep", Folder), entry("m.rs", File), entry("n.rs", File)]));
        let rows = names(&tree);
        assert_eq!(rows.len(), 6, "{rows:?}");
        assert!(rows.contains(&("n.rs".to_string(), 1)));
        assert!(rows.contains(&("x".to_string(), 2)), "deep stays expanded");
        assert!(tree.rows().iter().any(|r| r.name == "m.rs" && r.selected));

        finish(&mut tree, Path::new("src"), Ok(vec![entry("deep", Folder), entry("n.rs", File)]));
        assert!(!names(&tree).iter().any(|(n, _)| n == "m.rs"));
    }

    #[test]
    fn a_folder_that_disappeared_is_forgotten_with_everything_below_it() {
        let mut tree = expanded_src_with_deep();
        finish(&mut tree, Path::new("src"), Ok(vec![entry("m.rs", File)]));
        let mut dirs = tree.loaded_dirs();
        dirs.sort();
        assert_eq!(dirs, [PathBuf::new(), PathBuf::from("src")]);
        // The same name coming back is a fresh, collapsed, unlisted folder.
        finish(&mut tree, Path::new("src"), Ok(vec![entry("deep", Folder), entry("m.rs", File)]));
        let deep = tree.rows().into_iter().find(|r| r.name == "deep").unwrap();
        assert!(!deep.expanded);
        assert_eq!(deep.state, LoadState::NotLoaded);
    }

    #[test]
    fn a_listing_equal_to_what_is_shown_reports_no_change() {
        let mut tree = expanded_src_with_deep();
        let same = vec![entry("deep", Folder), entry("m.rs", File)];
        assert!(!finish(&mut tree, Path::new("src"), Ok(same)), "same listing");
        assert!(finish(&mut tree, Path::new("src"), Ok(vec![entry("deep", Folder)])), "an entry went");
        assert!(finish(&mut tree, Path::new("src"), Ok(vec![entry("deep", Folder), entry("n", File)])), "one came");
        assert!(finish(&mut tree, Path::new("src"), denied()), "became unreadable");
        assert!(!finish(&mut tree, Path::new("src"), denied()), "still unreadable");
        assert!(!finish(&mut tree, Path::new("nowhere"), Ok(Vec::new())), "unknown folder");
    }

    // Breaks (bug): a file made while a slow folder is first listed is missing from the tree until the next change.
    #[test]
    fn a_change_during_the_first_listing_asks_for_one_more_listing_after_it() {
        for change in [DiskChange::Dir("".into()), DiskChange::Rescan] {
            let mut tree = FileTree::new();
            let first = tree.root_request();
            assert!(tree.refresh(&change).is_empty(), "the running listing is not made stale: it is shown first");
            assert!(tree.refresh(&change).is_empty());
            let outcome = tree.finish_load(&first, Ok(vec![entry("a", File)]));
            assert!(outcome.changed);
            let again = outcome.again.expect("one more listing");
            assert_eq!(again.path, PathBuf::new());
            let outcome = tree.finish_load(&again, Ok(vec![entry("a", File), entry("b", File)]));
            assert!(outcome.changed);
            assert_eq!(outcome.again, None, "two changes ask for one listing");
            assert_eq!(names(&tree), [("a".to_string(), 0), ("b".to_string(), 0)]);
        }
    }

    // Breaks (bug): a folder that changes faster than it is listed (a build output) never shows anything new.
    #[test]
    fn a_listing_overtaken_by_a_newer_request_is_still_shown() {
        let mut tree = loaded_root();
        let older = tree.refresh(&DiskChange::Dir("".into())).remove(0);
        tree.refresh(&DiskChange::Dir("".into()));
        assert!(tree.finish_load(&older, Ok(vec![entry("new", File)])).changed);
        assert_eq!(names(&tree), [("new".to_string(), 0)]);
    }

    // Breaks (bug): the reveal of a file made while its folder was listed gives up before the listing that has it.
    #[test]
    fn a_reveal_waits_for_the_listing_still_asked_for() {
        let mut tree = FileTree::new();
        let first = tree.root_request();
        tree.refresh(&DiskChange::Dir("".into()));
        assert_eq!(tree.reveal(Path::new("late")), Reveal::Waiting(None));
        let again = tree.finish_load(&first, Ok(Vec::new())).again.expect("one more listing");
        assert_eq!(tree.reveal(Path::new("late")), Reveal::Waiting(None), "the listing that has it is not here yet");
        tree.finish_load(&again, Ok(vec![entry("late", File)]));
        assert_eq!(tree.reveal(Path::new("late")), Reveal::Done);
        assert!(tree.rows().iter().any(|row| row.selected && row.name == "late"));
    }

    #[test]
    fn a_change_elsewhere_during_a_listing_asks_for_nothing_more() {
        let mut tree = FileTree::new();
        let first = tree.root_request();
        tree.refresh(&DiskChange::Dir("src".into()));
        assert_eq!(tree.finish_load(&first, Ok(vec![entry("a", File)])).again, None);
        let refreshed = tree.refresh(&DiskChange::Dir("".into())).remove(0);
        assert_eq!(tree.finish_load(&refreshed, Ok(Vec::new())).again, None, "a folder already listed is listed once");
    }

    #[test]
    fn a_listing_that_is_not_the_latest_asked_for_is_ignored() {
        let mut tree = expanded_src_with_deep();
        let older = tree.refresh(&DiskChange::Dir("src".into())).remove(0);
        let newer = tree.refresh(&DiskChange::Dir("src".into())).remove(0);
        let two = |name: &str| Ok(vec![entry("deep", Folder), entry(name, File)]);
        assert!(tree.finish_load(&newer, two("new.rs")).changed);
        assert!(!tree.finish_load(&older, two("old.rs")).changed, "the older listing finished last");
        assert!(names(&tree).contains(&("new.rs".to_string(), 1)));
        assert!(!names(&tree).iter().any(|(n, _)| n == "old.rs"));
    }

    #[test]
    fn only_the_open_folder_not_found_means_it_is_gone() {
        let mut tree = loaded_root();
        let root = tree.refresh(&DiskChange::Dir(PathBuf::new())).remove(0);
        let missing = |path: &str| Err(ListError { path: path.into(), kind: std::io::ErrorKind::NotFound });
        assert!(tree.finish_load(&root, missing("")).root_gone);
        assert_eq!(tree.expanded_folders(), None, "nothing is kept for a folder that is gone");
        let mut tree = loaded_root();
        let root = tree.refresh(&DiskChange::Dir(PathBuf::new())).remove(0);
        assert!(!tree.finish_load(&root, denied()).root_gone, "unreadable is not gone");
        let mut tree = loaded_root();
        let src = tree.toggle(Path::new("src")).unwrap();
        assert!(!tree.finish_load(&src, missing("src")).root_gone, "a missing subfolder is the parent's news");
    }

    #[test]
    fn a_change_below_a_folder_asks_again_for_its_expanded_unreadable_folders() {
        let mut tree = loaded_root();
        tree.toggle(Path::new("src"));
        finish(&mut tree, Path::new("src"), denied());
        let paths = |tree: &mut FileTree, change: DiskChange| -> Vec<PathBuf> {
            let mut got: Vec<_> = tree.refresh(&change).into_iter().map(|r| r.path).collect();
            got.sort();
            got
        };
        assert_eq!(paths(&mut tree, DiskChange::Dir(PathBuf::new())), [PathBuf::new(), PathBuf::from("src")]);
        assert_eq!(paths(&mut tree, DiskChange::Rescan), [PathBuf::new(), PathBuf::from("src")]);
        tree.toggle(Path::new("src")); // collapsed: nobody looks at it
        assert_eq!(paths(&mut tree, DiskChange::Dir(PathBuf::new())), [PathBuf::new()]);
    }

    fn linked(name: &str, kind: EntryKind, target: &str) -> Entry {
        Entry { target: Some(target.into()), ..entry(name, kind) }
    }

    fn selected(tree: &FileTree) -> Option<String> {
        tree.visible_rows().into_iter().find(|r| r.selected).map(|r| r.name)
    }

    #[test]
    fn a_row_carries_the_target_of_its_link() {
        let mut tree = FileTree::new();
        let root = tree.root_request();
        finish(&mut tree, &root.path, Ok(vec![linked("lnk", LinkToFolder, "../links"), entry("a", File)]));
        let targets: Vec<_> = tree.rows().into_iter().map(|r| r.target).collect();
        assert_eq!(targets, [Some("../links".to_string()), None]);
    }

    #[test]
    fn an_expanded_unreadable_folder_has_one_message_row_with_the_reason() {
        let mut tree = loaded_root();
        tree.toggle(Path::new("src"));
        finish(&mut tree, Path::new("src"), denied());
        let rows = tree.visible_rows();
        assert_eq!(rows.len(), 3);
        let message = &rows[1];
        assert_eq!(message.message, Some(std::io::ErrorKind::PermissionDenied));
        assert_eq!(message.depth, 1);
        assert_eq!(rows[0].message, None);
        assert_eq!(tree.rows().len(), 2, "rows() lists entries only");
        tree.toggle(Path::new("src")); // collapse
        assert_eq!(tree.visible_rows().len(), 2);
    }

    #[test]
    fn the_message_row_can_be_selected_and_toggles_nothing() {
        let mut tree = loaded_root();
        tree.toggle(Path::new("src"));
        finish(&mut tree, Path::new("src"), denied());
        tree.select(Path::new("src"));
        tree.step(1);
        assert!(tree.visible_rows()[1].selected);
        assert_eq!(tree.toggle_selected(), None);
        assert_eq!(tree.visible_rows().len(), 3);
    }

    #[test]
    fn the_open_folder_is_empty_only_when_listed_and_without_entries() {
        let mut tree = FileTree::new();
        let root = tree.root_request();
        assert!(!tree.root_is_empty(), "still reading");
        finish(&mut tree, &root.path, Ok(Vec::new()));
        assert!(tree.root_is_empty());
        finish(&mut tree, &root.path, Ok(vec![entry("a", File)]));
        assert!(!tree.root_is_empty());
        finish(&mut tree, &root.path, denied());
        assert!(!tree.root_is_empty(), "unreadable is not empty");
    }

    #[test]
    fn the_selection_moves_by_rows_and_stops_at_the_ends() {
        let mut tree = expanded_src_with_deep(); // src, deep, x, m.rs, a.txt
        assert_eq!(selected(&tree), None);
        tree.step(-1);
        assert_eq!(selected(&tree).as_deref(), Some("src"), "up with nothing selected takes the first row");
        let mut tree = expanded_src_with_deep();
        tree.step(1);
        assert_eq!(selected(&tree).as_deref(), Some("src"), "down with nothing selected takes it too");
        tree.step(-1);
        assert_eq!(selected(&tree).as_deref(), Some("src"), "no wrap at the top");
        tree.step(3);
        assert_eq!(selected(&tree).as_deref(), Some("m.rs"));
        tree.step(10);
        assert_eq!(selected(&tree).as_deref(), Some("a.txt"));
        tree.step(1);
        assert_eq!(selected(&tree).as_deref(), Some("a.txt"), "no wrap at the end");
        tree.step(-10);
        assert_eq!(selected(&tree).as_deref(), Some("src"));
    }

    #[test]
    fn home_and_end_select_the_first_and_the_last_row() {
        let mut tree = expanded_src_with_deep();
        tree.select_last();
        assert_eq!(selected(&tree).as_deref(), Some("a.txt"));
        tree.select_first();
        assert_eq!(selected(&tree).as_deref(), Some("src"));
        let mut empty = FileTree::new();
        empty.select_first();
        empty.select_last();
        assert_eq!(selected(&empty), None);
    }

    #[test]
    fn right_expands_a_closed_folder_then_enters_it_and_does_nothing_on_a_file() {
        let mut tree = loaded_root();
        tree.select(Path::new("src"));
        let request = tree.right().expect("a folder never listed asks for its listing");
        assert_eq!(request.path, PathBuf::from("src"));
        finish(&mut tree, &request.path, Ok(vec![entry("m.rs", File)]));
        assert_eq!(tree.right(), None);
        assert_eq!(selected(&tree).as_deref(), Some("m.rs"), "an open folder: first child");
        assert_eq!(tree.right(), None);
        assert_eq!(selected(&tree).as_deref(), Some("m.rs"), "a file: nothing");
    }

    #[test]
    fn right_on_an_open_empty_folder_stays() {
        let mut tree = loaded_root();
        tree.select(Path::new("src"));
        let request = tree.right().unwrap();
        finish(&mut tree, &request.path, Ok(Vec::new()));
        tree.right();
        assert_eq!(selected(&tree).as_deref(), Some("src"));
    }

    #[test]
    fn left_collapses_an_open_folder_then_goes_to_the_folder_a_row_is_in() {
        let mut tree = expanded_src_with_deep();
        tree.select(Path::new("src/deep/x"));
        tree.left();
        assert_eq!(selected(&tree).as_deref(), Some("deep"), "a file: its folder");
        tree.left();
        assert_eq!(tree.rows().len(), 4, "deep collapses: src, deep, m.rs, a.txt");
        assert_eq!(selected(&tree).as_deref(), Some("deep"));
        tree.left();
        assert_eq!(selected(&tree).as_deref(), Some("src"));
        tree.left();
        tree.left();
        assert_eq!(selected(&tree).as_deref(), Some("src"), "a top-level row has no folder to go to");
    }

    #[test]
    fn enter_toggles_the_selected_folder_and_a_file_does_nothing() {
        let mut tree = loaded_root();
        tree.select(Path::new("a.txt"));
        assert_eq!(tree.toggle_selected(), None);
        assert_eq!(tree.rows().len(), 2);
        tree.select(Path::new("src"));
        let request = tree.toggle_selected().expect("the first Enter lists the folder");
        finish(&mut tree, &request.path, Ok(vec![entry("m.rs", File)]));
        assert_eq!(tree.rows().len(), 3);
        assert_eq!(tree.toggle_selected(), None);
        assert_eq!(tree.rows().len(), 2, "the second Enter collapses it");
    }

    fn paths(of: &[&str]) -> Vec<RelPath> {
        of.iter().map(PathBuf::from).collect()
    }

    fn requested(requests: &[LoadRequest]) -> Vec<RelPath> {
        requests.iter().map(|request| request.path.clone()).collect()
    }

    // Breaks (bug): a folder that stays expanded inside a collapsed one comes back after a start, though nobody saw it.
    #[test]
    fn the_folders_seen_expanded_leave_out_what_is_below_a_collapsed_one() {
        let mut tree = expanded_src_with_deep();
        assert_eq!(tree.expanded_folders(), Some(paths(&["src", "src/deep"])));
        tree.toggle(Path::new("src"));
        assert_eq!(tree.expanded_folders(), Some(Vec::new()));
    }

    // Breaks (bug): only the first level comes back, or the set is taken for the new one while it still comes.
    #[test]
    fn kept_folders_are_expanded_level_by_level_as_the_one_above_is_listed() {
        let mut tree = FileTree::new();
        tree.root_request();
        assert_eq!(tree.bring_back(paths(&["a", "a/b", "a/b/c"])), []);
        assert_eq!(tree.expanded_folders(), None, "nothing is listed yet");
        finish(&mut tree, Path::new(""), Ok(vec![entry("a", Folder)]));
        for (above, listed, below) in [("", "a", "b"), ("a", "a/b", "c")] {
            assert_eq!(requested(&tree.continue_bringing_back(Path::new(above))), paths(&[listed]));
            assert_eq!(tree.expanded_folders(), None, "{below} is still wanted");
            assert_eq!(tree.continue_bringing_back(Path::new(above)), [], "{listed} is asked for once");
            finish(&mut tree, Path::new(listed), Ok(vec![entry(below, Folder)]));
        }
        assert_eq!(requested(&tree.continue_bringing_back(Path::new("a/b"))), paths(&["a/b/c"]));
        assert_eq!(tree.expanded_folders(), Some(paths(&["a", "a/b", "a/b/c"])));
    }

    // Breaks (bug): one folder that went away keeps the whole set waiting, so nothing is ever kept again.
    #[test]
    fn a_kept_folder_that_is_gone_a_file_now_or_unreadable_is_left_out_with_what_is_below() {
        let mut tree = FileTree::new();
        tree.root_request();
        tree.bring_back(paths(&["file", "file/x", "gone", "gone/y", "locked", "locked/in", "src"]));
        finish(&mut tree, Path::new(""), Ok(vec![entry("locked", Folder), entry("src", Folder), entry("file", File)]));
        assert_eq!(requested(&tree.continue_bringing_back(Path::new(""))), paths(&["locked", "src"]));
        finish(&mut tree, Path::new("locked"), denied());
        assert_eq!(tree.continue_bringing_back(Path::new("locked")), []);
        finish(&mut tree, Path::new("src"), Ok(Vec::new()));
        assert_eq!(tree.continue_bringing_back(Path::new("src")), []);
        assert_eq!(tree.expanded_folders(), Some(paths(&["locked", "src"])), "the unreadable one shows its row");
    }

    // Breaks (bug): one failed first listing of the open folder writes the kept folders over with nothing.
    #[test]
    fn kept_folders_stay_wanted_while_the_open_folder_is_not_listed() {
        let mut tree = FileTree::new();
        tree.root_request();
        tree.bring_back(paths(&["src", "src/deep"]));
        finish(&mut tree, Path::new(""), denied());
        assert_eq!(tree.continue_bringing_back(Path::new("")), []);
        let again = tree.refresh(&DiskChange::Rescan).remove(0);
        tree.finish_load(&again, Ok(vec![entry("src", Folder)]));
        assert_eq!(requested(&tree.continue_bringing_back(Path::new(""))), paths(&["src"]));
        finish(&mut tree, Path::new("src"), Ok(vec![entry("deep", Folder)]));
        assert_eq!(requested(&tree.continue_bringing_back(Path::new("src"))), paths(&["src/deep"]));
        assert_eq!(tree.expanded_folders(), Some(paths(&["src", "src/deep"])));
    }

    // Breaks (bug): a folder the user closes while the kept ones come opens again under the pointer.
    #[test]
    fn a_folder_collapsed_while_the_kept_ones_come_stays_collapsed_with_what_is_below() {
        let mut tree = loaded_root();
        tree.bring_back(paths(&["src", "src/deep"]));
        tree.toggle(Path::new("src"));
        assert_eq!(tree.expanded_folders(), Some(Vec::new()), "the user's change ends the waiting");
        finish(&mut tree, Path::new("src"), Ok(vec![entry("deep", Folder)]));
        assert_eq!(tree.continue_bringing_back(Path::new("src")), []);
        assert!(!tree.rows()[0].expanded);
    }

    // Breaks (bug): the kept file is read after the user opened and closed a folder, which then opens again.
    #[test]
    fn a_folder_the_user_closed_before_the_kept_ones_arrived_stays_collapsed() {
        let mut tree = loaded_root();
        tree.toggle(Path::new("src"));
        tree.toggle(Path::new("src"));
        assert_eq!(tree.bring_back(paths(&["src", "src/deep"])), []);
        assert_eq!(tree.expanded_folders(), Some(Vec::new()));
    }

    // Breaks (bug): a reveal made while the kept folders come selects nothing.
    #[test]
    fn a_reveal_works_while_the_kept_folders_come() {
        let mut tree = loaded_root();
        assert_eq!(requested(&tree.bring_back(paths(&["src"]))), paths(&["src"]));
        assert_eq!(tree.reveal(Path::new("src/m.rs")), Reveal::Waiting(None));
        finish(&mut tree, Path::new("src"), Ok(vec![entry("m.rs", File)]));
        assert_eq!(tree.reveal(Path::new("src/m.rs")), Reveal::Done);
        assert!(tree.rows().iter().any(|row| row.name == "m.rs" && row.selected));
    }

    // Breaks (bug): a folder that nothing will ever list is waited for, so nothing is kept again.
    #[test]
    fn a_kept_folder_that_nothing_will_list_holds_nothing_up() {
        let mut tree = loaded_root();
        assert_eq!(requested(&tree.bring_back(paths(&["src", "src/deep"]))), paths(&["src"]));
        finish(&mut tree, Path::new(""), Ok(vec![entry("a.txt", File)]));
        assert_eq!(tree.expanded_folders(), Some(Vec::new()), "src went before its listing came");

        let mut tree = loaded_root();
        assert_eq!(tree.bring_back(paths(&["src/deep"])), [], "the folder above is not kept");
        assert_eq!(tree.expanded_folders(), Some(Vec::new()));
    }

    // Breaks (bug): what the user had opened before the kept file was read ends the bringing back there.
    #[test]
    fn the_kept_folders_below_one_already_listed_come_too() {
        let mut tree = loaded_root();
        tree.toggle(Path::new("src"));
        finish(&mut tree, Path::new("src"), Ok(vec![entry("deep", Folder)]));
        assert_eq!(requested(&tree.bring_back(paths(&["src", "src/deep"]))), paths(&["src/deep"]));
    }
}

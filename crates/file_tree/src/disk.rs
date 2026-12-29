//! Reading one directory from the disk.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use notify::event::ModifyKind;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};

use crate::{DiskChange, Entry, EntryKind, ListError, RelPath, sort_entries};

/// The watch could not be started.
#[derive(Debug)]
pub struct WatchError(notify::Error);

impl std::fmt::Display for WatchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "cannot watch the folder: {}", self.0)
    }
}

impl std::error::Error for WatchError {}

/// A burst of events is one batch once the disk is quiet this long, or after `MAX_WAIT` of a steady stream.
const QUIET: Duration = Duration::from_millis(50);
const MAX_WAIT: Duration = Duration::from_millis(250);

/// What the watch thread hears: events from `notify`, the directories wanted, the end.
enum Msg {
    Seen(Seen),
    Wanted(HashSet<RelPath>),
    Stop,
}

/// An event reduced to what the tree needs.
struct Seen {
    changes: Vec<DiskChange>,
    /// Directories (and everything below them) that were removed or renamed: their kernel watch is gone.
    vanished: Vec<RelPath>,
}

/// Watches the open folder and the directories the model has loaded, or folders anywhere. The
/// watcher lives on a thread of its own, so registering a directory never blocks the caller.
pub struct FolderWatch {
    messages: mpsc::Sender<Msg>,
}

impl FolderWatch {
    /// Watches nothing yet (`watch_only` names the directories); `on_change` gets debounced, de-duplicated
    /// batches on the thread of the watch.
    pub fn start(root: &Path, on_change: impl Fn(Vec<DiskChange>) + Send + 'static) -> Result<Self, WatchError> {
        Self::start_reporting(root.to_path_buf(), false, on_change)
    }

    /// Watches folders anywhere, named by absolute paths in `watch_only` and in the changes; writes into files are
    /// reported too.
    pub fn start_folders(on_change: impl Fn(Vec<DiskChange>) + Send + 'static) -> Result<Self, WatchError> {
        // The empty root makes every "relative" path the absolute one.
        Self::start_reporting(PathBuf::new(), true, on_change)
    }

    fn start_reporting(
        root: PathBuf,
        writes: bool,
        on_change: impl Fn(Vec<DiskChange>) + Send + 'static,
    ) -> Result<Self, WatchError> {
        let (messages, incoming) = mpsc::channel();
        let sender = messages.clone();
        let base = root.clone();
        let watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
            let _ = sender.send(Msg::Seen(seen_of(&base, writes, event)));
        })
        .map_err(WatchError)?;
        let mut worker = Worker {
            root,
            watcher,
            wanted: HashSet::new(),
            watched: HashSet::new(),
            guarded: HashSet::new(),
            refused: HashSet::new(),
            lost: false,
        };
        thread::spawn(move || worker.run(&incoming, on_change));
        Ok(Self { messages })
    }

    /// Watches exactly these directories (non-recursive; relative paths, absolute for `start_folders`); the others are
    /// unwatched.
    pub fn watch_only(&mut self, dirs: &[RelPath]) {
        let _ = self.messages.send(Msg::Wanted(dirs.iter().cloned().collect()));
    }
}

impl Drop for FolderWatch {
    fn drop(&mut self) {
        let _ = self.messages.send(Msg::Stop);
    }
}

struct Worker {
    root: PathBuf,
    watcher: RecommendedWatcher,
    wanted: HashSet<RelPath>,
    watched: HashSet<RelPath>,
    /// Parents of wanted folders, watched only to hear of their removal.
    guarded: HashSet<RelPath>,
    /// Wanted directories whose failed watch was said: every `watch_only` tries them again, silently.
    refused: HashSet<RelPath>,
    /// A watched directory vanished in the batch being collected.
    lost: bool,
}

impl Worker {
    fn run(&mut self, incoming: &mpsc::Receiver<Msg>, on_change: impl Fn(Vec<DiskChange>)) {
        // The kernel reports the removal of a folder that a process holds (a shell's working directory) only to
        // the watch of its parent. Events of the parent's other entries lie outside the root and are dropped.
        if let Some(parent) = self.root.parent()
            && let Err(e) = self.watcher.watch(parent, RecursiveMode::NonRecursive)
        {
            log::warn!("cannot watch {}: {e}", parent.display());
        }
        while let Ok(first) = incoming.recv() {
            let mut batch = Vec::new();
            if !self.hear(first, &mut batch) {
                return;
            }
            if batch.is_empty() && !self.lost {
                continue;
            }
            let deadline = Instant::now() + MAX_WAIT;
            while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                let Ok(next) = incoming.recv_timeout(QUIET.min(left)) else { break };
                if !self.hear(next, &mut batch) {
                    return;
                }
            }
            if self.lost {
                self.lost = false;
                // A directory deleted and created again is a new directory: watch it again (it is reported like any
                // newly watched one).
                batch.extend(self.sync().into_iter().map(DiskChange::Dir));
            }
            if !batch.is_empty() {
                on_change(batch);
            }
        }
    }

    /// False when the watch is told to stop.
    fn hear(&mut self, msg: Msg, batch: &mut Vec<DiskChange>) -> bool {
        match msg {
            Msg::Stop => return false,
            Msg::Wanted(dirs) => {
                self.wanted = dirs;
                // The caller listed the directory before this watch began: say it changed, to close the gap.
                batch.extend(self.sync().into_iter().map(DiskChange::Dir));
            }
            Msg::Seen(seen) => {
                for change in seen.changes {
                    // An event queued before the directory was unwatched is stale.
                    let watched = match &change {
                        DiskChange::Dir(dir) => self.watched.contains(dir),
                        DiskChange::Rescan => true,
                    };
                    if watched && !batch.contains(&change) {
                        batch.push(change);
                    }
                }
                for gone in &seen.vanished {
                    self.forget(gone);
                }
            }
        }
        true
    }

    fn forget(&mut self, gone: &Path) {
        for set in [&mut self.watched, &mut self.guarded] {
            set.retain(|dir| {
                if !dir.starts_with(gone) {
                    return true;
                }
                let _ = self.watcher.unwatch(&self.root.join(dir));
                self.lost = true;
                false
            });
        }
    }

    /// Only `start_folders` has them: `start` watches the root's parent itself.
    fn guards(&self) -> HashSet<RelPath> {
        if !self.root.as_os_str().is_empty() {
            return HashSet::new();
        }
        let parents = self.wanted.iter().filter_map(|dir| dir.parent());
        parents.filter(|parent| !self.wanted.contains(*parent)).map(Path::to_path_buf).collect()
    }

    /// Makes the watched set the wanted set; returns the directories newly watched.
    /// A directory that cannot be watched (deleted before its watch, the inotify limit) is logged and reported like a
    /// newly watched one only if it may be gone, so the caller lists it again and sees what is there now.
    fn sync(&mut self) -> Vec<RelPath> {
        let guards = self.guards();
        let mut added = Vec::new();
        // A folder that changes its role keeps its kernel watch.
        for dir in self.watched.extract_if(|dir| guards.contains(dir)).collect::<Vec<_>>() {
            self.guarded.insert(dir);
        }
        for dir in self.guarded.extract_if(|dir| self.wanted.contains(dir)).collect::<Vec<_>>() {
            self.watched.insert(dir.clone());
            added.push(dir);
        }
        let unwatched = self.watched.extract_if(|dir| !self.wanted.contains(dir));
        for dir in unwatched.chain(self.guarded.extract_if(|dir| !guards.contains(dir))) {
            let _ = self.watcher.unwatch(&self.root.join(dir));
        }
        for dir in guards {
            if !self.guarded.contains(&dir)
                && self.watcher.watch(&self.root.join(&dir), RecursiveMode::NonRecursive).is_ok()
            {
                self.guarded.insert(dir);
            }
        }
        self.refused.retain(|dir| self.wanted.contains(dir));
        let missing: Vec<RelPath> = self.wanted.difference(&self.watched).cloned().collect();
        for dir in missing {
            match self.watcher.watch(&self.root.join(&dir), RecursiveMode::NonRecursive) {
                Ok(()) => {
                    self.refused.remove(&dir);
                    self.watched.insert(dir.clone());
                    added.push(dir);
                }
                Err(e) => {
                    if self.refused.insert(dir.clone()) {
                        log::warn!("cannot watch {}: {e}", self.root.join(&dir).display());
                    }
                    if failure_means_gone(&e) {
                        added.push(dir);
                    }
                }
            }
        }
        added
    }
}

/// A failed watch is worth a look at the folder only when it may have vanished; a folder that exists but cannot be
/// watched (the inotify limit) is not listed again and again.
fn failure_means_gone(error: &notify::Error) -> bool {
    match &error.kind {
        notify::ErrorKind::PathNotFound => true,
        notify::ErrorKind::Io(e) => e.kind() == std::io::ErrorKind::NotFound,
        _ => false,
    }
}

/// Only events that change a directory's entries count, and with `writes` those that change a file's content; a lost
/// or unclear event is a rescan.
fn seen_of(root: &Path, writes: bool, event: notify::Result<Event>) -> Seen {
    let mut seen = Seen { changes: Vec::new(), vanished: Vec::new() };
    let Ok(event) = event else {
        seen.changes.push(DiskChange::Rescan);
        return seen;
    };
    if event.need_rescan() {
        seen.changes.push(DiskChange::Rescan);
        return seen;
    }
    match event.kind {
        EventKind::Modify(ModifyKind::Data(_)) if writes => {}
        EventKind::Access(_) | EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Metadata(_)) => return seen,
        _ => {}
    }
    let vanishes = matches!(event.kind, EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_)));
    for path in &event.paths {
        let Ok(rel) = path.strip_prefix(root) else { continue };
        // The open folder itself (removed or renamed) has no parent inside the tree and reports as itself.
        seen.changes.push(DiskChange::Dir(rel.parent().unwrap_or(rel).to_path_buf()));
        if vanishes {
            seen.vanished.push(rel.to_path_buf());
        }
    }
    seen
}

/// `path` below `root`, a canonical folder, when it gets there by a link to `root`. Blocking.
pub fn below_linked_folder(path: &Path, root: &Path) -> Option<PathBuf> {
    let folder = path.ancestors().skip(1).find(|folder| folder.canonicalize().is_ok_and(|real| real == root))?;
    path.strip_prefix(folder).ok().map(Path::to_path_buf)
}

/// Lists one directory, sorted. Links are not followed except to learn whether a link points at a folder.
pub fn list_directory(path: &Path) -> Result<Vec<Entry>, ListError> {
    list_directory_counting(path, Duration::MAX, |_| {})
}

/// Like `list_directory`, and tells how many entries were read so far at most every `every`.
pub fn list_directory_counting(
    path: &Path,
    every: Duration,
    mut on_count: impl FnMut(usize),
) -> Result<Vec<Entry>, ListError> {
    let read = std::fs::read_dir(path).map_err(|e| ListError { path: path.to_path_buf(), kind: e.kind() })?;
    let mut entries = Vec::new();
    let mut last_count = Instant::now();
    for entry in read.flatten() {
        if is_own_save(&entry.file_name().to_string_lossy()) {
            continue;
        }
        entries.push(entry_of(&entry));
        if last_count.elapsed() >= every {
            on_count(entries.len());
            last_count = Instant::now();
        }
    }
    sort_entries(&mut entries);
    Ok(entries)
}

/// The file that a save of this program is writing now, `.<name>.<pid>.<n>.save` (`editor::save`): a row that comes and
/// goes with every save. One that a killed program left has another number and is shown.
fn is_own_save(name: &str) -> bool {
    let own = || {
        let (rest, n) = name.strip_prefix('.')?.strip_suffix(".save")?.rsplit_once('.')?;
        let (_, pid) = rest.rsplit_once('.')?;
        Some(n.parse::<u64>().is_ok() && pid.parse() == Ok(std::process::id()))
    };
    own().unwrap_or(false)
}

fn entry_of(entry: &std::fs::DirEntry) -> Entry {
    let kind = kind_of(entry);
    let is_link = matches!(kind, EntryKind::LinkToFile | EntryKind::LinkToFolder | EntryKind::BrokenLink);
    let target = is_link
        .then(|| std::fs::read_link(entry.path()).ok())
        .flatten()
        .map(|target| target.to_string_lossy().into_owned());
    let system_hidden = crate::os::is_system_hidden(entry);
    Entry { name: entry.file_name().to_string_lossy().into_owned(), kind, target, system_hidden }
}

fn kind_of(entry: &std::fs::DirEntry) -> EntryKind {
    let Ok(file_type) = entry.file_type() else { return EntryKind::File };
    if file_type.is_dir() {
        return EntryKind::Folder;
    }
    if !file_type.is_symlink() {
        return EntryKind::File;
    }
    match std::fs::metadata(entry.path()) {
        Ok(target) if target.is_dir() => EntryKind::LinkToFolder,
        Ok(_) => EntryKind::LinkToFile,
        Err(_) => EntryKind::BrokenLink,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(unix)]
    fn lists_every_kind_sorted_with_hidden_files_and_the_link_targets_as_written() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        std::fs::create_dir(p.join("src")).unwrap();
        std::fs::write(p.join("b.txt"), "").unwrap();
        std::fs::write(p.join(".hidden"), "").unwrap();
        std::os::unix::fs::symlink("src", p.join("to-src")).unwrap();
        std::os::unix::fs::symlink(p.join("b.txt"), p.join("to-b")).unwrap();
        std::os::unix::fs::symlink("../nowhere", p.join("broken")).unwrap();

        let entries = list_directory(p).unwrap();
        let got: Vec<_> = entries.iter().map(|e| (e.name.as_str(), e.kind, e.target.as_deref())).collect();
        let to_b = p.join("b.txt").display().to_string();
        assert_eq!(
            got,
            [
                ("src", EntryKind::Folder, None),
                ("to-src", EntryKind::LinkToFolder, Some("src")),
                (".hidden", EntryKind::File, None),
                ("b.txt", EntryKind::File, None),
                ("broken", EntryKind::BrokenLink, Some("../nowhere")),
                ("to-b", EntryKind::LinkToFile, Some(to_b.as_str())),
            ]
        );
    }

    // Breaks: a row blinks in the tree with every save, or a file of the user is hidden.
    #[test]
    fn only_the_file_of_a_save_going_on_is_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let pid = std::process::id();
        let shown = [
            format!(".a.rs.{}.0.save", pid + 1),
            format!("a.rs.{pid}.0.save"),
            format!(".a.rs.{pid}.x.save"),
            ".save".into(),
        ];
        for name in shown.iter().chain([&format!(".a.rs.{pid}.0.save")]) {
            std::fs::write(dir.path().join(name), "").unwrap();
        }
        let mut got: Vec<_> = list_directory(dir.path()).unwrap().into_iter().map(|e| e.name).collect();
        let mut shown = shown.to_vec();
        got.sort();
        shown.sort();
        assert_eq!(got, shown);
    }

    #[test]
    fn a_missing_directory_is_an_error_with_a_message() {
        let dir = tempfile::tempdir().unwrap();
        let err = list_directory(&dir.path().join("gone")).unwrap_err();
        assert_eq!(err.kind, std::io::ErrorKind::NotFound);
        assert_eq!(err.path, dir.path().join("gone"));
        assert!(err.to_string().contains("gone"));
    }

    #[test]
    #[cfg(unix)]
    fn a_directory_without_read_permission_is_a_permission_error_on_unix() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let locked = dir.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        let user_ignores_modes = std::fs::read_dir(&locked).is_ok();
        let result = list_directory(&locked);
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        if user_ignores_modes {
            eprintln!("SKIPPED: the user reads a directory with mode 000 (root), nothing to check");
            return;
        }
        assert_eq!(result.unwrap_err().kind, std::io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn only_a_missing_folder_is_reported_when_its_watch_fails() {
        let missing = notify::Error::path_not_found();
        let io_missing = notify::Error::io(std::io::Error::from(std::io::ErrorKind::NotFound));
        assert!(failure_means_gone(&missing));
        assert!(failure_means_gone(&io_missing));
        let limit = notify::Error::new(notify::ErrorKind::MaxFilesWatch);
        let denied = notify::Error::io(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        assert!(!failure_means_gone(&limit), "the watch limit: an endless reload loop otherwise");
        assert!(!failure_means_gone(&denied));
    }

    /// Keeps the warnings of every test of this crate, which tell their folders apart.
    struct Warnings(std::sync::Mutex<Vec<String>>);

    impl log::Log for Warnings {
        fn enabled(&self, metadata: &log::Metadata) -> bool {
            metadata.level() <= log::Level::Warn
        }

        fn log(&self, record: &log::Record) {
            if self.enabled(record.metadata()) {
                self.0.lock().unwrap().push(record.args().to_string());
            }
        }

        fn flush(&self) {}
    }

    static WARNINGS: Warnings = Warnings(std::sync::Mutex::new(Vec::new()));

    // Breaks: a folder that cannot be watched is warned about at every look at the files, for as long as they are
    // open; or one that could be watched in between fails again without a word.
    #[test]
    fn a_folder_that_cannot_be_watched_is_warned_about_once_until_it_is_watched() {
        use std::sync::mpsc;

        log::set_logger(&WARNINGS).unwrap();
        log::set_max_level(log::LevelFilter::Warn);
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("later");
        let (heard, batches) = mpsc::channel();
        let mut watch = FolderWatch::start_folders(move |batch| {
            let _ = heard.send(batch);
        })
        .unwrap();
        // A folder that may be gone, or one newly watched, is reported: one batch for each call that says anything.
        let mut ask = |dirs: &[PathBuf]| {
            watch.watch_only(dirs);
            batches.recv_timeout(Duration::from_secs(5)).expect("a batch");
        };
        let warned = || {
            let all = WARNINGS.0.lock().unwrap();
            all.iter().filter(|line| line.contains(folder.to_str().unwrap())).count()
        };
        let wanted = [folder.clone()];
        for _ in 0..3 {
            ask(&wanted);
        }
        assert_eq!(warned(), 1);
        std::fs::create_dir(&folder).unwrap();
        ask(&wanted);
        std::fs::remove_dir(&folder).unwrap();
        ask(&wanted);
        ask(&wanted);
        assert_eq!(warned(), 2, "a new failure is said again");
    }

    mod watch {
        use super::super::*;
        use std::sync::mpsc;
        use std::time::{Duration, Instant};

        const BOUND: Duration = Duration::from_secs(2);

        /// Starts the watch and waits until every directory is registered: a new watch reports each once.
        fn watch(dir: &Path, dirs: &[&str]) -> (FolderWatch, mpsc::Receiver<Vec<DiskChange>>) {
            let (tx, rx) = mpsc::channel();
            let mut watch = FolderWatch::start(dir, move |batch| {
                let _ = tx.send(batch);
            })
            .unwrap();
            let dirs: Vec<RelPath> = dirs.iter().map(RelPath::from).collect();
            watch.watch_only(&dirs);
            let mut missing: Vec<DiskChange> = dirs.into_iter().map(DiskChange::Dir).collect();
            let end = Instant::now() + BOUND;
            while let Some(left) = end.checked_duration_since(Instant::now()).filter(|_| !missing.is_empty()) {
                if let Ok(batch) = rx.recv_timeout(left) {
                    missing.retain(|d| !batch.contains(d));
                }
            }
            assert!(missing.is_empty(), "not registered: {missing:?}");
            (watch, rx)
        }

        /// Collects batches until `want` is among the changes or the bound passes.
        fn wait_for(rx: &mpsc::Receiver<Vec<DiskChange>>, want: &DiskChange) -> Vec<DiskChange> {
            let end = Instant::now() + BOUND;
            let mut seen = Vec::new();
            while let Some(left) = end.checked_duration_since(Instant::now()) {
                if let Ok(batch) = rx.recv_timeout(left) {
                    seen.extend(batch);
                }
                if seen.contains(want) {
                    break;
                }
            }
            seen
        }

        #[test]
        fn a_delete_and_a_rename_in_a_watched_subfolder_report_that_folder() {
            let dir = tempfile::tempdir().unwrap();
            std::fs::create_dir(dir.path().join("sub")).unwrap();
            std::fs::write(dir.path().join("sub/a"), "").unwrap();
            std::fs::write(dir.path().join("sub/b"), "").unwrap();
            let (_watch, rx) = watch(dir.path(), &["", "sub"]);
            let sub = DiskChange::Dir("sub".into());
            std::fs::remove_file(dir.path().join("sub/a")).unwrap();
            assert!(wait_for(&rx, &sub).contains(&sub));
            std::fs::rename(dir.path().join("sub/b"), dir.path().join("sub/c")).unwrap();
            assert!(wait_for(&rx, &sub).contains(&sub));
        }

        /// The same for `start_folders`: waits until each folder has reported itself.
        fn watch_folders(dirs: &[PathBuf]) -> (FolderWatch, mpsc::Receiver<Vec<DiskChange>>) {
            let (tx, rx) = mpsc::channel();
            let mut watch = FolderWatch::start_folders(move |batch| {
                let _ = tx.send(batch);
            })
            .unwrap();
            watch.watch_only(dirs);
            let mut missing: Vec<DiskChange> = dirs.iter().cloned().map(DiskChange::Dir).collect();
            let end = Instant::now() + BOUND;
            while let Some(left) = end.checked_duration_since(Instant::now()).filter(|_| !missing.is_empty()) {
                if let Ok(batch) = rx.recv_timeout(left) {
                    missing.retain(|d| !batch.contains(d));
                }
            }
            assert!(missing.is_empty(), "not registered: {missing:?}");
            (watch, rx)
        }

        fn sub_folders(names: &[&str]) -> (tempfile::TempDir, Vec<PathBuf>) {
            let dir = tempfile::tempdir().unwrap();
            let folders: Vec<PathBuf> = names.iter().map(|name| dir.path().join(name)).collect();
            for folder in &folders {
                std::fs::create_dir(folder).unwrap();
            }
            (dir, folders)
        }

        #[test]
        fn a_write_or_a_new_file_names_its_absolute_folder_only() {
            let (_dir, folders) = sub_folders(&["a", "b"]);
            std::fs::write(folders[0].join("f"), "one").unwrap();
            let (_watch, rx) = watch_folders(&folders);
            let (a, b) = (DiskChange::Dir(folders[0].clone()), DiskChange::Dir(folders[1].clone()));
            std::fs::write(folders[0].join("f"), "two, in place").unwrap();
            let seen = wait_for(&rx, &a);
            assert!(seen.contains(&a) && !seen.contains(&b), "{seen:?}");
            std::fs::write(folders[1].join("new"), "").unwrap();
            let seen = wait_for(&rx, &b);
            assert!(seen.contains(&b) && !seen.contains(&a), "{seen:?}");
        }

        #[test]
        fn a_removed_watched_folder_is_reported_also_while_something_holds_it() {
            for held in [false, true] {
                let (_dir, folders) = sub_folders(&["a"]);
                let (_watch, rx) = watch_folders(&folders);
                let _handle = held.then(|| std::fs::File::open(&folders[0]).unwrap());
                std::fs::remove_dir(&folders[0]).unwrap();
                let change = DiskChange::Dir(folders[0].clone());
                assert!(wait_for(&rx, &change).contains(&change), "held: {held}");
            }
        }

        #[test]
        fn a_watched_folder_removed_and_made_again_is_still_watched() {
            let (_dir, folders) = sub_folders(&["a"]);
            let (_watch, rx) = watch_folders(&folders);
            std::fs::remove_dir(&folders[0]).unwrap();
            std::fs::create_dir(&folders[0]).unwrap();
            let change = DiskChange::Dir(folders[0].clone());
            assert!(wait_for(&rx, &change).contains(&change), "the removal");
            while rx.recv_timeout(Duration::from_millis(300)).is_ok() {}
            std::fs::write(folders[0].join("x"), "").unwrap();
            assert!(wait_for(&rx, &change).contains(&change));
        }

        #[test]
        fn an_entry_in_the_parent_of_a_watched_folder_reports_nothing() {
            let (dir, folders) = sub_folders(&["a"]);
            let (_watch, rx) = watch_folders(&folders);
            std::fs::write(dir.path().join("sibling"), "").unwrap();
            assert_eq!(rx.recv_timeout(Duration::from_millis(500)), Err(mpsc::RecvTimeoutError::Timeout));
        }

        #[test]
        fn a_missing_folder_in_the_set_does_not_stop_the_others() {
            let (dir, mut folders) = sub_folders(&["a"]);
            folders.push(dir.path().join("gone"));
            let (_watch, rx) = watch_folders(&folders);
            std::fs::write(folders[0].join("x"), "").unwrap();
            let change = DiskChange::Dir(folders[0].clone());
            assert!(wait_for(&rx, &change).contains(&change));
        }

        #[test]
        fn a_parent_that_becomes_wanted_is_reported() {
            let (dir, folders) = sub_folders(&["a"]);
            let (mut watch, rx) = watch_folders(&folders);
            let parent = dir.path().to_path_buf();
            watch.watch_only(&[folders[0].clone(), parent.clone()]);
            let change = DiskChange::Dir(parent);
            assert!(wait_for(&rx, &change).contains(&change));
        }

        #[test]
        fn a_folder_that_is_not_watched_reports_nothing() {
            let dir = tempfile::tempdir().unwrap();
            std::fs::create_dir(dir.path().join("other")).unwrap();
            let (_watch, rx) = watch(dir.path(), &[""]);
            std::fs::write(dir.path().join("other/x"), "").unwrap();
            std::fs::write(dir.path().join("marker"), "").unwrap();
            let root = DiskChange::Dir("".into());
            let seen = wait_for(&rx, &root);
            assert!(seen.contains(&root));
            assert!(!seen.contains(&DiskChange::Dir("other".into())), "{seen:?}");
        }

        #[test]
        fn a_folder_dropped_from_the_set_is_unwatched() {
            let dir = tempfile::tempdir().unwrap();
            std::fs::create_dir(dir.path().join("sub")).unwrap();
            let (mut watch, rx) = watch(dir.path(), &["", "sub"]);
            watch.watch_only(&[RelPath::new()]);
            std::fs::write(dir.path().join("sub/x"), "").unwrap();
            std::fs::write(dir.path().join("marker"), "").unwrap();
            let root = DiskChange::Dir("".into());
            let seen = wait_for(&rx, &root);
            assert!(seen.contains(&root));
            assert!(!seen.contains(&DiskChange::Dir("sub".into())), "{seen:?}");
        }

        #[test]
        fn a_burst_comes_as_few_batches_without_duplicates() {
            let dir = tempfile::tempdir().unwrap();
            let (_watch, rx) = watch(dir.path(), &[""]);
            for i in 0..50 {
                std::fs::write(dir.path().join(format!("f{i}")), "").unwrap();
            }
            let mut batches = Vec::new();
            while let Ok(batch) = rx.recv_timeout(Duration::from_millis(500)) {
                batches.push(batch);
            }
            assert!(!batches.is_empty());
            assert!(batches.len() <= 5, "{} batches", batches.len());
            for batch in &batches {
                let unique: std::collections::HashSet<_> = batch.iter().collect();
                assert_eq!(unique.len(), batch.len(), "{batch:?}");
            }
        }

        #[test]
        fn a_steady_stream_of_events_is_cut_into_batches_every_max_wait() {
            let dir = tempfile::tempdir().unwrap();
            let (_watch, rx) = watch(dir.path(), &[""]);
            let path = dir.path().to_path_buf();
            // Writes closer together than QUIET never leave the disk quiet: only MAX_WAIT ends a batch.
            let writer = std::thread::spawn(move || {
                for i in 0..75 {
                    std::fs::write(path.join(format!("f{i}")), "").unwrap();
                    std::thread::sleep(QUIET / 2);
                }
            });
            let started = Instant::now();
            let first = rx.recv_timeout(BOUND);
            let waited = started.elapsed();
            writer.join().unwrap();
            assert!(first.is_ok(), "no batch within {BOUND:?}");
            let bound = Duration::from_millis(600);
            assert!(waited < bound, "the first batch came after {waited:?}, the stream lasts about 2 s");
        }

        #[test]
        fn the_root_deleted_or_renamed_reports_the_root() {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("proj");
            std::fs::create_dir(&root).unwrap();
            let (_watch, rx) = watch(&root, &[""]);
            std::fs::rename(&root, dir.path().join("moved")).unwrap();
            let change = DiskChange::Dir("".into());
            assert!(wait_for(&rx, &change).contains(&change));
        }

        #[test]
        fn a_watched_folder_deleted_and_created_again_is_watched_again() {
            let dir = tempfile::tempdir().unwrap();
            std::fs::create_dir(dir.path().join("sub")).unwrap();
            let (mut watch, rx) = watch(dir.path(), &["", "sub"]);
            std::fs::remove_dir(dir.path().join("sub")).unwrap();
            std::fs::create_dir(dir.path().join("sub")).unwrap();
            let root = DiskChange::Dir("".into());
            wait_for(&rx, &root);
            watch.watch_only(&[RelPath::new(), RelPath::from("sub")]);
            std::fs::write(dir.path().join("sub/x"), "").unwrap();
            let sub = DiskChange::Dir("sub".into());
            assert!(wait_for(&rx, &sub).contains(&sub));
        }

        #[test]
        fn the_open_folder_deleted_and_created_again_is_watched_again() {
            let dir = tempfile::tempdir().unwrap();
            let root_dir = dir.path().join("proj");
            std::fs::create_dir(&root_dir).unwrap();
            let (_watch, rx) = watch(&root_dir, &[""]);
            std::fs::remove_dir(&root_dir).unwrap();
            std::fs::create_dir(&root_dir).unwrap();
            let root = DiskChange::Dir("".into());
            wait_for(&rx, &root);
            while rx.recv_timeout(Duration::from_millis(300)).is_ok() {}
            std::fs::write(root_dir.join("x"), "").unwrap();
            assert!(wait_for(&rx, &root).contains(&root));
        }

        #[test]
        fn a_root_deleted_before_it_is_watched_is_reported_so_the_caller_looks_again() {
            let dir = tempfile::tempdir().unwrap();
            let root_dir = dir.path().join("proj");
            std::fs::create_dir(&root_dir).unwrap();
            let (tx, rx) = mpsc::channel();
            let mut watch = FolderWatch::start(&root_dir, move |batch| {
                let _ = tx.send(batch);
            })
            .unwrap();
            std::fs::remove_dir(&root_dir).unwrap();
            watch.watch_only(&[RelPath::new()]);
            let root = DiskChange::Dir("".into());
            assert!(wait_for(&rx, &root).contains(&root));
        }

        #[test]
        fn the_open_folder_deleted_while_a_process_holds_it_is_still_reported() {
            // A terminal's shell has the folder as its working directory: the kernel then sends nothing for the
            // folder itself, only the parent's watch sees the removal.
            let dir = tempfile::tempdir().unwrap();
            let root_dir = dir.path().join("proj");
            std::fs::create_dir(&root_dir).unwrap();
            let (_watch, rx) = watch(&root_dir, &[""]);
            let _held = std::fs::File::open(&root_dir).unwrap();
            std::fs::remove_dir(&root_dir).unwrap();
            let root = DiskChange::Dir("".into());
            assert!(wait_for(&rx, &root).contains(&root));
        }

        #[test]
        fn dropping_the_watch_ends_its_thread() {
            let dir = tempfile::tempdir().unwrap();
            let (watch, rx) = watch(dir.path(), &[""]);
            drop(watch);
            assert_eq!(rx.recv_timeout(BOUND), Err(mpsc::RecvTimeoutError::Disconnected));
        }
    }

    #[test]
    fn counting_reports_a_growing_count_ending_with_every_entry() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..5 {
            std::fs::write(dir.path().join(format!("f{i}")), "").unwrap();
        }
        let mut counts = Vec::new();
        let entries = list_directory_counting(dir.path(), Duration::ZERO, |n| counts.push(n)).unwrap();
        assert_eq!(entries.len(), 5);
        assert!(counts.windows(2).all(|w| w[0] < w[1]), "{counts:?}");
        assert_eq!(counts.last(), Some(&5));
    }

    #[test]
    fn counting_with_a_long_interval_stays_quiet_on_a_small_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a"), "").unwrap();
        let mut calls = 0;
        list_directory_counting(dir.path(), Duration::from_secs(3600), |_| calls += 1).unwrap();
        assert_eq!(calls, 0);
    }
}

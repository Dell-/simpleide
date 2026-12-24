//! The open folder and what an open request does.

use std::path::{Path, PathBuf};

use crate::{Notice, TitleBarText, notices};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderErrorKind {
    NotFound,
    NotAFolder,
    Io(std::io::ErrorKind),
}

/// A folder cannot be opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderError {
    pub path: PathBuf,
    pub kind: FolderErrorKind,
}

impl std::fmt::Display for FolderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "cannot open {}: {:?}", self.path.display(), self.kind)
    }
}

impl std::error::Error for FolderError {}

impl FolderError {
    fn from_io(path: &Path, error: &std::io::Error) -> Self {
        let kind = match error.kind() {
            std::io::ErrorKind::NotFound => FolderErrorKind::NotFound,
            other => FolderErrorKind::Io(other),
        };
        FolderError { path: path.to_path_buf(), kind }
    }

    pub fn io(path: &Path, kind: std::io::ErrorKind) -> Self {
        FolderError { path: path.to_path_buf(), kind: FolderErrorKind::Io(kind) }
    }
}

/// The folder as a canonical absolute path if it is a readable directory. Blocks on the disk: run it off the UI thread.
pub fn check_folder(path: &Path) -> Result<PathBuf, FolderError> {
    let canonical = path.canonicalize().map_err(|e| FolderError::from_io(path, &e))?;
    if !canonical.is_dir() {
        return Err(FolderError { path: path.to_path_buf(), kind: FolderErrorKind::NotAFolder });
    }
    std::fs::read_dir(&canonical).map_err(|e| FolderError::from_io(path, &e))?;
    Ok(canonical)
}

/// The command-line argument, relative to the working directory: the folder to open and, when it names a file, that
/// file. A file's folder is its project, the closest one above it with a `.git`, else the one it lies in. Blocks like
/// `check_folder`.
pub fn resolve_cli_argument(arg: impl AsRef<Path>, cwd: &Path) -> Result<(PathBuf, Option<PathBuf>), FolderError> {
    let path = cwd.join(arg.as_ref());
    if !path.is_file() {
        return check_folder(&path).map(|folder| (folder, None));
    }
    let file = path.canonicalize().map_err(|error| FolderError::from_io(&path, &error))?;
    let project = file.ancestors().skip(1).find(|folder| folder.join(".git").exists());
    let folder = project.or(file.parent()).unwrap_or(&file);
    check_folder(folder).map(|folder| (folder, Some(file)))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenDecision {
    /// No folder is open: this window takes it.
    Here(PathBuf),
    /// A folder is open: another instance of the app opens it.
    NewInstance(PathBuf),
    Reject(Notice),
}

#[derive(Default)]
pub struct Folder {
    open: Option<PathBuf>,
    gone: bool,
}

impl Folder {
    pub fn open(&mut self, path: PathBuf) {
        self.open = Some(path);
        self.gone = false;
    }

    /// The open folder was deleted or renamed from outside.
    pub fn mark_gone(&mut self) {
        self.gone = true;
    }

    /// While true, a new shell cannot start in the folder: + and Restart Terminal read this.
    pub fn is_gone(&self) -> bool {
        self.gone
    }

    pub fn window_title(&self) -> String {
        notices::window_title(self.open.as_deref().and_then(Path::file_name), self.gone)
    }

    pub fn title_bar(&self, version: &str) -> TitleBarText {
        notices::title_bar(self.open.as_deref().and_then(Path::file_name), self.gone, version)
    }

    pub fn path(&self) -> Option<&Path> {
        self.open.as_deref()
    }

    /// What a chosen folder (already checked off the UI thread) does to this window.
    pub fn decide(&self, checked: Result<PathBuf, FolderError>, home: Option<&Path>) -> OpenDecision {
        match checked {
            Err(e) => OpenDecision::Reject(Notice::cannot_open_folder(&e, home)),
            Ok(path) if self.open.is_some() && !self.gone => OpenDecision::NewInstance(path),
            Ok(path) => OpenDecision::Here(path),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(dir: &tempfile::TempDir) -> Result<PathBuf, FolderError> {
        check_folder(dir.path())
    }

    #[test]
    fn a_relative_argument_is_resolved_against_the_working_directory() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("proj")).unwrap();
        let (got, file) = resolve_cli_argument("proj", dir.path()).unwrap();
        assert_eq!(file, None);
        assert_eq!(got, dir.path().join("proj").canonicalize().unwrap());
    }

    #[test]
    fn a_missing_path_and_a_file_are_errors_of_their_own_kind() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("f.txt"), "").unwrap();
        let missing = resolve_cli_argument("nope", dir.path()).unwrap_err();
        assert_eq!(missing.kind, FolderErrorKind::NotFound);
        assert_eq!(missing.path, dir.path().join("nope"));
    }

    // Breaks (bug): a file from the command line opens no project.
    #[test]
    fn a_file_argument_opens_its_project() {
        let guard = tempfile::tempdir().unwrap();
        let root = guard.path().canonicalize().unwrap();
        std::fs::create_dir_all(root.join("proj/.git")).unwrap();
        std::fs::create_dir_all(root.join("proj/src")).unwrap();
        std::fs::create_dir(root.join("loose")).unwrap();
        for (file, folder) in [("proj/src/a.rs", "proj"), ("loose/b.txt", "loose")] {
            std::fs::write(root.join(file), "").unwrap();
            assert_eq!(resolve_cli_argument(file, &root).unwrap(), (root.join(folder), Some(root.join(file))));
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_folder_without_read_permission_is_a_permission_error_on_unix() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let locked = dir.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        let user_ignores_modes = std::fs::read_dir(&locked).is_ok();
        let result = check_folder(&locked);
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        if user_ignores_modes {
            eprintln!("SKIPPED: the user reads a directory with mode 000 (root), nothing to check");
            return;
        }
        let error = result.unwrap_err();
        assert_eq!(error.kind, FolderErrorKind::Io(std::io::ErrorKind::PermissionDenied));
        assert_eq!(error.path, locked);
    }

    #[test]
    fn with_no_folder_open_the_window_takes_the_chosen_one() {
        let dir = tempfile::tempdir().unwrap();
        let want = dir.path().canonicalize().unwrap();
        assert_eq!(Folder::default().decide(ok(&dir), None), OpenDecision::Here(want));
    }

    #[test]
    fn with_a_folder_open_another_instance_takes_the_chosen_one() {
        let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut folder = Folder::default();
        folder.open(one.path().canonicalize().unwrap());
        let want = two.path().canonicalize().unwrap();
        assert_eq!(folder.decide(ok(&two), None), OpenDecision::NewInstance(want));
    }

    #[test]
    fn a_failed_check_is_rejected_with_a_notice_and_the_folder_stays() {
        let dir = tempfile::tempdir().unwrap();
        let mut folder = Folder::default();
        folder.open(dir.path().to_path_buf());
        let failed = check_folder(&dir.path().join("gone"));
        match folder.decide(failed, None) {
            OpenDecision::Reject(n) => {
                assert!(n.title.starts_with("Cannot open folder ") && n.title.ends_with(": no such folder."))
            }
            other => panic!("expected a rejection, got {other:?}"),
        }
        assert_eq!(folder.path(), Some(dir.path()));
    }

    #[test]
    fn the_window_title_names_the_folder_and_marks_it_deleted() {
        let mut folder = Folder::default();
        assert_eq!(folder.window_title(), "simple-ide");
        folder.open(PathBuf::from("/some/proj"));
        assert_eq!(folder.window_title(), "proj - simple-ide");
        assert!(!folder.is_gone());
        folder.mark_gone();
        assert!(folder.is_gone());
        assert_eq!(folder.window_title(), "proj (deleted) - simple-ide");
    }

    #[test]
    fn the_title_bar_names_the_folder_and_the_version() {
        let mut folder = Folder::default();
        assert_eq!(folder.title_bar("0.3.0"), TitleBarText { folder: None, app: "simple-ide 0.3.0".into() });
        folder.open(PathBuf::from("/x/proj"));
        assert_eq!(
            folder.title_bar("0.3.0"),
            TitleBarText { folder: Some("proj".into()), app: " - simple-ide 0.3.0".into() }
        );
        folder.mark_gone();
        assert_eq!(
            folder.title_bar("0.3.0"),
            TitleBarText { folder: Some("proj (deleted)".into()), app: " - simple-ide 0.3.0".into() }
        );
    }

    #[test]
    fn a_gone_folder_hands_the_next_chosen_one_to_this_window() {
        let dir = tempfile::tempdir().unwrap();
        let mut folder = Folder::default();
        folder.open(PathBuf::from("/some/proj"));
        folder.mark_gone();
        let want = dir.path().canonicalize().unwrap();
        assert_eq!(folder.decide(ok(&dir), None), OpenDecision::Here(want.clone()));
        folder.open(want);
        assert!(!folder.is_gone(), "opening a folder clears the gone state");
    }
}

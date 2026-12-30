//! The components file on a disk, with scratch folders only.

use std::fs;
use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use workbench::components_file::{self, FileError, MAX_BYTES};

fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

/// Stands for the format's reader: any text but one that starts with `bad`.
fn parse(bytes: &[u8]) -> Result<String, String> {
    let text = String::from_utf8_lossy(bytes).into_owned();
    if text.starts_with("bad") { Err("not understood".into()) } else { Ok(text) }
}

fn read(home: &Path) -> Result<String, FileError> {
    components_file::read(home, parse)
}

fn append(home: &Path, line: &str) -> Result<Option<std::path::PathBuf>, FileError> {
    components_file::change(home, deadline(), parse, |text| text + line)
}

/// What was set aside: the paths of every file or link kept beside the components file.
fn set_aside(home: &Path) -> Vec<std::path::PathBuf> {
    fs::read_dir(home)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.file_name().unwrap().to_string_lossy().starts_with("components.unreadable-"))
        .collect()
}

// Break (bug): a missing file is an error, or reading it makes one.
#[test]
fn no_file_reads_as_no_bytes_and_a_read_makes_none() {
    let home = tempfile::tempdir().unwrap();
    assert_eq!(read(home.path()), Ok(String::new()));
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
}

// Break (bug): a change starts from nothing instead of what the file holds.
#[test]
fn a_change_starts_from_what_the_file_holds() {
    let home = tempfile::tempdir().unwrap();
    assert_eq!(components_file::path(home.path()), home.path().join("components"));
    append(home.path(), "a\n").unwrap();
    append(home.path(), "b\n").unwrap();
    assert_eq!(read(home.path()).unwrap(), "a\nb\n");
}

// Break (bug): two windows that switch at once both start from the old file, and one switch is lost.
#[test]
fn two_changes_at_once_both_land() {
    let home = tempfile::tempdir().unwrap();
    let (inside, entered) = mpsc::channel();
    let (done, second_done) = mpsc::channel::<()>();
    let folder = home.path();
    thread::scope(|scope| {
        scope.spawn(move || {
            components_file::change(folder, deadline(), parse, |text| {
                inside.send(()).unwrap();
                // Without a lock the other change finishes now and this one then writes over it.
                let _ = second_done.recv_timeout(Duration::from_millis(300));
                text + "a\n"
            })
            .unwrap();
        });
        entered.recv_timeout(Duration::from_secs(5)).expect("the first change reads");
        append(home.path(), "b\n").unwrap();
        let _ = done.send(());
    });
    assert_eq!(read(home.path()).unwrap(), "a\nb\n");
}

#[cfg(unix)]
#[test]
fn the_file_and_its_folder_are_the_users_alone() {
    use std::os::unix::fs::PermissionsExt;
    let scratch = tempfile::tempdir().unwrap();
    let home = scratch.path().join(".simple-ide");
    append(&home, "a\n").unwrap();
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&home), 0o700);
    assert_eq!(mode(&components_file::path(&home)), 0o600);
}

// Break (bug): a read touches a file it cannot read, or a change destroys it or stays refused for ever.
#[test]
fn an_unreadable_file_stays_at_a_read_and_is_set_aside_at_a_change() {
    let mut too_large = vec![b'#'; usize::try_from(MAX_BYTES).unwrap()];
    too_large.push(b'\n');
    for (name, bytes) in [("refused by the reader", b"bad\n".to_vec()), ("too large", too_large)] {
        let home = tempfile::tempdir().unwrap();
        let file = components_file::path(home.path());
        fs::write(&file, &bytes).unwrap();
        assert_eq!(read(home.path()).map_err(|error| error.path), Err(file.clone()), "{name}");
        assert!(fs::read(&file).unwrap() == bytes, "{name}: a read changed the file");
        let named = append(home.path(), "b\n").unwrap();
        assert_eq!(read(home.path()).unwrap(), "b\n", "{name}");
        let kept = set_aside(home.path());
        assert_eq!(named.as_ref(), kept.first(), "{name}: the kept file is named");
        assert!(kept.len() == 1 && fs::read(&kept[0]).unwrap() == bytes, "{name}: {kept:?}");
    }
}

// Break (bug): a link put where the file stands is read, or written through to its target.
#[cfg(unix)]
#[test]
fn a_link_in_the_files_place_is_not_followed() {
    let home = tempfile::tempdir().unwrap();
    let target = home.path().join("elsewhere");
    fs::write(&target, "a\n").unwrap();
    let file = components_file::path(home.path());
    std::os::unix::fs::symlink(&target, &file).unwrap();
    assert!(read(home.path()).is_err());
    append(home.path(), "b\n").unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(), "a\n");
    assert_eq!(read(home.path()).unwrap(), "b\n");
    assert!(fs::symlink_metadata(&set_aside(home.path())[0]).unwrap().is_symlink());
}

// Break (bug): a failure of the system that may pass is taken for a file nobody can read, and the choices in it are
// set aside.
#[cfg(unix)]
#[test]
fn a_file_the_system_does_not_give_stays_where_it_is() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let file = components_file::path(home.path());
    fs::write(&file, "a\n").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(&file).is_ok() {
        eprintln!("skipped: this user reads a file without read rights");
        return;
    }
    assert!(append(home.path(), "b\n").is_err());
    assert!(set_aside(home.path()).is_empty());
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(read(home.path()).unwrap(), "a\n");
}

// Break (bug): a change writes a file that the next read refuses, and the next switch then drops every choice.
#[test]
fn a_change_that_would_grow_over_the_limit_is_not_written() {
    let home = tempfile::tempdir().unwrap();
    let file = components_file::path(home.path());
    let almost = vec![b'#'; usize::try_from(MAX_BYTES).unwrap() - 1];
    fs::write(&file, &almost).unwrap();
    assert!(append(home.path(), "b\n").is_err());
    assert!(fs::read(&file).unwrap() == almost, "the file was changed");
}

// Break (bug): a change that cannot be saved reads as saved.
#[test]
fn a_change_where_nothing_can_be_written_is_an_error() {
    let scratch = tempfile::tempdir().unwrap();
    let home = scratch.path().join("home");
    fs::write(&home, "a file where the folder should be").unwrap();
    assert_eq!(append(&home, "b\n").map_err(|error| error.path), Err(components_file::path(&home)));
    assert_eq!(fs::read_to_string(&home).unwrap(), "a file where the folder should be");
}

// Break (bug): the process ends between setting the old file aside and writing the new one, and the next launch finds
// none and says nothing.
#[cfg(unix)]
#[test]
fn a_change_cut_while_it_writes_leaves_a_file_in_place() {
    use std::os::unix::process::ExitStatusExt as _;
    use std::process::{Command, Stdio};

    const CUT_HOME: &str = "CUT_HOME";
    if let Some(home) = std::env::var_os(CUT_HOME) {
        let _ = append(Path::new(&home), "b\n");
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let file = components_file::path(home.path());
    fs::write(&file, "bad\n").unwrap();
    // No file may grow: the first byte written to one ends the process.
    let this = "exec \"$0\" --exact a_change_cut_while_it_writes_leaves_a_file_in_place";
    let cut = Command::new("sh")
        .args(["-c", &format!("ulimit -c 0 && ulimit -f 0 && {this}")])
        .arg(std::env::current_exe().unwrap())
        .env(CUT_HOME, home.path())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(cut.signal().is_some(), "{cut}");
    assert_eq!(fs::read_to_string(&file).unwrap(), "bad\n");
}

// Break (bug): a file set aside for a switch that is then not saved: the next launch finds none and says nothing.
#[test]
fn a_change_that_fails_after_the_file_was_set_aside_leaves_it_in_place() {
    let home = tempfile::tempdir().unwrap();
    let file = components_file::path(home.path());
    fs::write(&file, "bad\n").unwrap();
    // A folder in the place of the file that is written first.
    fs::create_dir(file.with_extension(format!("{}.new", std::process::id()))).unwrap();
    assert!(append(home.path(), "b\n").is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "bad\n");
    assert!(set_aside(home.path()).is_empty());
}

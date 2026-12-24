use std::ffi::OsString;
use std::path::Path;

use workbench::places::Places;

// Break (bug): use XDG state as the app home, or create the directory with permissions for other users.
#[cfg(unix)]
#[test]
fn app_home_is_private_and_rooted_in_the_injected_home() {
    use std::os::unix::fs::PermissionsExt;

    let home = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let facts = |name: &str| match name {
        "HOME" => Some(home.path().as_os_str().to_owned()),
        "XDG_STATE_HOME" => Some(state.path().as_os_str().to_owned()),
        _ => None,
    };
    let path = Places::prepare_app_home(&facts).expect("absolute writable HOME");
    assert_eq!(path, home.path().join(".simple-ide"));
    assert!(path.is_dir());
    assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(state.path().read_dir().unwrap().count(), 0);
}

// Break (bug): chmod or replace an existing app directory while preparing another launch.
#[cfg(unix)]
#[test]
fn app_home_preserves_an_existing_directory_and_its_mode() {
    use std::os::unix::fs::PermissionsExt;

    let home = tempfile::tempdir().unwrap();
    let existing = home.path().join(".simple-ide");
    std::fs::create_dir(&existing).unwrap();
    std::fs::set_permissions(&existing, std::fs::Permissions::from_mode(0o750)).unwrap();
    let marker = existing.join("marker");
    std::fs::write(&marker, "existing data").unwrap();
    let facts = |name: &str| (name == "HOME").then(|| home.path().as_os_str().to_owned());
    assert_eq!(Places::prepare_app_home(&facts).unwrap(), existing);
    assert_eq!(existing.metadata().unwrap().permissions().mode() & 0o777, 0o750);
    assert_eq!(std::fs::read_to_string(marker).unwrap(), "existing data");
}

// Break (bug): fall back to the current directory, XDG state or ambient HOME when the injected HOME is unusable.
#[test]
fn app_home_rejects_absent_and_relative_home_even_with_xdg_state() {
    let state = tempfile::tempdir().unwrap();
    for home in [None, Some(Path::new("relative-home").as_os_str().to_owned())] {
        let facts = |name: &str| match name {
            "HOME" => home.clone(),
            "XDG_STATE_HOME" => Some(state.path().as_os_str().to_owned()),
            _ => None,
        };
        assert!(Places::prepare_app_home(&facts).is_err());
    }
    assert_eq!(state.path().read_dir().unwrap().count(), 0);
}

// Break (bug): treat an existing non-directory as prepared or overwrite it to recover.
#[test]
fn app_home_reports_a_file_at_the_directory_path() {
    let home = tempfile::tempdir().unwrap();
    let occupied = home.path().join(".simple-ide");
    std::fs::write(&occupied, b"keep").unwrap();
    let facts = |name: &str| (name == "HOME").then(|| OsString::from(home.path()));
    assert!(Places::prepare_app_home(&facts).is_err());
    assert_eq!(std::fs::read(&occupied).unwrap(), b"keep");
}

//! An update while the old terminal host runs, on a real Windows.
#![cfg(windows)]

mod fake;

use std::fs;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;

use fake::{HELPER, Running, compile, file, soon, v, version_of};
use update::{Install, InstallError, install_build, scan};

const PROGRAM: &str = "simple-ide";
const FILE_SHARE_READ_AND_WRITE: u32 = 3;

/// `version` of the program and its helper in `updates/`.
fn publish(install: &Install, version: &str) {
    let updates = install.updates();
    fs::create_dir_all(&updates).unwrap();
    let put = |role: &str, name: &str| {
        let built = compile(&updates, role, name, version);
        let size = fs::metadata(&built).unwrap().len();
        fs::rename(built, updates.join(format!("{name}-{version}"))).unwrap();
        size
    };
    let (size, helper) = (put("app", PROGRAM), put("helper", HELPER));
    let head = format!("format = 1\nversion = {version}\nbinary = {PROGRAM}-{version}\nsize = {size}\n");
    let text = format!("{head}helper = {HELPER} {helper}\nnote = New\n");
    fs::write(updates.join(format!("{PROGRAM}-{version}.2.manifest")), text).unwrap();
}

/// 0.8.0 with its helper in `home`, described, and 0.9.0 published for it.
fn installed_with_a_release(home: &Path) -> Install {
    let program = compile(home, "app", PROGRAM, "0.8.0");
    compile(home, "helper", HELPER, "0.8.0");
    let install = Install::beside(&program).expect("a folder of our own");
    install.adopt(v("0.8.0"), &[HELPER], soon());
    assert_eq!(scan(&install).installed, Some(v("0.8.0")));
    publish(&install, "0.9.0");
    install
}

fn assert_both_answer(install: &Install, version: &str) {
    assert_eq!(version_of(&install.binary()), format!("{PROGRAM} {version}"));
    assert_eq!(version_of(&file(install.dir(), HELPER)), format!("{HELPER} {version}"));
}

/// The names that an install gave to the old helper and that are still there.
fn old_names_of_the_helper(install: &Install) -> Vec<String> {
    let folders = [install.dir(), install.state()];
    let names = folders.into_iter().flat_map(|folder| fs::read_dir(folder).unwrap());
    let names = names.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    names.filter(|name| name.starts_with(&format!(".{HELPER}")) && !name.ends_with(".previous")).collect()
}

/// Bug: the update ends the running host with its shells, fails over it, or its old file stays for good.
#[test]
fn a_running_helper_lives_through_an_update_and_its_old_file_goes_at_a_later_start() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    fs::create_dir(&home).unwrap();
    let install = installed_with_a_release(&home);
    let mut helper = Running::hold(&file(&home, HELPER), &dir.path().join("ready"));

    let update = || install_build(&install, &scan(&install).newest.expect("the release is offered"), soon()).unwrap();

    update();
    assert_both_answer(&install, "0.9.0");
    // The second update drops the previous build, which is the file the old host runs from.
    publish(&install, "0.9.1");
    update();

    assert_both_answer(&install, "0.9.1");
    assert_eq!(helper.0.try_wait().unwrap(), None, "the old host runs on");
    assert_ne!(old_names_of_the_helper(&install), Vec::<String>::new(), "a running program keeps a name");
    drop(helper);
    install.adopt(v("0.9.1"), &[HELPER], soon());
    assert_eq!(old_names_of_the_helper(&install), Vec::<String>::new());
}

/// Bug: a file that cannot be renamed into place leaves no helper, or a helper of another build than the program.
#[test]
fn a_failed_second_rename_puts_the_old_helper_back_under_its_name() {
    // The helper goes in first: its own second rename, then the program's after the helper is in.
    for held in [HELPER, PROGRAM] {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        fs::create_dir(&home).unwrap();
        let install = installed_with_a_release(&home);
        let mut helper = Running::hold(&file(&home, HELPER), &dir.path().join("ready"));
        let build = scan(&install).newest.expect("the release is offered");
        // The copy that the install makes and renames into place, held so that it can be written and not renamed.
        let staged = file(install.state(), &format!(".{held}.new-{}", std::process::id()));
        fs::write(&staged, "").unwrap();
        let hold = fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ_AND_WRITE).open(&staged).unwrap();

        let error = install_build(&install, &build, soon()).unwrap_err();

        let refused = file(install.dir(), held);
        assert!(matches!(&error, InstallError::Write { path, .. } if *path == refused), "{held}: {error}");
        assert_both_answer(&install, "0.8.0");
        assert_eq!(helper.0.try_wait().unwrap(), None, "{held}: the old host runs on");
        drop(hold);
    }
}

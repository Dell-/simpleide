//! `install_build` with helpers: every copy is checked before the first rename, the previous files describe one build,
//! and a failed install leaves every file as it was.
#![cfg(unix)]

mod common;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use common::{
    HELPER, app, dot_files, helper, install_old, install_with, manifest_text, newest, publish_with, script, serial,
    snapshot, write_file,
};
use update::{Install, InstallError, install_build};

fn in_a_while() -> Instant {
    Instant::now() + Duration::from_secs(10)
}

fn empty() -> (tempfile::TempDir, Install) {
    let dir = tempfile::tempdir().unwrap();
    let install = Install::at(dir.path().join("D"));
    (dir, install)
}

/// `D` with program and helper of 0.2.0 installed.
fn installed_with_helper() -> (tempfile::TempDir, Install) {
    let (dir, install) = empty();
    install_with(&install, &app("0.2.0", "exit 0"), "0.2.0", &[(HELPER, &helper("0.2.0"))]);
    (dir, install)
}

fn publish_good(install: &Install, version: &str) {
    publish_with(install, version, &app(version, "exit 0"), &[(HELPER, &helper(version))]);
}

fn read(path: PathBuf) -> String {
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn file(install: &Install, name: &str) -> PathBuf {
    install.dir().join(name)
}

const PREVIOUS_HELPER: &str = "simple-ide-terminal-host.previous";

/// Bug: a failed check of the helper leaves the new program beside the old helper.
#[test]
fn a_helper_that_fails_its_check_leaves_the_folder_byte_for_byte() {
    let _serial = serial();
    let cases = [
        ("prints another version", helper("0.3.0")),
        ("ends with a failure", script("exit 1")),
        ("cannot be started", "#!/no/such/shell\n".to_string()),
        ("never answers", script("exec sleep 30")),
    ];
    for (case, content) in cases {
        let (_dir, install) = installed_with_helper();
        publish_with(&install, "0.3.1", &app("0.3.1", "exit 0"), &[(HELPER, &content)]);
        let before = snapshot(install.dir());
        let build = newest(&install);
        let hangs = case == "never answers";
        let started = Instant::now();
        let deadline = if hangs { started + Duration::from_secs(1) } else { in_a_while() };

        let result = install_build(&install, &build, deadline);

        if hangs {
            assert_eq!(result, Err(InstallError::Timeout), "{case}");
            assert!(started.elapsed() < Duration::from_secs(5), "{case}: {:?}", started.elapsed());
        } else {
            assert!(matches!(result, Err(InstallError::Check(_))), "{case}: {result:?}");
        }
        assert_eq!(snapshot(install.dir()), before, "{case}");
    }
}

/// Bug: the helper list and files of an earlier scan are trusted at install time.
#[test]
fn the_helpers_are_read_and_checked_again_at_the_install() {
    let _serial = serial();
    type Change = fn(&Install);
    let changes: [(&str, Change); 3] = [
        ("the manifest gained a helper whose file is absent", |install| {
            let program = app("0.3.1", "exit 0");
            let text = manifest_text("0.3.1", "simple-ide-0.3.1", program.len(), &[("simple-ide-more", 3)]);
            fs::write(install.updates().join("simple-ide-0.3.1.manifest"), text).unwrap();
        }),
        ("the helper grew", |install| {
            let longer = helper("0.3.1") + "# longer\n";
            write_file(&install.updates().join(format!("{HELPER}-0.3.1")), &longer, 0o755);
        }),
        ("the helper became a link", |install| {
            let source = install.updates().join(format!("{HELPER}-0.3.1"));
            let elsewhere = install.updates().join("elsewhere");
            fs::rename(&source, &elsewhere).unwrap();
            symlink(&elsewhere, &source).unwrap();
        }),
    ];
    for (case, change) in changes {
        let (_dir, install) = installed_with_helper();
        publish_good(&install, "0.3.1");
        let build = newest(&install);
        let before = snapshot(install.dir());
        change(&install);

        let result = install_build(&install, &build, in_a_while());

        assert!(matches!(result, Err(InstallError::Check(_))), "{case}: {result:?}");
        assert_eq!(snapshot(install.dir()), before, "{case}");
    }
}

/// Bug: the previous helper is lost, so a put-back runs a new host protocol with an old program.
#[test]
fn an_install_puts_the_helper_beside_the_program_and_keeps_the_previous_pair() {
    let _serial = serial();
    let (_dir, install) = installed_with_helper();

    for (from, to) in [("0.2.0", "0.3.1"), ("0.3.1", "0.4.0")] {
        publish_good(&install, to);
        let manifest_before = read(install.manifest());
        install_build(&install, &newest(&install), in_a_while()).unwrap();

        assert_eq!(read(file(&install, HELPER)), helper(to));
        assert_eq!(fs::metadata(file(&install, HELPER)).unwrap().permissions().mode() & 0o7777, 0o755);
        assert_eq!(read(install.binary()), app(to, "exit 0"));
        assert_eq!(read(file(&install, PREVIOUS_HELPER)), helper(from));
        assert_eq!(read(install.previous()), app(from, "exit 0"));
        assert_eq!(read(file(&install, "manifest.previous")), manifest_before);
        let manifest = read(install.manifest());
        for line in [format!("helper = {HELPER} {}", helper(to).len()), "keeps = terminal 1".into()] {
            assert!(manifest.lines().any(|found| found == line), "no `{line}` in {manifest}");
        }
        assert_eq!(dot_files(install.dir()), Vec::<PathBuf>::new());
    }
    assert_eq!(install.helper(HELPER), file(&install, HELPER));
    assert_eq!(install.previous_helper(HELPER), file(&install, PREVIOUS_HELPER));
}

/// Bug: the first update of an app that came through an old app (no helper, no line) invents a previous helper, one
/// that never was a previous build's.
#[test]
fn over_an_install_without_a_helper_it_arrives_with_no_previous_one() {
    let _serial = serial();
    let (_dir, install) = empty();
    install_old(&install, "0.2.0");
    publish_good(&install, "0.3.1");

    install_build(&install, &newest(&install), in_a_while()).unwrap();

    assert_eq!(read(file(&install, HELPER)), helper("0.3.1"));
    assert!(!file(&install, PREVIOUS_HELPER).exists());
}

/// An install of an old app: no helper and no `helper` line.
fn old_app(install: &Install) {
    install_old(install, "0.2.0");
}

fn with_helper(install: &Install) {
    install_with(install, &app("0.2.0", "exit 0"), "0.2.0", &[(HELPER, &helper("0.2.0"))]);
}

/// Program and helper without a manifest.
fn without_manifest(install: &Install) {
    with_helper(install);
    fs::remove_file(install.manifest()).unwrap();
}

/// An interrupted install (the new files under the old manifest) over previous files of yet another build.
fn interrupted(install: &Install) {
    install_with(install, &app("0.1.0", "exit 0"), "0.1.0", &[(HELPER, &helper("0.1.0"))]);
    fs::copy(install.binary(), install.previous()).unwrap();
    fs::copy(file(install, HELPER), file(install, PREVIOUS_HELPER)).unwrap();
    fs::copy(install.manifest(), file(install, "manifest.previous")).unwrap();
    with_helper(install);
    write_file(&install.binary(), &app("0.2.5", "exit 0"), 0o755);
    write_file(&file(install, HELPER), &helper("0.2.5"), 0o755);
}

/// Bug: an install that fails at the end leaves the new program beside no manifest, or brings back the build before the
/// previous one, or loses the previous build's files.
#[test]
fn a_manifest_that_cannot_be_written_leaves_every_file_as_it_was() {
    let _serial = serial();
    type State = fn(&Install);
    let states: [(&str, State); 4] = [
        ("an old app's install", old_app),
        ("with a helper", with_helper),
        ("no installed manifest", without_manifest),
        ("interrupted, previous files of another build", interrupted),
    ];
    for (case, state) in states {
        let (_dir, install) = empty();
        state(&install);
        publish_good(&install, "0.3.1");
        // The temporary name `install_build` writes the manifest under: a folder there fails the write.
        let blocker = file(&install, &format!(".manifest.new-{}", std::process::id()));
        fs::create_dir_all(blocker.join("x")).unwrap();
        let before = snapshot(install.dir());

        let result = install_build(&install, &newest(&install), in_a_while());

        assert!(matches!(result, Err(InstallError::Write { .. })), "{case}: {result:?}");
        assert_eq!(snapshot(install.dir()), before, "{case}");
    }
}

/// Bug: a half-swapped folder, with helpers of two builds.
#[test]
fn a_rename_that_fails_after_a_helper_went_in_leaves_every_file_as_it_was() {
    let _serial = serial();
    let (_dir, install) = empty();
    let (first, blocked, last) = (HELPER, "simple-ide-blocked", "simple-ide-extra");
    let of = |version: &str, name: &str| helper(version).replace(HELPER, name);
    let old = [(first, of("0.2.0", first)), (last, of("0.2.0", last))];
    let old: Vec<_> = old.iter().map(|(name, content)| (*name, content.as_str())).collect();
    install_with(&install, &app("0.2.0", "exit 0"), "0.2.0", &old);
    let new = [(first, of("0.3.1", first)), (blocked, of("0.3.1", blocked)), (last, of("0.3.1", last))];
    let new: Vec<_> = new.iter().map(|(name, content)| (*name, content.as_str())).collect();
    publish_with(&install, "0.3.1", &app("0.3.1", "exit 0"), &new);
    // A folder that is not empty cannot be renamed over, so the middle helper's rename fails, in either order.
    fs::create_dir_all(file(&install, blocked).join("x")).unwrap();
    let before = snapshot(install.dir());

    let result = install_build(&install, &newest(&install), in_a_while());

    assert!(matches!(result, Err(InstallError::Write { .. })), "{result:?}");
    assert_eq!(snapshot(install.dir()), before);
    assert_eq!(dot_files(install.dir()), Vec::<PathBuf>::new());
}

/// Bug: a put-back restores a helper of a build before the previous one.
#[test]
fn a_previous_helper_that_no_installed_manifest_names_is_removed() {
    let _serial = serial();
    let (_dir, install) = empty();
    install_old(&install, "0.2.0");
    let stray = file(&install, PREVIOUS_HELPER);
    write_file(&stray, &helper("0.1.0"), 0o755);
    publish_good(&install, "0.3.1");

    install_build(&install, &newest(&install), in_a_while()).unwrap();

    assert!(!stray.exists(), "the helper of an older build is still there to be put back");
}

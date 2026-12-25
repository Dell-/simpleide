//! A program that updates itself where it lies (macOS, Windows), with real executables: the release workflow runs this on
//! both systems, because only Windows refuses to replace a running program.

use std::env::consts::{ARCH, EXE_SUFFIX, OS};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::{Duration, Instant};

use update::{Install, PutBack, RestartRequest, Version, fetch_release, install_build, restart, scan, start_detached};

/// Answers `--version`; `hold <file>` makes the file and runs on; with a restart file it does as a new window does, or
/// ends at once when it is a broken build.
const SOURCE: &str = r#"
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args[0].as_str() {
        "--version" => println!("simple-ide VERSION"),
        "hold" => {
            std::fs::write(&args[1], "").unwrap();
            std::thread::sleep(std::time::Duration::from_secs(120));
        }
        _ if BROKEN => std::process::exit(3),
        _ => std::fs::remove_file(&args[1]).unwrap(),
    }
}
"#;

fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(60)
}

fn build(into: &Path, version: &str, broken: bool) -> PathBuf {
    let source = into.join("fake.rs");
    fs::write(&source, SOURCE.replace("VERSION", version).replace("BROKEN", &broken.to_string())).unwrap();
    let program = into.join(format!("simple-ide{EXE_SUFFIX}"));
    let built = Command::new("rustc").arg(&source).arg("-o").arg(&program).current_dir(into).status().unwrap();
    assert!(built.success());
    fs::remove_file(source).unwrap();
    // On Windows the linker leaves the debug information beside the program.
    let _ = fs::remove_file(program.with_extension("pdb"));
    program
}

fn version_of(program: &Path) -> String {
    let answer = Command::new(program).arg("--version").output().unwrap();
    String::from_utf8(answer.stdout).unwrap().trim_end().into()
}

/// Ends the process when a test fails too: Windows cannot remove the folder of a running program.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Unpacked {
    dir: tempfile::TempDir,
    install: Install,
    program: PathBuf,
    window: Running,
}

/// Version 0.8.0 unpacked into a folder and running from there, and a release 0.9.0 fetched for it.
fn running_with_a_release(broken: bool) -> Unpacked {
    let dir = tempfile::tempdir().unwrap();
    let (home, release) = (dir.path().join("home"), dir.path().join("release"));
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&release).unwrap();
    let program = build(&home, "0.8.0", false);
    let ready = dir.path().join("ready");
    let window = Running(Command::new(&program).arg("hold").arg(&ready).spawn().unwrap());
    let deadline = soon();
    while !ready.exists() {
        assert!(Instant::now() < deadline, "the old program did not start");
        sleep(Duration::from_millis(20));
    }
    let install = Install::beside(&program).expect("a folder of our own");
    assert!(install.is_running_copy(&program));
    install.adopt(v("0.8.0"), soon());
    assert_eq!(scan(&install).installed, Some(v("0.8.0")), "the running build is described");

    let new = build(&release, "0.9.0", broken);
    let size = fs::metadata(&new).unwrap().len();
    let serve = |_: Option<&Version>, name: &str, into: &Path| {
        if name == format!("simple-ide-{OS}-{ARCH}.2.manifest") {
            let text = format!("format = 1\nversion = 0.9.0\nbinary = simple-ide-0.9.0\nsize = {size}\nnote = New\n");
            return fs::write(into.join(name), text).is_ok();
        }
        assert_eq!(name, format!("simple-ide-0.9.0-{OS}-{ARCH}.tar.gz"));
        let tar = std::env::var_os("SystemRoot").map_or("tar".into(), |root| Path::new(&root).join("System32/tar.exe"));
        let mut pack = Command::new(tar);
        pack.arg("-czf").arg(into.join(name)).arg("-C").arg(&release).arg(format!("simple-ide{EXE_SUFFIX}"));
        pack.status().unwrap().success()
    };
    assert_eq!(fetch_release(&install, v("0.8.0"), serve), Some(v("0.9.0")));
    let newest = scan(&install).newest.expect("the release is offered");
    install_build(&install, &newest, soon()).unwrap();
    Unpacked { dir, install, program, window }
}

fn restart_from_old(unpacked: &Unpacked) -> Result<(), update::RestartError> {
    let request = RestartRequest { size: None, maximized: false };
    restart(&unpacked.install, &request, Some(unpacked.dir.path()), &v("0.8.0"), &start_detached, soon())
}

/// Bug: the update fails because the program runs, ends it, or fills the user's folder with its own files.
#[test]
fn a_running_program_is_updated_where_it_lies() {
    let mut unpacked = running_with_a_release(false);
    assert_eq!(version_of(&unpacked.program), "simple-ide 0.9.0");
    assert_eq!(unpacked.window.0.try_wait().unwrap(), None, "the old window runs on");
    assert_eq!(scan(&unpacked.install).installed, Some(v("0.9.0")));
    restart_from_old(&unpacked).unwrap();

    // The same window takes the next build too.
    let next = build(unpacked.dir.path(), "0.9.1", false);
    let published = unpacked.install.updates().join("simple-ide-0.9.1");
    fs::rename(next, &published).unwrap();
    let size = fs::metadata(&published).unwrap().len();
    let text = format!("format = 1\nversion = 0.9.1\nbinary = simple-ide-0.9.1\nsize = {size}\n");
    fs::write(unpacked.install.updates().join("simple-ide-0.9.1.2.manifest"), text).unwrap();
    install_build(&unpacked.install, &scan(&unpacked.install).newest.unwrap(), soon()).unwrap();
    assert_eq!(version_of(&unpacked.program), "simple-ide 0.9.1");

    let Unpacked { dir, program, window, .. } = unpacked;
    drop(window);
    let install = Install::beside(&program).unwrap();
    install.adopt(v("0.9.1"), soon());
    let mut names: Vec<_> =
        fs::read_dir(dir.path().join("home")).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    names.sort();
    assert_eq!(names, [".simple-ide", &format!("simple-ide{EXE_SUFFIX}")], "nothing else is left there");
    assert_eq!(fs::read_dir(install.updates()).unwrap().count(), 0, "the installed build is not kept twice");
}

/// Bug: a build that does not start stays, and the user has no program any more.
#[test]
fn a_build_that_does_not_start_gives_way_to_the_old_one() {
    let unpacked = running_with_a_release(true);
    let error = restart_from_old(&unpacked).unwrap_err();
    assert_eq!(error.put_back, PutBack::Done, "{error}");
    assert_eq!(version_of(&unpacked.program), "simple-ide 0.8.0");
    assert_eq!(scan(&unpacked.install).installed, Some(v("0.8.0")));
}

/// Bug: the manifest describes the build from before a program that the user replaced by hand, so that a failed update
/// cannot be undone; or it describes a newer build, which another window installed, as this one.
#[test]
fn the_manifest_follows_a_program_replaced_by_hand_and_no_newer_one() {
    let dir = tempfile::tempdir().unwrap();
    let install = Install::beside(&build(dir.path(), "0.8.0", false)).unwrap();
    install.adopt(v("0.8.0"), soon());
    build(dir.path(), "0.8.1", false);
    install.adopt(v("0.8.0"), soon());
    assert_eq!(scan(&install).installed, Some(v("0.8.0")), "the file is not of 0.8.0 any more: nothing is written");
    install.adopt(v("0.8.1"), soon());
    assert_eq!(scan(&install).installed, Some(v("0.8.1")));
}

/// Bug: a developer's build or a renamed program is overwritten by a release.
#[test]
fn only_a_program_under_its_own_name_outside_cargos_folder_is_updated() {
    let dir = tempfile::tempdir().unwrap();
    let (own, renamed) = (dir.path().join(format!("simple-ide{EXE_SUFFIX}")), dir.path().join("simple-ide-old"));
    fs::write(&own, "").unwrap();
    fs::write(&renamed, "").unwrap();
    assert!(Install::beside(&renamed).is_none());
    assert!(Install::beside(&dir.path().join("missing")).is_none());
    fs::write(dir.path().join(".cargo-lock"), "").unwrap();
    assert!(Install::beside(&own).is_none());
    assert!(!dir.path().join(".simple-ide").exists());
    fs::remove_file(dir.path().join(".cargo-lock")).unwrap();
    assert!(Install::beside(&own).is_some());
}

/// Bug: the app replaces files that Homebrew installed, and the next `brew upgrade` meets files it does not know.
#[test]
fn a_program_that_homebrew_installed_is_left_to_it() {
    let dir = tempfile::tempdir().unwrap();
    let keg = dir.path().join("Cellar/simple-ide/0.9.0/Simple IDE.app/Contents/MacOS");
    let elsewhere = dir.path().join("Cellar/another/simple-ide");
    for folder in [&keg, &elsewhere] {
        fs::create_dir_all(folder).unwrap();
        fs::write(folder.join(format!("simple-ide{EXE_SUFFIX}")), "").unwrap();
    }
    let own = keg.join(format!("simple-ide{EXE_SUFFIX}"));
    assert!(update::is_homebrew(&own));
    assert!(Install::beside(&own).is_none());
    assert!(!keg.join(".simple-ide").exists());
    #[cfg(unix)]
    {
        let link = dir.path().join("simple-ide");
        std::os::unix::fs::symlink(&own, &link).unwrap();
        assert!(update::is_homebrew(&link), "started by Homebrew's link");
    }
    assert!(!update::is_homebrew(&elsewhere.join(format!("simple-ide{EXE_SUFFIX}"))));
}

/// Bug: an agent's connection and an open window name the folder of a version that `brew upgrade` has removed.
#[cfg(unix)]
#[test]
fn a_path_through_homebrew_outlives_the_version_it_was_taken_from() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let prefix = dir.path().canonicalize().unwrap();
    let rest = "Simple IDE.app/Contents/MacOS/simple-ide";
    let install = |version: &str| {
        let keg = prefix.join("Cellar/simple-ide").join(version);
        fs::create_dir_all(keg.join(rest).parent().unwrap()).unwrap();
        fs::write(keg.join(rest), version).unwrap();
        let _ = fs::remove_file(prefix.join("opt/simple-ide"));
        symlink(&keg, prefix.join("opt/simple-ide")).unwrap();
        keg
    };
    fs::create_dir(prefix.join("opt")).unwrap();
    let old = install("0.9.0");
    let lasting = update::lasting_path(&old.join(rest));
    assert_eq!(lasting, prefix.join("opt/simple-ide").join(rest));
    install("0.9.1");
    fs::remove_dir_all(old).unwrap();
    assert_eq!(fs::read_to_string(&lasting).unwrap(), "0.9.1");

    let elsewhere = prefix.join("simple-ide");
    fs::write(&elsewhere, "").unwrap();
    assert_eq!(update::lasting_path(&elsewhere), elsewhere);
}

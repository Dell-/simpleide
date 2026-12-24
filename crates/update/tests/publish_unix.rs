//! End to end: the install script publishes, `scan` reads the pair, `install_build` installs it.
#![cfg(unix)]

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use common::{ANSWERS_UP, HELPER, helper, program, serial, v};
use update::{Install, install_build, scan};

#[test]
fn a_published_build_is_found_and_installed() {
    let _serial = serial();
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let target = dir.path().join("target");
    fs::create_dir_all(target.join("release")).unwrap();
    let keeps = "if [ \"$1\" = --keeps ]; then echo 'terminal 1'; exit 0; fi";
    let stub = program("simple-ide 0.3.1", &format!("{keeps}\n{ANSWERS_UP}"));
    common::write_script(&target.join("release/simple-ide"), &stub);
    common::write_file(&target.join(format!("release/{HELPER}")), &helper("0.3.1"), 0o755);
    let notes = dir.path().join("notes.txt");
    fs::write(&notes, "Shows the version.\nUpdates from a folder.\n").unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/install/linux.sh");

    let status = Command::new(script)
        .args(["--publish", "--no-build", "--notes"])
        .arg(&notes)
        .env("HOME", dir.path().join("home"))
        .env("XDG_DATA_HOME", &data)
        .env("XDG_CONFIG_HOME", dir.path().join("config"))
        .env("XDG_STATE_HOME", dir.path().join("state"))
        .env("XDG_CACHE_HOME", dir.path().join("cache"))
        .env("CARGO_TARGET_DIR", &target)
        .status()
        .unwrap();
    assert!(status.success());

    let install = Install::at(data.join("simple-ide"));
    common::install_old(&install, "0.2.0");
    let found = scan(&install);
    let build = found.newest.expect("the published build");
    assert_eq!(build.version, v("0.3.1"));
    assert_eq!(build.notes, ["Shows the version.", "Updates from a folder."]);

    install_build(&install, &build, Instant::now() + Duration::from_secs(5)).unwrap();
    assert_eq!(fs::read(install.binary()).unwrap(), fs::read(&build.binary).unwrap());
    assert_eq!(fs::read_to_string(install.dir().join(HELPER)).expect("the installed helper"), helper("0.3.1"));
    let manifest = fs::read_to_string(install.manifest()).unwrap();
    for line in [format!("helper = {HELPER} {}", helper("0.3.1").len()), "keeps = terminal 1".into()] {
        assert!(manifest.lines().any(|found| found == line), "no `{line}` in {manifest}");
    }
}

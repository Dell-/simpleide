#![cfg(unix)]
//! A GitHub release reaches the updates folder only whole and only when it is newer.

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use common::second_release_name;
use update::{Install, Version, fetch_release, scan};

const PROGRAM: &str = "#!/bin/sh\necho simple-ide 0.9.0\n";

/// Serves release 0.9.0 with a program of `size` bytes in its manifest.
fn serve(name: &str, into: &Path, size: usize) -> bool {
    if name.ends_with(".manifest") {
        if name != second_release_name() {
            return false;
        }
        let text = format!("format = 1\nversion = 0.9.0\nbinary = simple-ide-0.9.0\nsize = {size}\nnote = New\n");
        return fs::write(into.join(name), text).is_ok();
    }
    let source = tempfile::tempdir().unwrap();
    fs::write(source.path().join("simple-ide"), PROGRAM).unwrap();
    let mut pack = Command::new("tar");
    pack.arg("-czf").arg(into.join(name)).arg("-C").arg(source.path()).arg("simple-ide");
    pack.status().unwrap().success()
}

fn version(text: &str) -> Version {
    Version::parse(text).unwrap()
}

#[test]
fn a_newer_release_becomes_the_build_the_folder_offers() {
    let home = tempfile::tempdir().unwrap();
    let install = Install::at(home.path());
    let fetched = fetch_release(&install, version("0.8.0"), |_, name, into| serve(name, into, PROGRAM.len()));
    assert_eq!(fetched, Some(version("0.9.0")));
    let build = scan(&install).newest.unwrap();
    assert_eq!((build.version, build.notes), (version("0.9.0"), vec!["New".to_string()]));
    assert_eq!(fs::read_to_string(build.binary).unwrap(), PROGRAM);
    assert_eq!(fs::read_dir(install.updates()).unwrap().count(), 2, "nothing of the download is left");
}

#[test]
fn an_old_an_unreachable_and_a_broken_release_leave_the_folder_empty() {
    let size = PROGRAM.len();
    type Download = Box<dyn Fn(Option<&Version>, &str, &Path) -> bool>;
    let cases: [(&str, &str, Download); 4] = [
        ("not newer", "0.9.0", Box::new(move |_, name, into| serve(name, into, size))),
        ("offline", "0.8.0", Box::new(|_, _, _| false)),
        ("no archive", "0.8.0", Box::new(move |of, name, into| of.is_none() && serve(name, into, size))),
        ("wrong size", "0.8.0", Box::new(move |_, name, into| serve(name, into, size + 1))),
    ];
    for (case, own, download) in cases {
        let home = tempfile::tempdir().unwrap();
        let install = Install::at(home.path());
        assert_eq!(fetch_release(&install, version(own), download), None, "{case}");
        assert_eq!(fs::read_dir(install.updates()).unwrap().count(), 0, "{case}");
        assert!(scan(&install).problems.is_empty(), "{case}");
    }
}

// Breaks (bug): a release takes the place of a newer build published on this machine, or an older one there hides it.
#[test]
fn the_newer_of_the_local_build_and_the_release_is_offered() {
    for (local, fetched, offered) in
        [("0.10.0", None, "0.10.0"), ("0.9.0", None, "0.9.0"), ("0.8.5", Some("0.9.0"), "0.9.0")]
    {
        let home = tempfile::tempdir().unwrap();
        let install = Install::at(home.path());
        let name = format!("simple-ide-{local}");
        let text = format!("format = 1\nversion = {local}\nbinary = {name}\nsize = {}\nnote = Local\n", PROGRAM.len());
        fs::create_dir_all(install.updates()).unwrap();
        fs::write(install.updates().join(&name), PROGRAM).unwrap();
        fs::write(install.updates().join(format!("{name}.manifest")), text).unwrap();
        let release = fetch_release(&install, version("0.8.0"), |_, name, into| serve(name, into, PROGRAM.len()));
        assert_eq!(release, fetched.map(version), "{local}");
        assert_eq!(scan(&install).newest.unwrap().version, version(offered), "{local}");
    }
}

//! A build is offered only with every helper its manifest names.
#![cfg(unix)]

mod common;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use common::{HELPER, app, helper, publish_with, v};
use update::{Install, ScanProblem, scan};

/// Bug: an update offered that would install a program without its helper.
#[test]
fn a_build_whose_helper_is_not_there_whole_is_incomplete_and_never_the_newest() {
    type Spoil = fn(&Path);
    let spoils: [(&str, Spoil); 3] = [
        ("missing", |file| fs::remove_file(file).unwrap()),
        ("another size", |file| fs::write(file, "short").unwrap()),
        ("a link to a file of the right size", |file| {
            let elsewhere = file.with_file_name("elsewhere");
            fs::rename(file, &elsewhere).unwrap();
            symlink(&elsewhere, file).unwrap();
        }),
    ];
    for (case, spoil) in spoils {
        let dir = tempfile::tempdir().unwrap();
        let install = Install::at(dir.path().join("D"));
        for version in ["0.3.0", "0.3.1"] {
            publish_with(&install, version, &app(version, "exit 0"), &[(HELPER, &helper(version))]);
        }
        assert_eq!(scan(&install).newest.unwrap().version, v("0.3.1"), "{case}: the set-up is complete");

        spoil(&install.updates().join(format!("{HELPER}-0.3.1")));
        let found = scan(&install);

        assert_eq!(found.newest.map(|build| build.version), Some(v("0.3.0")), "{case}");
        assert!(matches!(found.problems.as_slice(), [ScanProblem::Incomplete { .. }]), "{case}: {:?}", found.problems);
    }
}

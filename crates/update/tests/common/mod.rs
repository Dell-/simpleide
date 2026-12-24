//! Shared helpers: a temporary install folder `D`, fake programs (shell scripts) and published builds.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use update::{Build, Install, Manifest, Version, scan};

/// A script that is written and then run must not meet a fork of another test thread in between (ETXTBSY).
static SPAWN: Mutex<()> = Mutex::new(());

pub fn serial() -> MutexGuard<'static, ()> {
    SPAWN.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

pub fn write_script(path: &Path, body: &str) {
    fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A fake program: answers `--version` with `line`; started otherwise it runs `otherwise`.
pub fn program(line: &str, otherwise: &str) -> String {
    format!("if [ \"$1\" = \"--version\" ]; then echo '{line}'; exit 0; fi\n{otherwise}")
}

/// A fake that takes the restart file as the new window does: records its arguments, a copy of the file, removes it.
pub const ANSWERS_UP: &str = "d=$(dirname \"$0\"); echo \"$@\" > \"$d/args\"; cp \"$2\" \"$d/restart-copy\"; rm \"$2\"";

pub fn manifest_for(version: &str, binary: &str, size: u64) -> Manifest {
    Manifest {
        version: v(version),
        commit: Some("0123456789abcdef".into()),
        published: Some("2026-12-11 14:05".into()),
        binary: binary.into(),
        size,
        keeps: Vec::new(),
        helpers: Vec::new(),
        notes: vec!["First note.".into(), "Second note.".into()],
    }
}

/// Publishes a complete pair `simple-ide-<version>` + manifest into `D/updates`.
pub fn publish(install: &Install, version: &str, script_body: &str) {
    let name = format!("simple-ide-{version}");
    let dir = install.updates();
    fs::create_dir_all(&dir).unwrap();
    write_script(&dir.join(&name), script_body);
    let size = fs::metadata(dir.join(&name)).unwrap().len();
    fs::write(dir.join(format!("{name}.manifest")), manifest_for(version, &name, size).write()).unwrap();
}

/// Installs a fake `D/simple-ide` of `version` with its manifest.
pub fn install_old(install: &Install, version: &str) {
    fs::create_dir_all(install.dir()).unwrap();
    write_script(&install.binary(), &program(&format!("simple-ide {version}"), "exit 0"));
    let size = fs::metadata(install.binary()).unwrap().len();
    fs::write(install.manifest(), manifest_for(version, "simple-ide", size).write()).unwrap();
}

pub fn newest(install: &Install) -> Build {
    scan(install).newest.expect("a complete build")
}

/// Every file under `root` whose name starts with `.`.
pub fn dot_files(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir(root) else { return found };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_name().to_string_lossy().starts_with('.') {
            found.push(path.clone());
        }
        if path.is_dir() {
            found.extend(dot_files(&path));
        }
    }
    found
}

/// The one helper of the product, as the release manifest names it.
pub const HELPER: &str = "simple-ide-terminal-host";

pub fn script(body: &str) -> String {
    format!("#!/bin/sh\n{body}\n")
}

/// A fake helper that answers `--version` as the helper of `version` does.
pub fn helper(version: &str) -> String {
    script(&program(&format!("{HELPER} {version}"), "exit 0"))
}

/// A fake program of `version` that does `otherwise` when it is started.
pub fn app(version: &str, otherwise: &str) -> String {
    script(&program(&format!("simple-ide {version}"), otherwise))
}

pub fn write_file(path: &Path, content: &str, mode: u32) {
    fs::write(path, content).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// A manifest as the install script writes it (literal text, not `Manifest::write`).
pub fn manifest_text(version: &str, binary: &str, size: usize, helpers: &[(&str, usize)]) -> String {
    let mut text = format!("format = 1\nversion = {version}\nbinary = {binary}\nsize = {size}\n");
    if !helpers.is_empty() {
        text.push_str("keeps = terminal 1\n");
    }
    for (name, size) in helpers {
        text.push_str(&format!("helper = {name} {size}\n"));
    }
    text + "note = New.\n"
}

fn sizes<'a>(helpers: &[(&'a str, &str)]) -> Vec<(&'a str, usize)> {
    helpers.iter().map(|(name, content)| (*name, content.len())).collect()
}

/// Publishes a build with its helpers (name, content) into `D/updates`. The helper files have no execute bit: what is
/// installed must get its mode from the install.
pub fn publish_with(install: &Install, version: &str, program: &str, helpers: &[(&str, &str)]) {
    let name = format!("simple-ide-{version}");
    let dir = install.updates();
    fs::create_dir_all(&dir).unwrap();
    write_file(&dir.join(&name), program, 0o755);
    for (helper, content) in helpers {
        write_file(&dir.join(format!("{helper}-{version}")), content, 0o644);
    }
    let text = manifest_text(version, &name, program.len(), &sizes(helpers));
    fs::write(dir.join(format!("{name}.manifest")), text).unwrap();
}

/// Installs a program, its helpers (name, content) and the manifest that names them.
pub fn install_with(install: &Install, program: &str, version: &str, helpers: &[(&str, &str)]) {
    fs::create_dir_all(install.dir()).unwrap();
    write_file(&install.binary(), program, 0o755);
    for (helper, content) in helpers {
        write_file(&install.dir().join(helper), content, 0o755);
    }
    let text = manifest_text(version, "simple-ide", program.len(), &sizes(helpers));
    fs::write(install.manifest(), text).unwrap();
}

/// The name a release holds this app's manifest under, written out.
pub fn second_release_name() -> String {
    format!("simple-ide-{}-{}.2.manifest", std::env::consts::OS, std::env::consts::ARCH)
}

/// The names of the files in `updates/`, sorted.
pub fn update_names(install: &Install) -> Vec<String> {
    let Ok(entries) = fs::read_dir(install.updates()) else { return Vec::new() };
    let mut names: Vec<_> = entries.map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

/// [`publish_with`], the manifest under the second name `simple-ide-<version>.2.manifest`.
pub fn publish_second(install: &Install, version: &str, program: &str, helpers: &[(&str, &str)]) {
    publish_with(install, version, program, helpers);
    let dir = install.updates();
    let first = dir.join(format!("simple-ide-{version}.manifest"));
    fs::rename(first, dir.join(format!("simple-ide-{version}.2.manifest"))).unwrap();
}

/// Every file and folder of `D` by name with its bytes; `updates/` and `restarts/` are not part of what is installed.
pub fn snapshot(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, found: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let name = path.strip_prefix(root).unwrap().to_string_lossy().into_owned();
            if name == "updates" || name == "restarts" {
                continue;
            }
            if path.is_dir() {
                found.insert(format!("{name}/"), Vec::new());
                walk(root, &path, found);
            } else {
                found.insert(name, fs::read(&path).unwrap());
            }
        }
    }
    let mut found = BTreeMap::new();
    walk(root, root, &mut found);
    found
}

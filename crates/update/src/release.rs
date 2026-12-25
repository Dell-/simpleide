use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::manifest::published_name;
use crate::scan::{check_file, updates_manifest_name};
use crate::{Install, Manifest, POLL, Version, os, scan};

/// The repository on GitHub: its releases can be read without an account.
pub(crate) const REPOSITORY: &str = "Dell-/simpleide";
/// A partly downloaded release a killed instance left behind is removed after this time.
const STALE: Duration = Duration::from_secs(60 * 60);

/// The name under which a release holds the manifest this app reads; `platform` is `<os>-<arch>`.
pub fn release_manifest_name(platform: &str) -> String {
    format!("simple-ide-{platform}.2.manifest")
}

/// Puts the newest GitHub release for this platform into the updates folder when it is newer than `own`, the installed
/// build and every build already there; the folder watch then offers it as any other build. `download` fetches a file of a
/// release (`None`: the latest) into a folder. Every failure is a quiet `None`: the local folder goes on as before.
pub fn fetch_release(
    install: &Install,
    own: Version,
    download: impl Fn(Option<&Version>, &str, &Path) -> bool,
) -> Option<Version> {
    let updates = install.updates();
    fs::create_dir_all(&updates).ok()?;
    remove_stale(&updates);
    let work = updates.join(format!(".github-{}", std::process::id()));
    fs::create_dir_all(&work).ok()?;
    let fetched = fetch(install, own, &work, download);
    let _ = fs::remove_dir_all(&work);
    fetched
}

fn fetch(
    install: &Install,
    own: Version,
    work: &Path,
    download: impl Fn(Option<&Version>, &str, &Path) -> bool,
) -> Option<Version> {
    let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let name = release_manifest_name(&platform);
    if !download(None, &name, work) {
        return None;
    }
    let manifest = Manifest::parse(&fs::read_to_string(work.join(&name)).ok()?).ok()?;
    let version = manifest.version;
    // The manifest is kept as downloaded, so it must already name the program by its name in `updates/`.
    if manifest.binary != published_name("simple-ide", &version) {
        return None;
    }
    let here = scan(install);
    let known = [Some(own), here.installed, here.newest.map(|build| build.version)];
    if known.into_iter().flatten().any(|known| known >= version) {
        return None;
    }

    let archive = format!("simple-ide-{version}-{platform}.tar.gz");
    if !download(Some(&version), &archive, work) {
        return None;
    }
    let updates = install.updates();
    let executables = manifest.executables();
    let mut unpack = os::background(os::tar());
    unpack.arg("-xzf").arg(work.join(&archive)).arg("-C").arg(work);
    // After `--` a name of the manifest is never an option of `tar`.
    unpack.arg("--").args(executables.iter().map(|executable| os::program_file(executable.name)));
    if !finishes(unpack, Duration::from_secs(120)) {
        return None;
    }
    let mut placed = Vec::new();
    for executable in &executables {
        let file = work.join(os::program_file(executable.name));
        check_file(&file, executable.size).ok()?;
        os::make_executable(&file).ok()?;
        placed.push((file, updates.join(published_name(executable.name, &version))));
    }

    // The manifest goes last: a scan takes no build without it. It is moved, not written anew, so that a key this build
    // does not know survives.
    placed.push((work.join(&name), updates.join(updates_manifest_name(&version))));
    move_all(&placed)?;
    Some(version)
}

/// Renames each file to its place, or leaves none of them there.
fn move_all(moves: &[(PathBuf, PathBuf)]) -> Option<()> {
    for (done, (from, to)) in moves.iter().enumerate() {
        if fs::rename(from, to).is_err() {
            for (_, placed) in &moves[..done] {
                let _ = fs::remove_file(placed);
            }
            return None;
        }
    }
    Some(())
}

fn remove_stale(updates: &Path) {
    let Ok(entries) = fs::read_dir(updates) else { return };
    for entry in entries.flatten().filter(|entry| entry.file_name().to_string_lossy().starts_with(".github-")) {
        let age = entry.metadata().and_then(|meta| meta.modified()).ok().and_then(|time| time.elapsed().ok());
        if age.is_some_and(|age| age > STALE) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Downloads with the user's signed-in `gh`, else with `curl`.
pub fn download_from_github(version: Option<&Version>, name: &str, into: &Path) -> bool {
    let limit = Duration::from_secs(15 * 60);
    let mut gh = os::background("gh");
    gh.args(["release", "download"]).args(version.map(|version| format!("v{version}")));
    gh.args(["--repo", REPOSITORY, "--clobber", "--pattern", name, "--dir"]).arg(into).env("GH_PROMPT_DISABLED", "1");
    if finishes(gh, limit) {
        return true;
    }
    let from = version.map_or("latest/download".into(), |version| format!("download/v{version}"));
    let mut curl = os::background("curl");
    curl.args(["-fsSL", "--proto", "=https", "--connect-timeout", "10", "-o"]).arg::<PathBuf>(into.join(name));
    curl.arg(format!("https://github.com/{REPOSITORY}/releases/{from}/{name}"));
    finishes(curl, limit)
}

/// Whether the command ends well within `limit`; it is silent, and killed at the limit.
fn finishes(mut command: Command, limit: Duration) -> bool {
    let deadline = Instant::now() + limit;
    let Ok(mut child) = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else {
        return false;
    };
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => thread::sleep(POLL),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

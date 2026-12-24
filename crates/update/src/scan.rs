use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::manifest::published_name;
use crate::{Install, Manifest, Version};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Build {
    pub version: Version,
    pub commit: Option<String>,
    pub published: Option<String>,
    pub notes: Vec<String>,
    pub binary: PathBuf,
    pub manifest: PathBuf,
}

/// Length and modification time of a file: a change is a new problem.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Stamp {
    pub len: u64,
    pub modified: Option<SystemTime>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ScanProblem {
    /// A manifest that cannot be read or parsed.
    Unreadable { path: PathBuf, reason: String, stamp: Stamp },
    /// A build without its binary, or with a binary or version that does not match: no pill.
    Incomplete { path: PathBuf, reason: String },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scan {
    pub installed: Option<Version>,
    pub newest: Option<Build>,
    pub problems: Vec<ScanProblem>,
}

pub fn scan(install: &Install) -> Scan {
    let installed = fs::read_to_string(install.manifest())
        .ok()
        .and_then(|text| Manifest::parse(&text).ok())
        .map(|manifest| manifest.version);
    let mut found = Scan { installed, newest: None, problems: Vec::new() };

    let Ok(entries) = fs::read_dir(install.updates()) else { return found };
    let mut names: Vec<_> = entries.flatten().map(|entry| entry.file_name()).collect();
    names.sort();
    // One manifest per version: the second name is the build when both are there, with no fall-back to the first.
    let mut manifests = BTreeMap::new();
    for name in names {
        let name = name.to_string_lossy().into_owned();
        match named_version(&name) {
            Some((version, true)) => _ = manifests.insert(version, name),
            Some((version, false)) => _ = manifests.entry(version).or_insert(name),
            None => {}
        }
    }
    for (named, name) in manifests {
        match read_build(&install.updates(), &name, named) {
            Ok(build) if found.newest.as_ref().is_none_or(|newest| build.version > newest.version) => {
                found.newest = Some(build);
            }
            Ok(_) => {}
            Err(problem) => found.problems.push(problem),
        }
    }
    found
}

/// The second name of a build's manifest in `updates/`.
pub fn updates_manifest_name(version: &Version) -> String {
    format!("{}.2.manifest", published_name("simple-ide", version))
}

/// The version in `simple-ide-<version>.manifest` or `simple-ide-<version>.2.manifest`, and whether it is the second
/// name; temporary (`.`) names and other files give `None`.
fn named_version(file_name: &str) -> Option<(Version, bool)> {
    let stem = file_name.strip_suffix(".manifest")?.strip_prefix("simple-ide-")?;
    // The first name's rule goes first: `0.6.2` is a version, not `0.6` under the second name.
    match Version::parse(stem) {
        Some(version) => Some((version, false)),
        None => Some((Version::parse(stem.strip_suffix(".2")?)?, true)),
    }
}

fn read_build(updates: &Path, file_name: &str, named: Version) -> Result<Build, ScanProblem> {
    let path = updates.join(file_name);
    let incomplete = |reason: String| ScanProblem::Incomplete { path: path.clone(), reason };
    let unreadable = |reason: String| {
        let meta = fs::metadata(&path).ok();
        let stamp = Stamp { len: meta.as_ref().map_or(0, |m| m.len()), modified: meta.and_then(|m| m.modified().ok()) };
        ScanProblem::Unreadable { path: path.clone(), reason, stamp }
    };

    let text = fs::read_to_string(&path).map_err(|error| unreadable(error.to_string()))?;
    let manifest = Manifest::parse(&text).map_err(|error| unreadable(format!("{error}")))?;
    if manifest.version != named {
        return Err(incomplete(format!("the manifest says {}, the name says {named}", manifest.version)));
    }
    if Path::new(&manifest.binary).file_name().is_none_or(|name| name != manifest.binary.as_str()) {
        return Err(incomplete(format!("`{}` is not a file name", manifest.binary)));
    }
    let binary = updates.join(&manifest.binary);
    check_file(&binary, manifest.size).map_err(incomplete)?;
    for helper in &manifest.helpers {
        check_file(&updates.join(published_name(&helper.name, &manifest.version)), helper.size).map_err(incomplete)?;
    }
    Ok(Build {
        version: manifest.version,
        commit: manifest.commit,
        published: manifest.published,
        notes: manifest.notes,
        binary,
        manifest: path,
    })
}

/// Whether `path` is a regular file (a link is not followed) of `size` bytes; else why not.
pub(crate) fn check_file(path: &Path, size: u64) -> Result<(), String> {
    let shown = path.display();
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() => Err(format!("{shown} is not a regular file")),
        Ok(meta) if meta.len() != size => Err(format!("{shown} has {} bytes, not {size}", meta.len())),
        Ok(_) => Ok(()),
        Err(error) => Err(format!("{shown}: {error}")),
    }
}

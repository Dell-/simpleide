//! The descriptions that tell tabs of the same file name apart.

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

/// For each path, in order: `None` when its file name is unique among `paths`, else the shortest trailing folders of
/// its directory (joined with `/`) that tell it from every other path of the same file name.
pub fn describe(paths: &[PathBuf]) -> Vec<Option<String>> {
    (0..paths.len()).map(|i| describe_one(paths, i)).collect()
}

/// `describe` for `paths[i]` alone.
pub fn describe_one(paths: &[PathBuf], i: usize) -> Option<String> {
    let path = &paths[i];
    let twins: Vec<&PathBuf> = paths
        .iter()
        .enumerate()
        .filter(|&(j, other)| j != i && other.file_name() == path.file_name())
        .map(|(_, other)| other)
        .collect();
    if twins.is_empty() {
        return None;
    }
    let folders = folders_of(path);
    let depth = (1..=folders.len())
        .find(|&n| twins.iter().all(|twin| ends(&folders, n) != ends(&folders_of(twin), n)))
        .unwrap_or(folders.len());
    Some(join(&ends(&folders, depth)))
}

/// The names of the folders of `path`'s directory, outermost first.
fn folders_of(path: &Path) -> Vec<&OsStr> {
    path.parent()
        .map(|dir| {
            dir.components()
                .filter_map(|c| match c {
                    Component::Normal(name) => Some(name),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The last `n` of `folders`, or all of them when there are fewer.
fn ends<'a>(folders: &[&'a OsStr], n: usize) -> Vec<&'a OsStr> {
    folders[folders.len().saturating_sub(n)..].to_vec()
}

fn join(folders: &[&OsStr]) -> String {
    folders.iter().map(|f| f.to_string_lossy()).collect::<Vec<_>>().join("/")
}

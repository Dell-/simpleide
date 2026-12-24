//! Where a file request goes: a pure table over what is registered and the open folder; no I/O, so it never
//! blocks.

use std::path::{Component, Path, PathBuf};

use contract::Routed;

/// `folder` is the open folder (none: no folder, or it is gone); `reveal` says a `RevealFile` contribution exists. A path
/// inside the folder (a lexical test: `..` does not escape, a link is not read) with a reveal goes to the tree;
/// everything else is `Nowhere`. With a `FileOpener` the window gives it the request and does not ask here.
pub fn route(folder: Option<&Path>, path: &Path, reveal: bool) -> Routed {
    let Some(folder) = folder else { return Routed::Nowhere };
    if reveal && lexical(path).starts_with(lexical(folder)) { Routed::Tree } else { Routed::Nowhere }
}

/// The path with `.` dropped and `..` applied to what comes before it; it reads no file, so a link is not followed.
fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

//! What `.side` holds besides the files the app reads, at every depth.

use super::{CONCERNS, MAX_TEMPORARY_NAMES, SIDE_FOLDER, SideError, is_temporary, side_folder};
use crate::os::{self, Kind};
use std::fs::{self, FileType};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

/// Folders and links count too.
const MAX_ENTRIES: usize = 200;
const MAX_CONTENT_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    /// The path inside `.side`; `.side` when that folder is itself a link.
    pub(crate) path: PathBuf,
    pub(crate) kind: Kind,
    /// A file's bytes or a link's target; empty for what is never opened.
    pub(crate) content: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Listing {
    /// Empty when a bound was passed.
    pub(crate) entries: Vec<Entry>,
    /// The first entry that could not be looked at, or the bound that was passed.
    pub(crate) unseen: Option<SideError>,
}

/// Every entry of `.side` but folders, the files of `CONCERNS` and the store's own temporary files; no link is followed.
pub(crate) fn entries(project: &Path) -> Listing {
    let side = side_folder(project);
    let mut listing = Listing { entries: Vec::new(), unseen: None };
    match fs::symlink_metadata(&side) {
        Ok(meta) if meta.is_symlink() => match link_target(&side) {
            Ok(content) => listing.entries.push(Entry { path: SIDE_FOLDER.into(), kind: Kind::Link, content }),
            Err(error) => listing.unseen = Some(unreadable(&side, &error)),
        },
        Ok(meta) if meta.is_dir() => walk(&side, &mut listing),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => listing.unseen = Some(unreadable(&side, &error)),
    }
    listing
}

fn walk(side: &Path, listing: &mut Listing) {
    let mut folders = vec![PathBuf::new()];
    let (mut count, mut bytes, mut temporaries) = (0, 0, 0);
    while let Some(folder) = folders.pop() {
        let at = side.join(&folder);
        let read = match fs::read_dir(&at) {
            Ok(read) => read,
            Err(error) => {
                listing.unseen.get_or_insert_with(|| unreadable(&at, &error));
                continue;
            }
        };
        for entry in read {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    listing.unseen.get_or_insert_with(|| unreadable(&at, &error));
                    continue;
                }
            };
            let path = folder.join(entry.file_name());
            let full = entry.path();
            let file_type = match entry.file_type() {
                Ok(file_type) => file_type,
                Err(error) => {
                    listing.unseen.get_or_insert_with(|| unreadable(&full, &error));
                    continue;
                }
            };
            if folder.as_os_str().is_empty() && !file_type.is_dir() && is_the_apps(side, &path, file_type) {
                // Not counted as the user's files, but a clone can hold any number of them.
                temporaries += 1;
                if temporaries > MAX_TEMPORARY_NAMES {
                    return pass_bound(side, listing, format!("more than {MAX_TEMPORARY_NAMES} temporary files"));
                }
                continue;
            }
            count += 1;
            if count > MAX_ENTRIES {
                return pass_bound(side, listing, format!("more than {MAX_ENTRIES} files and folders"));
            }
            if file_type.is_dir() {
                folders.push(path);
                continue;
            }
            let kind = os::file_kind(file_type);
            let content = match kind {
                Kind::File => read_up_to(&full, MAX_CONTENT_BYTES - bytes),
                Kind::Link => link_target(&full),
                Kind::Pipe | Kind::Socket | Kind::Device => Ok(Vec::new()),
            };
            match content {
                Ok(content) => {
                    bytes += content.len() as u64;
                    if bytes > MAX_CONTENT_BYTES {
                        return pass_bound(side, listing, "more than 4 MiB of files".to_string());
                    }
                    listing.entries.push(Entry { path, kind, content });
                }
                Err(error) => {
                    listing.unseen.get_or_insert_with(|| unreadable(&full, &error));
                }
            }
        }
    }
    listing.entries.sort_by(|a, b| a.path.cmp(&b.path));
}

/// Whether the entry at the top of `.side` is judged as a file the app reads, or is one the store left itself.
fn is_the_apps(side: &Path, name: &Path, file_type: FileType) -> bool {
    let Some(name) = name.to_str() else { return false };
    CONCERNS.iter().any(|concern| {
        name == *concern
            || (file_type.is_file() && is_temporary(name, concern))
            // Where the system takes no notice of letter case, the app gets these bytes under the concern's own name.
            || (name.eq_ignore_ascii_case(concern)
                && fs::symlink_metadata(side.join(concern)).is_ok()
                && !is_listed(side, concern))
    })
}

fn is_listed(folder: &Path, name: &str) -> bool {
    fs::read_dir(folder).is_ok_and(|read| read.flatten().any(|entry| entry.file_name() == name))
}

fn pass_bound(side: &Path, listing: &mut Listing, reason: String) {
    listing.entries.clear();
    listing.unseen = Some(SideError::TooMuch { path: side.to_path_buf(), reason });
}

fn unreadable(path: &Path, error: &io::Error) -> SideError {
    SideError::Read { path: path.to_path_buf(), kind: error.kind() }
}

fn link_target(path: &Path) -> io::Result<Vec<u8>> {
    Ok(fs::read_link(path)?.into_os_string().into_encoded_bytes())
}

/// The file's bytes; one byte more than `limit` when it is longer.
fn read_up_to(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}

//! The text that keeps the expanded folders between two openings of a folder.

use std::path::{Component, Path, PathBuf};

use crate::RelPath;

/// A longer file is not read.
pub const KEPT_BYTES: usize = 1024 * 1024;
const KEPT_FOLDERS: usize = 2000;
const VERSION_LINE: &str = "simple-ide tree 1";

/// One folder a line below the version line, upper levels first: what does not fit is what lies deepest.
pub fn write_kept(folders: &[RelPath]) -> String {
    let mut lines: Vec<(usize, String)> = folders.iter().filter_map(|folder| line_of(folder)).collect();
    lines.sort();
    let mut text = format!("{VERSION_LINE}\n");
    for (_, line) in lines.into_iter().take(KEPT_FOLDERS) {
        if text.len() + line.len() >= KEPT_BYTES {
            break;
        }
        text.push_str(&line);
        text.push('\n');
    }
    text
}

/// The depth and the line of a folder; none when a name is not Unicode.
fn line_of(folder: &Path) -> Option<(usize, String)> {
    let mut names = Vec::new();
    for part in folder.components() {
        // The listing gives a name that is not Unicode with this character in the place of what it cannot say.
        let name = part.as_os_str().to_str().filter(|name| !name.contains(char::REPLACEMENT_CHARACTER))?;
        names.push(name.replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r"));
    }
    Some((names.len(), names.join("/")))
}

/// The folders a kept text names; none when it is not such a text.
pub fn read_kept(bytes: &[u8]) -> Option<Vec<RelPath>> {
    if bytes.len() > KEPT_BYTES {
        return None;
    }
    let mut lines = std::str::from_utf8(bytes).ok()?.split('\n');
    (lines.next()? == VERSION_LINE).then(|| lines.filter_map(folder_of).collect())
}

/// The folder of one line; none for a line that names no folder below the open one.
fn folder_of(line: &str) -> Option<RelPath> {
    let mut path = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        path.push(match c {
            '\\' => match chars.next()? {
                '\\' => '\\',
                'n' => '\n',
                'r' => '\r',
                _ => return None,
            },
            c => c,
        });
    }
    let path = PathBuf::from(path);
    let below = !line.is_empty() && path.components().all(|part| matches!(part, Component::Normal(_)));
    below.then_some(path)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn paths(of: &[&str]) -> Vec<RelPath> {
        of.iter().map(PathBuf::from).collect()
    }

    // Breaks (bug): a name with a separator of the format comes back as another name or as two folders.
    #[test]
    fn folders_with_awkward_names_come_back_as_they_were() {
        let folders = paths(&["a b", "back\\slash", "line\nbreak\r", ".hidden", ".hidden/in\\n"]);
        let text = write_kept(&folders);
        assert_eq!(text.lines().count(), 1 + folders.len(), "one folder a line: {text:?}");
        let mut back = read_kept(text.as_bytes()).expect("its own text");
        back.sort();
        let mut folders = folders;
        folders.sort();
        assert_eq!(back, folders);
    }

    // Breaks (bug): a name that is not Unicode is kept as another one.
    #[test]
    fn a_name_that_is_not_unicode_is_left_out() {
        let lossy = String::from_utf8_lossy(b"bad\xff").into_owned();
        let text = write_kept(&paths(&[&lossy, "good"]));
        assert_eq!(read_kept(text.as_bytes()), Some(paths(&["good"])));
    }

    // Breaks (bug): a changed file makes the tree list folders outside the open one, or one bad line loses the rest.
    #[test]
    fn a_line_that_is_no_folder_below_the_open_one_is_skipped() {
        let mut text = write_kept(&paths(&["a"]));
        text.push_str("/etc\n\n..\nb/../..\nbad\\escape\nb\n");
        assert_eq!(read_kept(text.as_bytes()), Some(paths(&["a", "b"])));
    }

    // Breaks (bug): a file of a later version, or not of this kind at all, is read as a list of folders.
    #[test]
    fn a_file_that_is_not_ours_counts_as_absent() {
        let ours = write_kept(&paths(&["a"]));
        let other_version = ours.replacen('1', "2", 1);
        let too_long = format!("{ours}{}", "b\n".repeat(KEPT_BYTES / 2));
        for bytes in [&b"\xff\xfe"[..], other_version.as_bytes(), too_long.as_bytes(), b""] {
            assert_eq!(read_kept(bytes), None, "{} bytes", bytes.len());
        }
    }

    // Breaks (bug): the folders that are cut off are upper ones, so what is kept below them cannot come back.
    #[test]
    fn at_most_two_thousand_folders_are_kept_the_upper_levels_first() {
        let mut folders: Vec<RelPath> = (0..1999).map(|n| PathBuf::from(format!("a/{n:04}"))).collect();
        folders.extend(paths(&["z", "a"]));
        let back = read_kept(write_kept(&folders).as_bytes()).expect("its own text");
        assert_eq!(back.len(), 2000);
        assert_eq!(back[..2], paths(&["a", "z"]));
    }
}

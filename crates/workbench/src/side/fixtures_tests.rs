//! Shared helpers of the `.side` store's tests: scratch projects, documents, literal file texts.

use super::*;
use std::collections::BTreeSet;
use std::fs;

pub(super) const CONCERN: &str = "layout";
pub(super) const OWNED: &[&str] = &["panel", "split", "width"];
pub(super) const HEADER: &str = "# .side/layout: the window layout of this project";

/// A scratch project folder (never the user's real one).
pub(super) fn project() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

/// `Ok(None)`: no file.
pub(super) fn read(project: &Path, concern: &'static str) -> Result<Option<Document>, SideError> {
    read_document(concern_file(project, concern))
}

/// The seal of a store that keeps no signatures: what reads as lines is merged, everything else replaced.
struct Trusting;

impl Seal for Trusting {
    fn standing(&self, found: Found) -> Standing {
        match found {
            Found::Lines(_) => Standing::Signed,
            Found::Unreadable(_) | Found::NoBytes(_) => Standing::Refused,
        }
    }

    fn sign(&self, _bytes: &[u8]) -> Result<(), SideError> {
        Ok(())
    }
}

pub(super) fn write(
    project: &Path,
    concern: &'static str,
    document: &Document,
    baseline: Option<&Baseline>,
) -> Result<Written, SideError> {
    write_sealed(project, concern, document, baseline, &Trusting)
}

pub(super) fn layout_file(project: &Path) -> PathBuf {
    project.join(".side").join(CONCERN)
}

/// A document of the layout concern from `key = value` text pairs.
pub(super) fn doc(pairs: &[(&str, &str)]) -> Document {
    let pairs = pairs.iter().map(|(key, value)| (key.to_string(), value.as_bytes().to_vec())).collect();
    Document::new(HEADER, OWNED, pairs)
}

/// The bytes a file of the layout concern has when it holds `lines` after the header and `format = 1`.
pub(super) fn file_bytes(lines: &[&str]) -> Vec<u8> {
    let mut text = format!("{HEADER}\nformat = 1\n");
    for line in lines {
        text.push_str(line);
        text.push('\n');
    }
    text.into_bytes()
}

/// Puts `bytes` in `.side/layout`, making `.side` when needed (a file as another window or a clone left it).
pub(super) fn put(project: &Path, bytes: &[u8]) {
    fs::create_dir_all(project.join(".side")).unwrap();
    fs::write(layout_file(project), bytes).unwrap();
}

pub(super) fn disk(project: &Path) -> Vec<u8> {
    fs::read(layout_file(project)).unwrap()
}

/// The pairs of a read document as text, in file order.
pub(super) fn pairs_of(document: &Document) -> Vec<(String, String)> {
    document
        .pairs()
        .into_iter()
        .map(|(key, value)| (key, String::from_utf8_lossy(&value).into_owned()))
        .collect()
}

/// `["panel = a", ...]` as `(key, value)` text pairs.
pub(super) fn kv(lines: &[&str]) -> Vec<(String, String)> {
    lines
        .iter()
        .map(|line| {
            let (key, value) = line.split_once(" = ").unwrap();
            (key.to_string(), value.to_string())
        })
        .collect()
}

/// Every path under `dir`, relative, `/`-separated; folders end with `/`.
pub(super) fn tree(dir: &Path) -> BTreeSet<String> {
    fn walk(dir: &Path, prefix: &str, out: &mut BTreeSet<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            if entry.file_type().unwrap().is_dir() {
                out.insert(format!("{name}/"));
                walk(&entry.path(), &format!("{name}/"), out);
            } else {
                out.insert(name);
            }
        }
    }
    let mut out = BTreeSet::new();
    walk(dir, "", &mut out);
    out
}

/// The names directly in `dir`.
pub(super) fn names(dir: &Path) -> BTreeSet<String> {
    fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect()
}

/// Sets the modification time of `file` to `age` ago.
pub(super) fn age(file: &Path, age: std::time::Duration) {
    let handle = fs::File::options().write(true).open(file).unwrap();
    handle.set_modified(std::time::SystemTime::now() - age).unwrap();
}

/// Writes `document` and returns the baseline of its result; panics when nothing was written.
pub(super) fn written_baseline(project: &Path, document: &Document, baseline: Option<&Baseline>) -> Baseline {
    match write(project, CONCERN, document, baseline).unwrap() {
        Written::Created(baseline) | Written::Replaced(baseline) => baseline,
        Written::Unchanged => panic!("expected a write"),
        Written::Restored(_) => panic!("an unjudged write restores nothing"),
    }
}

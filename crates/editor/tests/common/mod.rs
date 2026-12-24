//! Helpers of the editor tests: a seeded generator, the expected bytes of a text in each encoding (made by std, never
//! by the crate under test) and a file written into a test's own temporary folder.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

use editor::file::{self, Encoding, OpenError, Opened, TextFormat};

pub const ENCODINGS: [Encoding; 4] = [Encoding::Utf8, Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be];

/// xorshift64*: the same sequence on every run.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n
    }
}

/// The bytes of `text` in `encoding`, with the mark of the encoding.
pub fn bytes_of(text: &str, encoding: Encoding) -> Vec<u8> {
    match encoding {
        Encoding::Utf8 => text.as_bytes().to_vec(),
        Encoding::Utf8Bom => [&[0xEF, 0xBB, 0xBF][..], text.as_bytes()].concat(),
        Encoding::Utf16Le => {
            [&[0xFF, 0xFE][..], &text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>()].concat()
        }
        Encoding::Utf16Be => {
            [&[0xFE, 0xFF][..], &text.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<u8>>()].concat()
        }
    }
}

/// A file `name` with `bytes` in the folder `dir`.
pub fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, bytes).unwrap();
    path
}

pub fn open(path: &Path) -> Result<Opened, OpenError> {
    file::open(path)
}

/// The text and format of a file that must open as text.
pub fn text_of(path: &Path) -> (String, TextFormat) {
    match file::open(path) {
        Ok(Opened::Text { text, format, .. }) => (text, format),
        other => panic!("{}: expected text, got {other:?}", path.display()),
    }
}

/// The stamp of the file at `path` as std reports it (read here, never by the crate under test).
#[cfg(unix)]
pub fn stamp_of(path: &Path) -> editor::disk::Stamp {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::metadata(path).unwrap();
    editor::disk::Stamp { len: meta.len(), modified: meta.modified().unwrap(), id: Some(meta.ino()) }
}

/// The `Seen` of a file that must open as text.
pub fn seen_of(path: &Path) -> editor::disk::Seen {
    match file::open(path) {
        Ok(Opened::Text { seen, .. }) => seen,
        other => panic!("{}: expected text, got {other:?}", path.display()),
    }
}

/// Sets the modified time of `path`.
pub fn set_modified(path: &Path, at: std::time::SystemTime) {
    let f = fs::File::options().write(true).open(path).unwrap();
    f.set_times(fs::FileTimes::new().set_modified(at)).unwrap();
}

/// The names in a folder, sorted.
pub fn names(dir: &Path) -> Vec<String> {
    let mut all: Vec<String> =
        fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    all.sort();
    all
}

/// Whether the tests run as root (a folder mode then refuses nothing).
#[cfg(unix)]
pub fn is_root() -> bool {
    use std::os::unix::fs::MetadataExt;
    fs::metadata("/proc/self").map(|m| m.uid() == 0).unwrap_or(false)
}

/// Reports a skipped test with its reason where a green run shows it: on stderr and, when the runner set `SKIP_LOG`, in
/// that file (libtest hides the output of a passing test; a runner can print the file after the tests).
pub fn skipped(test: &str, reason: &str) {
    use std::io::Write;
    let line = format!("SKIPPED {test}: {reason}");
    eprintln!("{line}");
    if let Some(log) = std::env::var_os("SKIP_LOG") {
        let mut f = fs::File::options().append(true).create(true).open(log).unwrap();
        writeln!(f, "{line}").unwrap();
    }
}

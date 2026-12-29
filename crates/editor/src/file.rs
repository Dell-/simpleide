//! Reading a file: the class (text, large, image), the text decoded with its format, and the bytes written back.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::disk::{self, Seen, Stamp};
use crate::os;

/// A file of this many bytes and more is `Large(Size)`, decided from its size with no read.
pub const LARGE_SIZE: u64 = 50 * 1024 * 1024;
/// A file of more than this many lines (`line_count`) is `Large(Lines)`.
pub const LARGE_LINES: u64 = 2_000_000;
/// A line longer than this many bytes (decoded, without its line ending) ...
pub const LONG_LINE_BYTES: usize = 16 * 1024;
/// ... in a file of more than this many lines is `Large(LongLine)`.
pub const LONG_LINE_MIN_LINES: u64 = 4_000;
/// A file of this many bytes and more has its tab, with the loading bar, before its text is read.
pub const LOADING_BAR_FROM: u64 = 1024 * 1024;
/// The bytes at the start of a file that are checked for a zero byte.
pub const HEAD: usize = 8 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endings {
    Lf,
    Crlf,
    Mixed,
    None,
}

/// How a text was stored. `exact` is false when decoding replaced bytes with U+FFFD: writing it back is not lossless.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextFormat {
    pub encoding: Encoding,
    pub endings: Endings,
    pub exact: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LargeReason {
    Size,
    Lines,
    LongLine,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Opened {
    Text { text: String, format: TextFormat, seen: Seen },
    Large(LargeReason),
    Image,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenReason {
    NotRegular,
    Gone,
    Unreadable,
    NotText,
    /// Zero bytes where UTF-16 text without a byte-order mark has them.
    Utf16NoMark,
    NotImage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenError {
    pub path: PathBuf,
    pub reason: OpenReason,
}

/// The sizes that send a file to the large view. A behaviour test lowers them; everything else uses `PRODUCT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub size: u64,
    pub lines: u64,
    pub long_line: usize,
    pub long_line_min_lines: u64,
}

impl Limits {
    pub const PRODUCT: Limits = Limits {
        size: LARGE_SIZE,
        lines: LARGE_LINES,
        long_line: LONG_LINE_BYTES,
        long_line_min_lines: LONG_LINE_MIN_LINES,
    };
}

/// The line count of a file with `newlines` `\n` bytes: one more (`a\n` has two lines, the second empty).
pub fn line_count(newlines: u64) -> u64 {
    newlines + 1
}

/// Opens `path` for reading and classifies it. Blocking.
pub fn open(path: &Path) -> Result<Opened, OpenError> {
    open_with(path, &Limits::PRODUCT)
}

pub fn open_with(path: &Path, limits: &Limits) -> Result<Opened, OpenError> {
    let error = |reason| OpenError { path: path.to_path_buf(), reason };
    let file = os::open_regular(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => error(OpenReason::Gone),
        _ => error(OpenReason::Unreadable),
    })?;
    let meta = file.metadata().map_err(|_| error(OpenReason::Unreadable))?;
    if !meta.is_file() {
        return Err(error(OpenReason::NotRegular));
    }
    let stamp = Stamp::of(&meta).map_err(|_| error(OpenReason::Unreadable))?;
    classify(path, stamp, file, limits).map_err(error)
}

/// The class of the file at `path` with `stamp`, read from `reader` only as far as the class needs: an image name reads
/// the head, a size of `limits.size` and more reads nothing (AR-24).
fn classify(path: &Path, stamp: Stamp, mut reader: impl Read, limits: &Limits) -> Result<Opened, OpenReason> {
    let unreadable = |_| OpenReason::Unreadable;
    if let Some(extension) = image_extension(path) {
        let mut head = Vec::new();
        (&mut reader).take(HEAD as u64).read_to_end(&mut head).map_err(unreadable)?;
        return if has_image_magic(&extension, &head) { Ok(Opened::Image) } else { Err(OpenReason::NotImage) };
    }
    if stamp.len >= limits.size {
        return Ok(Opened::Large(LargeReason::Size));
    }
    let read_at = SystemTime::now();
    let mut bytes = Vec::with_capacity(stamp.len as usize);
    reader.take(limits.size).read_to_end(&mut bytes).map_err(unreadable)?;
    if let Some(reason) = not_text(&bytes) {
        return Err(reason);
    }
    let (text, encoding, exact) = decode(&bytes);
    let (text, endings) = split_endings(text);
    if let Some(reason) = large_reason(&text, limits) {
        return Ok(Opened::Large(reason));
    }
    let seen = Seen { stamp, read_at, hash: disk::hash(&bytes) };
    Ok(Opened::Text { text, format: TextFormat { encoding, endings, exact }, seen })
}

/// The bytes of `text` in `format`: the encoding with its mark, and for `Crlf` every `\n` not already after `\r`
/// written as `\r\n`.
pub fn encode(text: &str, format: &TextFormat) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    match format.encoding {
        Encoding::Utf8 => {}
        Encoding::Utf8Bom => out.extend_from_slice(&UTF8_MARK),
        Encoding::Utf16Le => out.extend_from_slice(&UTF16_LE_MARK),
        Encoding::Utf16Be => out.extend_from_slice(&UTF16_BE_MARK),
    }
    let text = match format.endings {
        Endings::Crlf => with_crlf(text),
        _ => text.to_owned(),
    };
    match format.encoding {
        Encoding::Utf8 | Encoding::Utf8Bom => out.extend_from_slice(text.as_bytes()),
        Encoding::Utf16Le => out.extend(text.encode_utf16().flat_map(u16::to_le_bytes)),
        Encoding::Utf16Be => out.extend(text.encode_utf16().flat_map(u16::to_be_bytes)),
    }
    out
}

/// Why the head shows no text: a zero byte, unless a mark says UTF-16, where half of the bytes may be zero.
fn not_text(bytes: &[u8]) -> Option<OpenReason> {
    let head = &bytes[..bytes.len().min(HEAD)];
    if head.starts_with(&UTF16_LE_MARK) || head.starts_with(&UTF16_BE_MARK) || !head.contains(&0) {
        return None;
    }
    // UTF-16 keeps the zero of its common characters on one side of the pair.
    let (pairs, odd) = head.as_chunks::<2>();
    let zeros = |side: usize| pairs.iter().filter(|pair| pair[side] == 0).count();
    let (first, second) = (zeros(0), zeros(1));
    let utf16 = odd.is_empty() && first.min(second) == 0 && first.max(second) * 2 > pairs.len();
    Some(if utf16 { OpenReason::Utf16NoMark } else { OpenReason::NotText })
}

const UTF8_MARK: [u8; 3] = [0xEF, 0xBB, 0xBF];
const UTF16_LE_MARK: [u8; 2] = [0xFF, 0xFE];
const UTF16_BE_MARK: [u8; 2] = [0xFE, 0xFF];

/// A committed version of a file in the form the editor holds its text; None when it is not a text.
pub fn committed_text(bytes: &[u8]) -> Option<String> {
    let (text, _, exact) = decode(bytes);
    (exact && !text.contains('\0')).then(|| split_endings(text).0)
}

/// The text of `bytes` behind its mark, the encoding the mark names (UTF-8 without one) and whether nothing was
/// replaced by U+FFFD.
fn decode(bytes: &[u8]) -> (String, Encoding, bool) {
    if let Some(body) = bytes.strip_prefix(&UTF8_MARK) {
        let (text, exact) = decode_utf8(body);
        return (text, Encoding::Utf8Bom, exact);
    }
    if let Some(body) = bytes.strip_prefix(&UTF16_LE_MARK) {
        let (text, exact) = decode_utf16(body, u16::from_le_bytes);
        return (text, Encoding::Utf16Le, exact);
    }
    if let Some(body) = bytes.strip_prefix(&UTF16_BE_MARK) {
        let (text, exact) = decode_utf16(body, u16::from_be_bytes);
        return (text, Encoding::Utf16Be, exact);
    }
    let (text, exact) = decode_utf8(bytes);
    (text, Encoding::Utf8, exact)
}

fn decode_utf8(bytes: &[u8]) -> (String, bool) {
    match std::str::from_utf8(bytes) {
        Ok(text) => (text.to_owned(), true),
        Err(_) => (String::from_utf8_lossy(bytes).into_owned(), false),
    }
}

/// An odd last byte and an unpaired surrogate each become one U+FFFD.
fn decode_utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> (String, bool) {
    let (pairs, rest) = bytes.as_chunks::<2>();
    let odd = !rest.is_empty();
    let units = pairs.iter().map(|&pair| unit(pair));
    let mut exact = !odd;
    let mut text: String = char::decode_utf16(units)
        .map(|c| {
            c.unwrap_or_else(|_| {
                exact = false;
                char::REPLACEMENT_CHARACTER
            })
        })
        .collect();
    if odd {
        text.push(char::REPLACEMENT_CHARACTER);
    }
    (text, exact)
}

/// The kind of line endings of `text`, and `text` shown with `\n` only when the file is `Crlf`: every `\n` follows a
/// `\r` and `\r\r\n` never occurs. Anything else with a `\r\n` in it is `Mixed` and kept as read.
pub fn split_endings(text: String) -> (String, Endings) {
    let bytes = text.as_bytes();
    let (mut lf, mut crlf, mut double_cr) = (0, 0, 0);
    for (i, _) in bytes.iter().enumerate().filter(|&(_, &b)| b == b'\n') {
        lf += 1;
        if i >= 1 && bytes[i - 1] == b'\r' {
            crlf += 1;
            if i >= 2 && bytes[i - 2] == b'\r' {
                double_cr += 1;
            }
        }
    }
    match (lf, crlf) {
        (0, _) => (text, Endings::None),
        (_, 0) => (text, Endings::Lf),
        (lf, crlf) if lf == crlf && double_cr == 0 => (text.replace("\r\n", "\n"), Endings::Crlf),
        _ => (text, Endings::Mixed),
    }
}

/// `text` with every `\n` not already after a `\r` written as `\r\n`.
pub fn with_crlf(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 16);
    let mut previous = ' ';
    for c in text.chars() {
        if c == '\n' && previous != '\r' {
            out.push('\r');
        }
        out.push(c);
        previous = c;
    }
    out
}

/// Why `text` (its endings as shown) is too big for the editor, if it is.
fn large_reason(text: &str, limits: &Limits) -> Option<LargeReason> {
    let lines = line_count(text.bytes().filter(|&b| b == b'\n').count() as u64);
    if lines > limits.lines {
        return Some(LargeReason::Lines);
    }
    if lines <= limits.long_line_min_lines {
        return None;
    }
    has_line_over(text, limits.long_line).then_some(LargeReason::LongLine)
}

/// Whether a line of `text`, without its ending, has more than `bytes` bytes.
pub(crate) fn has_line_over(text: &str, bytes: usize) -> bool {
    text.split('\n').any(|line| line.strip_suffix('\r').unwrap_or(line).len() > bytes)
}

/// Whether the editor shows `text` with soft wrap on.
pub fn wraps(text: &str) -> bool {
    let lines = line_count(text.bytes().filter(|&b| b == b'\n').count() as u64);
    lines <= LONG_LINE_MIN_LINES && has_line_over(text, LONG_LINE_BYTES)
}

/// The same for one line of `bytes` in a text of `lines` lines.
pub fn line_wraps(bytes: usize, lines: u64) -> bool {
    bytes > LONG_LINE_BYTES && lines <= LONG_LINE_MIN_LINES
}

/// Whether the file at `path` is opened as a tab that loads. A picture has no text to wait for, a file that is large
/// by its size is not read, and one that its head shows to be no text must not replace the preview. Blocking.
pub fn loads_in_its_tab(path: &Path) -> bool {
    loads_in_its_tab_with(path, &Limits::PRODUCT)
}

pub fn loads_in_its_tab_with(path: &Path, limits: &Limits) -> bool {
    if image_extension(path).is_some() {
        return false;
    }
    let sized = |meta: std::fs::Metadata| (LOADING_BAR_FROM..limits.size).contains(&meta.len());
    std::fs::metadata(path).is_ok_and(sized) && head_class(path) == Some(Ok(()))
}

/// Why the head of the file at `path` shows it to be no text; `None` when it cannot be read. Blocking.
pub fn head_class(path: &Path) -> Option<Result<(), OpenReason>> {
    let file = os::open_regular(path).ok()?;
    let mut head = Vec::new();
    file.take(HEAD as u64).read_to_end(&mut head).ok()?;
    Some(not_text(&head).map_or(Ok(()), Err))
}

pub(crate) fn head_encoding(head: &[u8]) -> Encoding {
    if head.starts_with(&UTF8_MARK) {
        Encoding::Utf8Bom
    } else if head.starts_with(&UTF16_LE_MARK) {
        Encoding::Utf16Le
    } else if head.starts_with(&UTF16_BE_MARK) {
        Encoding::Utf16Be
    } else {
        Encoding::Utf8
    }
}

/// The lower-case extension of `path` when it names an image (SVG is text and is not listed).
fn image_extension(path: &Path) -> Option<String> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    const IMAGES: [&str; 12] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "ico", "pbm", "pgm", "ppm"];
    (IMAGES.contains(&extension.as_str()) || extension == "pnm").then_some(extension)
}

/// Whether `head` starts with the magic bytes of the image kind `extension` names.
fn has_image_magic(extension: &str, head: &[u8]) -> bool {
    match extension {
        "png" => head.starts_with(b"\x89PNG\r\n\x1a\n"),
        "jpg" | "jpeg" => head.starts_with(&[0xFF, 0xD8, 0xFF]),
        "gif" => head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a"),
        "webp" => head.len() >= 12 && head.starts_with(b"RIFF") && &head[8..12] == b"WEBP",
        "bmp" => head.starts_with(b"BM"),
        "tif" | "tiff" => head.starts_with(b"II*\0") || head.starts_with(b"MM\0*"),
        "ico" => head.starts_with(&[0, 0, 1, 0]),
        _ => head.len() >= 2 && head[0] == b'P' && (b'1'..=b'6').contains(&head[1]),
    }
}

#[cfg(test)]
#[path = "file_tests.rs"]
mod file_tests;

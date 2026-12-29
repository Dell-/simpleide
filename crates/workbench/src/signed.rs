//! The door to the files of `.side`: what stands there is used only when this installation signed it.

mod key;
mod record;

use crate::places::Places;
use crate::side::{self, Baseline, CONCERNS, Document, Found, Seal, SideError, Standing, Stands, Written};
use crate::{keyvalue, os, private_file, recent};
use key::{Key, Message};
use record::{Line, Mark, Record};
use std::cell::Cell;
use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

const SHOWN_CHARACTERS: usize = 80;
pub(crate) const KEY_FILE: &str = "installation-key";

/// How long one process waits for another that makes the key or notes a version.
const LOCK_WAIT: Duration = Duration::from_secs(2);

/// The lock of the key and the records, held until the handle drops; its holder must not take it again.
fn lock(places: &Places) -> Result<File, SideError> {
    let path = places.state().join("signed.lock");
    let failed = |error: io::Error| SideError::Write { path: path.clone(), kind: error.kind() };
    os::ensure_private_dir(places.state()).map_err(failed)?;
    let lock = private_file::lock(&path, Instant::now() + LOCK_WAIT).map_err(failed)?;
    lock.ok_or_else(|| SideError::Locked { path: path.clone() })
}

/// Whether a notice about `path` is about the installation key, not the records.
pub(crate) fn is_key_file(path: &Path) -> bool {
    path.file_name() == Some(KEY_FILE.as_ref())
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Exactly `2 * N` hex digits.
fn from_hex<const N: usize>(text: &[u8]) -> Option<[u8; N]> {
    if text.len() != 2 * N {
        return None;
    }
    let mut bytes = [0; N];
    for (byte, pair) in bytes.iter_mut().zip(text.as_chunks::<2>().0) {
        *byte = keyvalue::hex_digit(pair[0])? << 4 | keyvalue::hex_digit(pair[1])?;
    }
    Some(bytes)
}

/// Versions of files in `.side`; it holds names and signatures, no content.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Versions(Vec<Version>);

#[derive(Debug, Clone, PartialEq, Eq)]
struct Version {
    /// `None` for a file that the app does not read.
    concern: Option<&'static str>,
    /// The path inside `.side` as it is safe to show.
    name: String,
    signature: key::Signature,
}

impl Versions {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether the app's own file `concern` is among them.
    pub fn has(&self, concern: &str) -> bool {
        self.0.iter().any(|version| version.concern == Some(concern))
    }

    /// Paths inside `.side`, the app's own files first, each through `shown_name`.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.files().map(|(_, name)| name)
    }

    /// `names`, each with its concern: a stray file can be named like one of them once its signs are dropped.
    pub fn files(&self) -> impl Iterator<Item = (Option<&'static str>, &str)> {
        let repeats =
            |at: usize| at > 0 && self.0[at].concern.is_some() && self.0[at - 1].concern == self.0[at].concern;
        (0..self.0.len()).filter(move |&at| !repeats(at)).map(|at| (self.0[at].concern, self.0[at].name.as_str()))
    }

    pub fn and(mut self, others: Versions) -> Versions {
        for version in others.0 {
            if !self.0.contains(&version) {
                self.0.push(version);
            }
        }
        // Stable: the app's own files first, the rest in the order they were found.
        self.0.sort_by_key(|version| (version.concern.is_none(), version.concern));
        self
    }
}

/// Somebody else's text made safe to show: no control or direction signs, 80 characters.
pub fn shown_name(text: &str) -> String {
    let unsafe_sign = |c: char| {
        c.is_control()
            || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    text.chars().filter(|&c| !unsafe_sign(c)).take(SHOWN_CHARACTERS).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    /// Neither signed nor refused: the question.
    pub arrived: Versions,
    /// The user stays on the defaults for these.
    pub refused: Versions,
    /// The app's own files that were deleted since they were last known. Only `check` fills it, once per deletion.
    pub gone: Vec<&'static str>,
    /// The first thing that could not be looked at, or the bound that was passed.
    pub unseen: Option<SideError>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Defaults,
    Accept,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Read {
    File(Document),
    /// The user stays on the defaults for it.
    Refused,
    /// `was_here`: this project had one, so a copy that an older build kept elsewhere does not count.
    Missing {
        was_here: bool,
    },
}

/// The opening's look at every file of `.side`. It alone makes the key, signs what an older build left and notes what
/// is gone or cannot be read.
pub fn check(places: &Places, project: &Path) -> Result<Look, SideError> {
    // A folder that is not there now must get no record: it would end what an older build left unasked.
    if !project.is_dir() {
        return Err(SideError::Read { path: project.to_path_buf(), kind: io::ErrorKind::NotFound });
    }
    let key = key::make(places)?;
    let record = Record::of(places, project)?;
    let (look, notes) = see(places, project, &key, record.as_ref(), true)?;
    if record.is_none() || !notes.is_empty() {
        record::append(places, project, &notes)?;
    }
    Ok(look)
}

/// The same look; it writes nothing.
pub fn look(places: &Places, project: &Path) -> Result<Look, SideError> {
    let key = key::load(places)?;
    let record = Record::of(places, project)?;
    let (look, _) = see(places, project, &key, record.as_ref(), false)?;
    Ok(look)
}

/// Holds for exactly these versions: a file that changed since is asked about again.
pub fn answer(places: &Places, project: &Path, versions: &Versions, answer: Answer) -> Result<(), SideError> {
    // Without the key that signed them, the versions cannot be kept.
    key::load(places)?;
    let lines: Vec<Line> = versions
        .0
        .iter()
        .map(|version| {
            let mark = match answer {
                Answer::Accept => Mark::Signed(version.signature),
                Answer::Defaults => Mark::Refused(version.signature),
            };
            Line { concern: version.concern, mark }
        })
        .collect();
    record::append(places, project, &lines)
}

pub fn read(places: &Places, project: &Path, concern: &'static str) -> Result<Read, SideError> {
    debug_assert!(CONCERNS.contains(&concern), "the record takes no line about {concern}");
    let key = key::load(places)?;
    let record = Record::of(places, project)?;
    let path = side::file(project, concern);
    // Read once: the bytes that are judged are the bytes that are returned.
    let stands = Stands::at(&path);
    let Some(found) = stands.found() else {
        let was_here = record.is_some_and(|record| record.last(concern).is_some());
        return Ok(Read::Missing { was_here });
    };
    let readable = matches!(found, Found::Lines(_));
    let signature = key.sign(Message::Concern { concern, found });
    let elsewhere = || record::signed_elsewhere(places, project, Some(concern), signature);
    let Some(mark) = mark_of(places, project, record.as_ref(), Some(concern), signature, elsewhere)? else {
        return Err(SideError::Unsigned { path });
    };
    if record.and_then(|record| record.version(Some(concern), signature)).is_none() {
        // Noted here for the next time; when it cannot be, the next look finds it elsewhere again.
        let _ = record::append(places, project, &[Line { concern: Some(concern), mark }]);
    }
    // An unreadable file answers with why, refused or not: its notice needs the reason.
    if readable && matches!(mark, Mark::Refused(_)) {
        return Ok(Read::Refused);
    }
    let document = stands.document(path)?;
    Ok(document.map_or(Read::Missing { was_here: true }, Read::File))
}

/// Whether `error`, of a read, lies in the concern's own file, not in the key or the record, and is no unknown version.
pub fn is_unreadable(project: &Path, concern: &'static str, error: &SideError) -> bool {
    error.path() == side::file(project, concern) && !matches!(error, SideError::Unsigned { .. })
}

/// Whether anything is at the path of the concern's file, readable and known or not.
pub fn stands(project: &Path, concern: &'static str) -> bool {
    side::file(project, concern).exists()
}

/// Whether what is read as the concern's file comes through a link, at the file or at `.side`.
pub fn is_linked(project: &Path, concern: &'static str) -> bool {
    side::is_link(&side::side_folder(project)) || side::is_link(&side::file(project, concern))
}

/// A restore of the user's own settings over a refused file is `answer` with `Defaults`, then this with no
/// `baseline`: a baseline equal to what the window holds would leave the file as it is.
pub fn write(
    places: &Places,
    project: &Path,
    concern: &'static str,
    document: &Document,
    baseline: Option<&Baseline>,
) -> Result<Written, SideError> {
    debug_assert!(CONCERNS.contains(&concern), "the record takes no line about {concern}");
    let key = key::load(places)?;
    let record = Record::of(places, project)?;
    let before = record.as_ref().and_then(|record| record.last(concern));
    let was_here = matches!(before, Some(Mark::Signed(_)));
    let seal = Recorded { places, project, concern, key, record, stood: Cell::new(false), signed: Cell::new(false) };
    match side::write_sealed(project, concern, document, baseline, &seal) {
        Ok(Written::Created(baseline)) if was_here => Ok(Written::Restored(baseline)),
        Err(error) if seal.signed.get() => {
            // The new signature names a file that never stood: the last line must say again what does, or the next
            // opening tells of a deletion that was none. The write's own error is the one to report.
            let stands = if seal.stood.get() {
                before.filter(|mark| matches!(mark, Mark::Refused(_)))
            } else {
                Some(Mark::Gone)
            };
            if let Some(mark) = stands {
                let _ = record::append(places, project, &[Line { concern: Some(concern), mark }]);
            }
            Err(error)
        }
        written => written,
    }
}

struct Recorded<'a> {
    places: &'a Places,
    project: &'a Path,
    concern: &'static str,
    key: Key,
    record: Option<Record>,
    /// A file was there.
    stood: Cell<bool>,
    /// A signature was noted.
    signed: Cell<bool>,
}

impl Seal for Recorded<'_> {
    fn standing(&self, found: Found) -> Standing {
        self.stood.set(true);
        let concern = Some(self.concern);
        let signature = self.key.sign(Message::Concern { concern: self.concern, found });
        let elsewhere = || record::signed_elsewhere(self.places, self.project, concern, signature);
        match mark_of(self.places, self.project, self.record.as_ref(), concern, signature, elsewhere) {
            Ok(Some(Mark::Signed(_))) => Standing::Signed,
            Ok(Some(Mark::Refused(_))) => Standing::Refused,
            Ok(Some(Mark::Gone) | None) | Err(_) => Standing::Unknown,
        }
    }

    fn sign(&self, bytes: &[u8]) -> Result<(), SideError> {
        let signature = self.key.sign(Message::Concern { concern: self.concern, found: Found::Lines(bytes) });
        let line = Line { concern: Some(self.concern), mark: Mark::Signed(signature) };
        record::append(self.places, self.project, &[line])?;
        self.signed.set(true);
        Ok(())
    }
}

/// What the project's own record says of a version, else "signed" when another project's record does. `record` was
/// read before the file, so an unknown version of a concern is looked for in the record once more: another window
/// notes its signature before its file stands.
fn mark_of(
    places: &Places,
    project: &Path,
    record: Option<&Record>,
    concern: Option<&str>,
    signature: key::Signature,
    elsewhere: impl FnOnce() -> Result<bool, SideError>,
) -> Result<Option<Mark>, SideError> {
    if let Some(mark) = record.and_then(|record| record.version(concern, signature)) {
        return Ok(Some(mark));
    }
    if elsewhere()? {
        return Ok(Some(Mark::Signed(signature)));
    }
    // No window writes a file that the app does not read, so none is noted just before its file stands.
    if concern.is_none() {
        return Ok(None);
    }
    Ok(Record::of(places, project)?.and_then(|record| record.version(concern, signature)))
}

/// Every file of `.side` judged, and the lines that `check` notes about them. `opening` is `check`'s look, which also
/// takes what an older build left and says what is gone or cannot be read.
fn see(
    places: &Places,
    project: &Path,
    key: &Key,
    record: Option<&Record>,
    opening: bool,
) -> Result<(Look, Vec<Line>), SideError> {
    let mut look = Look { arrived: Versions::default(), refused: Versions::default(), gone: Vec::new(), unseen: None };
    let mut notes = Vec::new();
    // Read once, and only for a version that the project's own record does not name.
    let mut others = None;
    let mut judge = |concern: Option<&str>, signature| {
        mark_of(places, project, record, concern, signature, || {
            if others.is_none() {
                others = Some(record::others(places, project)?);
            }
            Ok(record::signed_in(others.as_deref().unwrap_or_default(), concern, signature))
        })
    };
    let older_build = opening && record.is_none() && opened_before(places, project);
    // `.side` as a file holds nothing: nothing in it was deleted.
    let no_folder = fs::metadata(side::side_folder(project)).is_ok_and(|meta| !meta.is_dir());

    for concern in CONCERNS {
        let stands = Stands::at(&side::file(project, concern));
        let last = record.and_then(|record| record.last(concern));
        let Some(found) = stands.found() else {
            if opening && !no_folder && matches!(last, Some(Mark::Signed(_))) {
                look.gone.push(concern);
                notes.push(Line { concern: Some(concern), mark: Mark::Gone });
            }
            continue;
        };
        let readable = matches!(found, Found::Lines(_));
        let signature = key.sign(Message::Concern { concern, found });
        let version = || Version { concern: Some(concern), name: concern.to_string(), signature };
        let mark = match judge(Some(concern), signature)? {
            Some(mark) => mark,
            // No build from before the signatures wrote `keys` or `hidden`.
            None if older_build && readable && ![side::KEYS, side::HIDDEN].contains(&concern) => Mark::Signed(signature),
            // There is nothing to accept in it: noted, so that the next write replaces it.
            None if opening && !readable => Mark::Refused(signature),
            None => {
                look.arrived.0.push(version());
                continue;
            }
        };
        if last != Some(mark) {
            notes.push(Line { concern: Some(concern), mark });
        }
        if readable && matches!(mark, Mark::Refused(_)) {
            look.refused.0.push(version());
        }
    }

    let listing = side::entries(project);
    look.unseen = listing.unseen;
    for entry in listing.entries {
        let signature = key.sign(Message::Other { kind: entry.kind, path: &entry.path, content: &entry.content });
        let version = || {
            let parts: Vec<_> = entry.path.iter().map(|part| part.to_string_lossy()).collect();
            Version { concern: None, name: shown_name(&parts.join("/")), signature }
        };
        let Some(mark) = judge(None, signature)? else {
            look.arrived.0.push(version());
            continue;
        };
        if record.and_then(|record| record.version(None, signature)).is_none() {
            notes.push(Line { concern: None, mark });
        }
        if matches!(mark, Mark::Refused(_)) {
            look.refused.0.push(version());
        }
    }
    Ok((look, notes))
}

/// Whether the list of recent projects holds `project`: an older build opened it here.
fn opened_before(places: &Places, project: &Path) -> bool {
    // A list that cannot be read proves nothing, so everything is asked about.
    let (list, _) = recent::load(&recent::list_file(places));
    list.entries().iter().any(|entry| entry.path == project)
}

#[cfg(test)]
mod key_tests;
#[cfg(test)]
mod record_tests;
#[cfg(test)]
mod unsigned_tests;

//! The registry of running Claude Code processes: `sessions/<pid>.json`.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::home::ClaudeHome;
use crate::sessions::Fault;
use crate::state::{Status, WaitingFor};

/// One live process of Claude Code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryEntry {
    pub pid: u32,
    /// The process's start time as the file states it (`procStart`), in the unit `os::start_time` answers.
    pub proc_start: u64,
    pub session: String,
    pub cwd: String,
    pub status: Status,
    pub version: String,
    pub updated: Option<SystemTime>,
}

/// What a file held when it was read, keyed by `(length, modification time)` in `Known`.
#[derive(Debug, Clone)]
enum Parsed {
    Entry(RegistryEntry),
    Fault(Fault),
}

#[derive(Debug, Clone)]
struct Cached {
    length: u64,
    modified: SystemTime,
    parsed: Parsed,
}

/// What the last `read` knew of each file (length and modification time), to pass to the next one.
#[derive(Debug, Clone, Default)]
pub struct Known {
    files: HashMap<PathBuf, Cached>,
}

/// The live entries, the files that are faults, and what was read.
#[derive(Debug, Clone)]
pub struct Registry {
    pub entries: Vec<RegistryEntry>,
    pub faults: Vec<Fault>,
    known: Known,
}

impl Registry {
    /// What this read knew, to pass to the next `read`.
    pub fn known(&self) -> Known {
        self.known.clone()
    }
}

/// The live entries of `sessions/`. `start_time(pid)` is the live check (`None`: no such process); an entry whose
/// `procStart` differs from it is stale and left out.
pub fn read(home: &ClaudeHome, known: &Known, start_time: &dyn Fn(u32) -> Option<u64>) -> Registry {
    read_with(home, known, start_time, &|path| fs::read(path))
}

/// `read` with the file opener passed in (a unit test records every name it is asked to open).
pub(crate) fn read_with(
    home: &ClaudeHome,
    known: &Known,
    start_time: &dyn Fn(u32) -> Option<u64>,
    open: &dyn Fn(&Path) -> io::Result<Vec<u8>>,
) -> Registry {
    let mut registry = Registry { entries: Vec::new(), faults: Vec::new(), known: Known::default() };
    let Ok(dir) = fs::read_dir(home.dir().join("sessions")) else { return registry };
    let mut paths: Vec<PathBuf> = dir
        .flatten()
        .filter(|entry| entry.file_name().to_str().is_some_and(is_registry_name))
        .map(|entry| entry.path())
        .collect();
    paths.sort();
    for path in paths {
        let Some(cached) = read_file(&path, known, open) else { continue };
        match &cached.parsed {
            Parsed::Entry(entry) if start_time(entry.pid) == Some(entry.proc_start) => {
                registry.entries.push(entry.clone())
            }
            Parsed::Entry(_) => {}
            Parsed::Fault(fault) => registry.faults.push(fault.clone()),
        }
        registry.known.files.insert(path, cached);
    }
    registry
}

/// Absent registry is empty. An unreadable entry prevents ruling out a live session.
pub(crate) fn checked_entries(home: &ClaudeHome) -> io::Result<Vec<RegistryEntry>> {
    let dir = match crate::os::OwnedDirectory::open(&home.dir().join("sessions")) {
        Ok(dir) => dir,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut entries = Vec::new();
    for name in dir.names()? {
        let Some(stem) =
            name.to_str().filter(|name| is_registry_name(name)).and_then(|name| name.strip_suffix(".json"))
        else {
            continue;
        };
        let mut bytes = Vec::new();
        use std::io::Read;
        let limit = 64 * 1024;
        dir.file(&name)?.take(limit + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > limit {
            return Err(io::Error::other("registry entry exceeds the read limit"));
        }
        let value = serde_json::from_slice(&bytes)?;
        let Some(Parsed::Entry(parsed)) = parse(stem, &value) else {
            return Err(io::Error::other("incomplete registry entry"));
        };
        entries.push(parsed);
    }
    Ok(entries)
}

/// `<digits>.json` and nothing else: the `.key` files and every other name are never opened.
fn is_registry_name(name: &str) -> bool {
    name.strip_suffix(".json").is_some_and(|pid| !pid.is_empty() && pid.bytes().all(|byte| byte.is_ascii_digit()))
}

/// The file as known (unchanged length and modification time) or read now; `None` for a file that cannot be read or
/// does not parse yet (a cut write): it is skipped now and read again at the next `read`.
fn read_file(path: &Path, known: &Known, open: &dyn Fn(&Path) -> io::Result<Vec<u8>>) -> Option<Cached> {
    let metadata = fs::metadata(path).ok().filter(|metadata| metadata.is_file())?;
    let (length, modified) = (metadata.len(), metadata.modified().ok()?);
    if let Some(cached) = known.files.get(path).filter(|cached| cached.length == length && cached.modified == modified)
    {
        return Some(cached.clone());
    }
    let stem = path.file_stem()?.to_str()?;
    let value: Value = serde_json::from_slice(&open(path).ok()?).ok()?;
    Some(Cached { length, modified, parsed: parse(stem, &value)? })
}

/// The entry of a registry file named `<stem>.json`; a fault when the `pid` key is not the name's pid. `None` when a
/// key the entry needs is missing.
fn parse(stem: &str, value: &Value) -> Option<Parsed> {
    let text = |key: &str| value.get(key).and_then(Value::as_str);
    let pid = u32::try_from(value.get("pid")?.as_u64()?).ok()?;
    let session = text("sessionId")?.to_string();
    if pid.to_string() != stem {
        return Some(Parsed::Fault(Fault { session, reason: "pid mismatch".to_string() }));
    }
    let proc_start = text("procStart")?.parse().ok()?;
    Some(Parsed::Entry(RegistryEntry {
        pid,
        proc_start,
        session,
        cwd: text("cwd").unwrap_or_default().to_string(),
        status: status_of(text("status"), text("waitingFor")),
        version: text("version").unwrap_or_default().to_string(),
        updated: value
            .get("updatedAt")
            .and_then(Value::as_u64)
            .map(|millis| UNIX_EPOCH + Duration::from_millis(millis)),
    }))
}

/// A missing or unknown `status` is `Idle`; `waiting` keeps any `waitingFor` text as data.
fn status_of(status: Option<&str>, waiting_for: Option<&str>) -> Status {
    match status {
        Some("busy") => Status::Working,
        Some("waiting") => Status::Waiting(match waiting_for {
            Some("dialog open") => WaitingFor::DialogOpen,
            Some("permission prompt") => WaitingFor::PermissionPrompt,
            Some(other) => WaitingFor::Other(other.to_string()),
            None => WaitingFor::Missing,
        }),
        _ => Status::Idle,
    }
}

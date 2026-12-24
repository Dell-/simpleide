use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use agent_sessions::{SessionFault, SessionKey, SessionSummary};
use serde_json::Value;

use crate::os;
use crate::record::Record;
use crate::source::{Checkpoint, Header, Source, WINDOW_BYTES, bytes, complete, invalid, rows, uuid};

const DIRECTORY_ENTRIES: usize = 16384;

#[derive(Default)]
pub(crate) struct Catalog {
    pub paths: BTreeMap<String, Vec<PathBuf>>,
    pub faults: Vec<SessionFault>,
    pub incomplete: bool,
}

impl Catalog {
    pub fn read(root: &Path) -> Self {
        let mut catalog = Self::default();
        let mut budget = DIRECTORY_ENTRIES;
        catalog.scan(&root.join("sessions"), 0, &mut budget);
        catalog
    }

    fn scan(&mut self, dir: &Path, depth: usize, budget: &mut usize) {
        if *budget == 0 {
            if !self.incomplete {
                self.faults.push(fault(None, "Codex directory scan limit reached"));
            }
            self.incomplete = true;
            return;
        }
        let names = match os::names(dir, budget) {
            Ok(names) => names,
            Err(error) => {
                // A linked directory is outside the eligible set. Other scan failures can hide a competing history.
                if depth == 0 || error.kind() != io::ErrorKind::NotADirectory {
                    self.incomplete = true;
                }
                self.faults.push(fault(None, &format!("Codex session directory unavailable ({:?})", error.kind())));
                return;
            }
        };
        for name in names {
            if depth < 3 {
                let digits = if depth == 0 { 4 } else { 2 };
                if name.len() == digits && name.bytes().all(|byte| byte.is_ascii_digit()) {
                    self.scan(&dir.join(name), depth + 1, budget);
                }
                continue;
            }
            if let Some((id, supported)) = rollout_name(&name) {
                self.paths.entry(id.to_owned()).or_default().push(dir.join(&name));
                if !supported {
                    self.faults.push(fault(Some(id), "unsupported compressed or multi-rollout Codex source"));
                }
            }
        }
    }

    pub fn authoritative_path(&self, id: &str) -> io::Result<&Path> {
        if self.incomplete {
            return Err(invalid("Codex session discovery is incomplete"));
        }
        self.resolve(id)
    }

    pub fn resolve(&self, id: &str) -> io::Result<&Path> {
        let [path] = self.paths.get(id).map(Vec::as_slice).unwrap_or_default() else {
            return Err(invalid("missing or ambiguous Codex source"));
        };
        let supported = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(rollout_name)
            .is_some_and(|(_, supported)| supported);
        if !supported {
            return Err(invalid("Codex source representation unavailable"));
        }
        Ok(path)
    }
}

fn rollout_name(name: &str) -> Option<(&str, bool)> {
    let name = name.strip_prefix("rollout-")?;
    let base = name.strip_suffix(".jsonl");
    let body = base.or_else(|| name.strip_suffix(".jsonl.zst"))?;
    let stamp = body.get(..20)?;
    if !stamp.bytes().enumerate().all(|(index, byte)| match index {
        4 | 7 | 13 | 16 | 19 => byte == b'-',
        10 => byte == b'T',
        _ => byte.is_ascii_digit(),
    }) {
        return None;
    }
    let id = body.get(20..56)?;
    if !uuid(id) {
        return None;
    }
    let rest = &body[56..];
    if !rest.is_empty() && !rest.strip_prefix('_').is_some_and(uuid) {
        return None;
    }
    Some((id, base.is_some() && rest.is_empty()))
}

pub(crate) fn fault(id: Option<&str>, reason: &str) -> SessionFault {
    SessionFault { key: id.map(|id| SessionKey::new("codex", id)), reason: reason.to_owned() }
}

pub(crate) fn names(root: &Path) -> io::Result<HashMap<String, String>> {
    let mut file = match os::open_file(&root.join("session_index.jsonl")) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(HashMap::new()),
        Err(error) => return Err(error),
    };
    let stamp = os::stamp(&file.metadata()?)?;
    if stamp.len > WINDOW_BYTES {
        return Err(invalid("Codex name index exceeds the read limit"));
    }
    let data = bytes(&mut file, 0, stamp.len)?;
    let mut names = HashMap::new();
    for line in rows(complete(&data)) {
        let entry: Value = serde_json::from_slice(line)?;
        if let (Some(id), Some(name)) = (entry["id"].as_str(), entry["thread_name"].as_str()) {
            if name.trim().is_empty() {
                names.remove(id);
            } else {
                names.insert(id.to_owned(), name.to_owned());
            }
        }
    }
    if stamp != os::stamp(&file.metadata()?)? {
        return Err(invalid("Codex name index changed during read"));
    }
    Ok(names)
}

// Leave space for the header, the append checks and the new checkpoint in the 128 KiB Home limit.
const SUMMARY_PREFIX: u64 = 32 * 1024;
const SUMMARY_TAIL: u64 = 48 * 1024;
pub(crate) const SUMMARY_HEADER: u64 = 32 * 1024;

pub(crate) struct Summary {
    pub header: Header,
    pub checkpoint: Checkpoint,
    end: u64,
    prompt: Option<String>,
    last: SystemTime,
    ordinal: Option<u64>,
    damaged: bool,
    scanning: bool,
}

impl Summary {
    pub fn update(source: &mut Source, id: &str, existing: Option<Self>) -> io::Result<Self> {
        let header = &source.header;
        let mut end = header.end;
        let mut prompt = None;
        let mut last = header.first;
        let mut ordinal = header.ordinal;
        let mut damaged = header.partial;
        if let Some(existing) = existing
            && existing.header == source.header
            && existing.checkpoint.continues(source)?
        {
            end = existing.end;
            prompt = existing.prompt;
            last = existing.last;
            ordinal = existing.ordinal;
            damaged = existing.damaged;
        }

        let prefix_end = source.stamp.len.min(end + SUMMARY_PREFIX);
        let prefix = bytes(&mut source.file, end, prefix_end)?;
        let prefix = complete(&prefix);
        for line in rows(prefix) {
            let Ok(record) = Record::parse(line) else {
                damaged = true;
                continue;
            };
            if record.inherited_header() {
                continue;
            }
            if source.header.paginated {
                let next = record.ordinal();
                if ordinal.and_then(|value| value.checked_add(1)) != next || next.is_none() {
                    damaged = true;
                }
                if matches!((ordinal, next), (Some(previous), Some(next)) if next <= previous) {
                    continue;
                }
                ordinal = next.or(ordinal);
            }
            if record.is_inherited_context(&source.header) {
                continue;
            }
            if !record.valid(&source.header, id) || record.history_break() {
                damaged = true;
                continue;
            }
            last = last.max(record.at);
            if prompt.is_none() {
                prompt = record.prompt(&source.header);
            }
        }
        end += prefix.len() as u64;
        let scanning = prefix_end < source.stamp.len;
        if scanning {
            let from = source.stamp.len.saturating_sub(SUMMARY_TAIL).max(end);
            let data = bytes(&mut source.file, from, source.stamp.len)?;
            let mut tail = rows(complete(&data));
            if from > end {
                tail.next();
            }
            // The most recent complete valid row remains an activity hint even if the middle was skipped.
            for record in tail.rev().filter_map(|line| Record::parse(line).ok()) {
                if !record.inherited_header()
                    && !record.is_inherited_context(&source.header)
                    && record.valid(&source.header, id)
                    && !record.history_break()
                {
                    last = last.max(record.at);
                    break;
                }
            }
        }
        let checkpoint = source.checkpoint()?;
        source.stable()?;
        Ok(Self { header: source.header.clone(), checkpoint, end, prompt, last, ordinal, damaged, scanning })
    }

    pub fn limited(&self) -> bool {
        self.damaged || self.scanning
    }

    pub fn row(&self, id: &str, name: Option<&String>) -> SessionSummary {
        SessionSummary {
            key: SessionKey::new("codex", id),
            folder: self.header.cwd.clone(),
            title: Some(name.or(self.prompt.as_ref()).map_or(id, String::as_str).to_owned()),
            first: Some(self.header.first),
            last: Some(self.last),
        }
    }
}

pub(crate) struct Verification {
    pub stamp: os::Stamp,
    end: u64,
    ordinal: Option<u64>,
    drained: bool,
}

impl Verification {
    pub fn new(source: &Source) -> Self {
        Self { stamp: source.stamp, end: source.header.end, ordinal: source.header.ordinal, drained: false }
    }

    /// Verify just one bounded slice of this exact file generation.
    pub fn advance(&mut self, source: &mut Source, id: &str) -> io::Result<bool> {
        if self.drained {
            source.stable()?;
            return Ok(self.end == source.stamp.len);
        }
        if source.header.partial {
            return Err(invalid("Codex lineage is not verified for resume"));
        }
        let end = source.stamp.len.min(self.end + WINDOW_BYTES);
        let data = bytes(&mut source.file, self.end, end)?;
        let complete = complete(&data);
        if complete.is_empty() && data.len() as u64 > crate::source::LINE_BYTES {
            return Err(invalid("oversized Codex record"));
        }
        let mut ordinal = self.ordinal;
        for line in rows(complete) {
            let record = Record::parse(line)?;
            if record.inherited_header() {
                continue;
            }
            if source.header.paginated {
                let next = record.ordinal();
                if ordinal.and_then(|value| value.checked_add(1)) != next || next.is_none() {
                    return Err(invalid("discontinuous Codex history"));
                }
                ordinal = next;
            }
            if !record.valid(&source.header, id) || record.history_break() {
                return Err(invalid("unresolved Codex history record"));
            }
        }
        source.stable()?;
        self.ordinal = ordinal;
        self.end += complete.len() as u64;
        self.drained = end == source.stamp.len;
        Ok(self.end == source.stamp.len)
    }
}

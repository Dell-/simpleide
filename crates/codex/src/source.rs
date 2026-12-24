use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::os::{self, Stamp};

pub(crate) const LINE_BYTES: u64 = 256 * 1024;
pub(crate) const WINDOW_BYTES: u64 = 1024 * 1024;
const CHECKPOINT_BYTES: u64 = 4096;

pub(crate) fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

pub(crate) fn folder(path: &Path) -> Option<PathBuf> {
    (path.is_absolute() && !path.components().any(|part| part == Component::ParentDir))
        .then(|| path.components().collect())
}

pub(crate) fn uuid(id: &str) -> bool {
    id.len() == 36
        && id
            .bytes()
            .enumerate()
            .all(|(index, byte)| if [8, 13, 18, 23].contains(&index) { byte == b'-' } else { byte.is_ascii_hexdigit() })
}

/// Codex records use UTC timestamps with optional fractional seconds.
pub(crate) fn timestamp(value: &Value) -> Option<SystemTime> {
    let text = value.as_str()?.strip_suffix('Z')?;
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let stamp = whole.as_bytes();
    if stamp.len() != 19
        || stamp[4] != b'-'
        || stamp[7] != b'-'
        || stamp[10] != b'T'
        || stamp[13] != b':'
        || stamp[16] != b':'
        || fraction.len() > 9
        || (fraction.is_empty() && text.ends_with('.'))
    {
        return None;
    }
    let number = |start: usize, end: usize| {
        let digits = &stamp[start..end];
        digits
            .iter()
            .all(u8::is_ascii_digit)
            .then(|| digits.iter().fold(0, |value, digit| value * 10 + i64::from(*digit - b'0')))
    };
    let (year, month, day) = (number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    let leap = |year: i64| year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let months = [31, if leap(year) { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if !(1..=12).contains(&month)
        || !(1..=months[(month - 1) as usize]).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let years = year - 1970;
    let leap_days = |year: i64| year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400);
    let days =
        years * 365 + leap_days(year - 1) - leap_days(1969) + months[..(month - 1) as usize].iter().sum::<i64>() + day
            - 1;
    let secs = days * 86_400 + hour * 3600 + minute * 60 + second;
    let nanos = fraction.bytes().fold(0, |value, digit| value * 10 + u32::from(digit - b'0'))
        * 10_u32.pow(9 - fraction.len() as u32);
    let time = if secs >= 0 {
        UNIX_EPOCH.checked_add(Duration::from_secs(secs as u64))?
    } else {
        UNIX_EPOCH.checked_sub(Duration::from_secs(secs.unsigned_abs()))?
    };
    time.checked_add(Duration::from_nanos(u64::from(nanos)))
}

pub(crate) fn bytes(file: &mut File, from: u64, to: u64) -> io::Result<Vec<u8>> {
    let mut data = vec![0; (to - from) as usize];
    file.seek(SeekFrom::Start(from))?;
    file.read_exact(&mut data)?;
    Ok(data)
}

pub(crate) fn complete(data: &[u8]) -> &[u8] {
    data.iter().rposition(|byte| *byte == b'\n').map_or(&[], |last| &data[..=last])
}

pub(crate) fn rows(data: &[u8]) -> impl DoubleEndedIterator<Item = &[u8]> {
    data.split_inclusive(|byte| *byte == b'\n')
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Header {
    pub cwd: PathBuf,
    pub first: SystemTime,
    pub paginated: bool,
    pub ordinal: Option<u64>,
    pub partial: bool,
    pub first_local: Option<u64>,
    pub end: u64,
}

pub(crate) struct Source {
    pub file: File,
    pub stamp: Stamp,
    pub header: Header,
}

impl Source {
    pub fn open(path: &Path, id: &str) -> io::Result<Self> {
        let file = os::open_file(path)?;
        let stamp = os::stamp(&file.metadata()?)?;
        Self::from_file(file, stamp, id, LINE_BYTES)
    }

    pub fn from_file(mut file: File, stamp: Stamp, id: &str, header_limit: u64) -> io::Result<Self> {
        let mut line = Vec::new();
        BufReader::new((&mut file).take(header_limit)).read_until(b'\n', &mut line)?;
        if line.last() != Some(&b'\n') {
            return Err(invalid("missing or oversized Codex header"));
        }
        let value: Value = serde_json::from_slice(&line)?;
        let payload = &value["payload"];
        if value["type"] != "session_meta" || payload["id"] != id {
            return Err(invalid("Codex filename and first header disagree"));
        }
        if payload.get("account_scoped").is_some_and(|scope| scope != false) {
            return Err(invalid("Codex account scope is unverified"));
        }
        if payload["cli_version"] != "0.179.0" {
            return Err(invalid("unsupported Codex CLI version"));
        }
        let paginated = match payload.get("history_mode") {
            None => false,
            Some(mode) if mode == "legacy" => false,
            Some(mode) if mode == "paginated" => true,
            _ => return Err(invalid("unsupported Codex history mode")),
        };
        let cwd = payload["cwd"]
            .as_str()
            .and_then(|cwd| folder(Path::new(cwd)))
            .ok_or_else(|| invalid("invalid Codex creation directory"))?;
        let first = timestamp(&payload["timestamp"]).ok_or_else(|| invalid("invalid Codex creation timestamp"))?;
        let ordinal = value["ordinal"].as_u64();
        let first_local = payload["subagent_history_start_ordinal"].as_u64();
        let lineage = !payload["history_base"].is_null()
            || !payload["subagent_history_start_ordinal"].is_null()
            || !payload["forked_from_id"].is_null()
            || !payload["parent_thread_id"].is_null();
        if lineage && !paginated {
            return Err(invalid("legacy Codex lineage cannot be separated"));
        }
        let partial = lineage || (paginated && ordinal != Some(0));
        let header = Header { cwd, first, paginated, ordinal, partial, first_local, end: line.len() as u64 };
        Ok(Self { file, stamp, header })
    }

    pub fn stable(&self) -> io::Result<()> {
        if self.stamp != os::stamp(&self.file.metadata()?)? {
            return Err(invalid("Codex source changed during read"));
        }
        Ok(())
    }

    pub fn checkpoint(&mut self) -> io::Result<Checkpoint> {
        Ok(Checkpoint {
            stamp: self.stamp,
            start: bytes(&mut self.file, 0, self.stamp.len.min(CHECKPOINT_BYTES))?,
            end: bytes(&mut self.file, self.stamp.len.saturating_sub(CHECKPOINT_BYTES), self.stamp.len)?,
        })
    }
}

pub(crate) struct Checkpoint {
    pub stamp: Stamp,
    start: Vec<u8>,
    end: Vec<u8>,
}

impl Checkpoint {
    pub fn continues(&self, source: &mut Source) -> io::Result<bool> {
        if self.stamp == source.stamp {
            return Ok(true);
        }
        if self.stamp.identity != source.stamp.identity || self.stamp.len >= source.stamp.len {
            return Ok(false);
        }
        let old_len = self.stamp.len;
        Ok(bytes(&mut source.file, 0, self.start.len() as u64)? == self.start
            && bytes(&mut source.file, old_len - self.end.len() as u64, old_len)? == self.end)
    }
}

/// Advance at LF boundaries and leave unfinished bytes at the cursor for a later append.
pub(crate) fn forward(file: &mut File, start: u64, end: u64, limit: usize) -> io::Result<(Vec<u8>, bool)> {
    file.seek(SeekFrom::Start(start))?;
    let mut reader = BufReader::new(file.take(end - start));
    let mut data = Vec::new();
    for _ in 0..limit {
        let old = data.len();
        reader.read_until(b'\n', &mut data)?;
        if data.len() == old || data.last() != Some(&b'\n') {
            if (data.len() - old) as u64 > LINE_BYTES && start + data.len() as u64 == end {
                return Err(invalid("unfinished Codex record exceeds the read limit"));
            }
            data.truncate(old);
            return Ok((data, true));
        }
    }
    Ok((data, false))
}

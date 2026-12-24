use std::hash::{BuildHasher, RandomState};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use agent_sessions::{ConversationEntry, ConversationPage, ConversationReader};

use crate::catalog::Catalog;
use crate::record::Record;
use crate::source::{Checkpoint, Header, LINE_BYTES, Source, WINDOW_BYTES, bytes, complete, forward, invalid, rows};

static NEXT_READER: AtomicU64 = AtomicU64::new(1);

pub(crate) struct Reader {
    root: PathBuf,
    path: PathBuf,
    id: String,
    header: Header,
    checkpoint: Checkpoint,
    limit: usize,
    generation: u64,
    detail_hash: RandomState,
    before: u64,
    after: u64,
    ordinal: Option<u64>,
    loaded: bool,
    drained: bool,
}

impl Reader {
    pub fn new(root: PathBuf, path: PathBuf, id: String, mut source: Source, limit: usize) -> io::Result<Self> {
        let checkpoint = source.checkpoint()?;
        source.stable()?;
        Ok(Self {
            root,
            path,
            id,
            before: source.header.end,
            after: source.header.end,
            ordinal: source.header.ordinal,
            header: source.header,
            checkpoint,
            limit,
            generation: NEXT_READER.fetch_add(1, Ordering::Relaxed),
            detail_hash: RandomState::new(),
            loaded: false,
            drained: false,
        })
    }

    fn open(&self) -> io::Result<(Source, bool)> {
        let catalog = Catalog::read(&self.root);
        if catalog.authoritative_path(&self.id)? != self.path {
            return Err(invalid("Codex retained source moved"));
        }
        let mut source = Source::open(&self.path, &self.id)?;
        if source.header.cwd != self.header.cwd {
            return Err(invalid("Codex creation directory changed"));
        }
        let same = source.header == self.header && self.checkpoint.continues(&mut source)?;
        Ok((source, same))
    }

    fn reset(&mut self, mut source: Source, restarted: bool) -> io::Result<ConversationPage> {
        let end = source.stamp.len;
        let window = Backward::new(&mut source, end, self.limit)?;
        let checkpoint = source.checkpoint()?;
        source.stable()?;
        self.checkpoint = checkpoint;
        self.header = source.header;
        self.loaded = true;
        self.drained = true;
        self.generation = NEXT_READER.fetch_add(1, Ordering::Relaxed);
        self.before = window.start + window.skip as u64;
        self.after = window.start + window.data.len() as u64;
        let (mut entries, ordinal) = self.project(&window.data[window.skip..], self.before, window.ordinal);
        self.ordinal = ordinal;
        if self.header.partial {
            entries.insert(0, gap("unresolved Codex history base"));
        }
        Ok(ConversationPage { entries, restarted, ..ConversationPage::default() })
    }

    fn project(&self, data: &[u8], start: u64, mut ordinal: Option<u64>) -> (Vec<ConversationEntry>, Option<u64>) {
        let mut entries = Vec::new();
        let mut offset = start;
        for line in rows(data) {
            let at = offset;
            offset += line.len() as u64;
            let Ok(record) = Record::parse(line) else {
                entries.push(gap("malformed Codex record"));
                continue;
            };
            if record.inherited_header() {
                continue;
            }
            if self.header.paginated {
                let next = record.ordinal();
                if next.is_none() || ordinal.is_some_and(|previous| previous.checked_add(1) != next) {
                    entries.push(gap("discontinuous Codex history"));
                }
                if matches!((ordinal, next), (Some(previous), Some(next)) if next <= previous) {
                    continue;
                }
                ordinal = next.or(ordinal);
            }
            if record.is_inherited_context(&self.header) {
                continue;
            }
            if !record.valid(&self.header, &self.id) || record.history_break() {
                entries.push(gap("unresolved Codex history record"));
                continue;
            }
            if let Some(entry) =
                record.entry(&self.header, || format!("{}:{at}:{}", self.generation, self.detail_hash.hash_one(line)))
            {
                entries.push(entry);
            }
        }
        (entries, ordinal)
    }
}

impl ConversationReader for Reader {
    fn tail(&mut self) -> io::Result<ConversationPage> {
        let (source, same) = self.open()?;
        self.reset(source, self.loaded && !same)
    }

    fn before(&mut self) -> io::Result<ConversationPage> {
        let (mut source, same) = self.open()?;
        if !self.loaded || !same {
            return self.reset(source, self.loaded);
        }
        let window = Backward::new(&mut source, self.before, self.limit)?;
        source.stable()?;
        self.before = window.start + window.skip as u64;
        let (entries, _) = self.project(&window.data[window.skip..], self.before, window.ordinal);
        Ok(ConversationPage { entries, ..ConversationPage::default() })
    }

    fn follow(&mut self) -> io::Result<ConversationPage> {
        let (mut source, same) = self.open()?;
        if !self.loaded || !same {
            return self.reset(source, self.loaded);
        }
        if source.stamp == self.checkpoint.stamp && self.drained {
            return Ok(ConversationPage::default());
        }
        let end = source.stamp.len.min(self.after + WINDOW_BYTES);
        let (data, drained) = forward(&mut source.file, self.after, end, self.limit)?;
        let checkpoint = source.checkpoint()?;
        source.stable()?;
        let (entries, ordinal) = self.project(&data, self.after, self.ordinal);
        self.after += data.len() as u64;
        self.drained = drained && end == source.stamp.len;
        self.ordinal = ordinal;
        self.checkpoint = checkpoint;
        Ok(ConversationPage { entries, ..ConversationPage::default() })
    }

    fn detail(&self, token: &str) -> io::Result<String> {
        let (generation, rest) = token.split_once(':').ok_or_else(|| invalid("invalid Codex detail token"))?;
        let (offset, hash) = rest.split_once(':').ok_or_else(|| invalid("invalid Codex detail token"))?;
        let offset: u64 = offset.parse().map_err(|_| invalid("invalid Codex detail offset"))?;
        if generation.parse::<u64>() != Ok(self.generation)
            || !self.loaded
            || !(self.before..self.after).contains(&offset)
        {
            return Err(invalid("stale Codex detail token"));
        }
        let (mut source, same) = self.open()?;
        if !same || bytes(&mut source.file, offset - 1, offset)? != b"\n" {
            return Err(invalid("stale Codex detail source"));
        }
        let end = self.after.min(offset + LINE_BYTES);
        let data = bytes(&mut source.file, offset, end)?;
        let line = rows(complete(&data)).next().ok_or_else(|| invalid("incomplete Codex detail record"))?;
        if hash.parse::<u64>() != Ok(self.detail_hash.hash_one(line)) {
            return Err(invalid("stale Codex detail record"));
        }
        let record = Record::parse(line)?;
        source.stable()?;
        if record.is_inherited_context(&self.header) || !record.valid(&self.header, &self.id) {
            return Err(invalid("foreign Codex detail record"));
        }
        record.detail(&self.header).ok_or_else(|| invalid("Codex detail unavailable"))
    }
}

struct Backward {
    data: Vec<u8>,
    start: u64,
    skip: usize,
    ordinal: Option<u64>,
}

impl Backward {
    fn new(source: &mut Source, end: u64, limit: usize) -> io::Result<Self> {
        let floor = source.header.end;
        let mut size = 8192;
        let (from, mut data) = loop {
            let from = end.saturating_sub(size).max(floor);
            let data = bytes(&mut source.file, from, end)?;
            // Include a preceding row to check continuity across a page boundary.
            if from == floor
                || size == WINDOW_BYTES
                || data.iter().filter(|byte| **byte == b'\n').take(limit + 2).count() == limit + 2
            {
                break (from, data);
            }
            size *= 2;
        };
        data.truncate(complete(&data).len());
        let alignment = if from == floor {
            0
        } else {
            rows(&data).next().ok_or_else(|| invalid("Codex record exceeds the history window"))?.len()
        };
        let mut earlier = 0;
        let mut skip = data.len();
        for (index, byte) in data[alignment..].iter().enumerate().rev() {
            if *byte == b'\n' && alignment + index + 1 != data.len() {
                earlier += 1;
                if earlier == limit {
                    skip = alignment + index + 1;
                    break;
                }
            }
        }
        if earlier < limit {
            skip = alignment;
        }
        if skip == data.len() && from > floor {
            return Err(invalid("Codex record exceeds the history window"));
        }
        let ordinal = rows(&data[alignment..skip])
            .rev()
            .filter_map(|line| Record::parse(line).ok())
            .find_map(|record| record.ordinal())
            .or_else(|| (from == floor).then_some(source.header.ordinal).flatten());
        Ok(Self { data, start: from, skip, ordinal })
    }
}

fn gap(kind: &str) -> ConversationEntry {
    ConversationEntry::Unknown { kind: kind.to_owned() }
}

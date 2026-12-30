//! This window's own record file: written for a hand-over, removed when it ends.

use std::io;
use std::path::{Path, PathBuf};

use contract::{KeptState, LaunchFacts};
use workbench::private_file;
use workbench::record::{self, Entry, RecordError, WindowRecord};

/// The record file of one hand-over: removed when dropped, so also when the write's answer is nobody's any more.
pub(super) struct Record(pub(super) PathBuf);

impl Record {
    /// Removes the file now; true when it was gone already, so the new window has deleted it. Any other failure
    /// means that it was there.
    pub(super) fn remove(mut self) -> bool {
        remove_record(&std::mem::take(&mut self.0))
    }
}

impl Drop for Record {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            remove_record(&self.0);
        }
    }
}

fn remove_record(path: &Path) -> bool {
    let Err(error) = record::remove(path) else { return false };
    let gone = error.kind() == io::ErrorKind::NotFound;
    if !gone {
        log::warn!("cannot remove {}: {error}", path.display());
    }
    gone
}

pub(super) fn records_folder(facts: &dyn LaunchFacts) -> Option<PathBuf> {
    private_file::kind_folder(&|name| facts.var(name), "windows")
}

/// Blocking (files).
pub(super) fn write_record(
    records: Option<PathBuf>,
    folder: PathBuf,
    states: Vec<(&'static str, KeptState)>,
) -> io::Result<Record> {
    let records = records.ok_or_else(|| io::Error::other("there is no state folder"))?;
    let pid = std::process::id();
    let start = record::process_start(pid)?;
    let mut head = Vec::new();
    for (component, state) in states {
        head.push(Entry::State { component: component.to_string(), value: state.text.into_bytes() });
        for pid in state.processes {
            let start = record::process_start(pid)?;
            head.push(Entry::Process { component: component.to_string(), pid, start });
        }
    }
    let record = WindowRecord { folder: Some(folder), head, layout: None };
    match record::write(&records, pid, start, &record) {
        Ok(path) => Ok(Record(path)),
        Err(RecordError::Io(error)) => Err(error),
        Err(RecordError::Unreadable { .. }) => Err(io::ErrorKind::InvalidData.into()),
    }
}

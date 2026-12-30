//! The way of a claimed leftover back among the records.

use std::io;
use std::path::{Path, PathBuf};

use super::{
    Entry, file_name, parse_file_name, put_back_as, read_unfollowed, records_dir, rewrite, same_process, take_back,
};

/// What becomes of the line that asks for a part to be brought back.
pub enum Back<'a> {
    Keep,
    Drop,
    Set(&'a str),
}

/// Puts the claimed `files` of one leftover, the newest first, back: all of them or none, the newest last, and gives
/// their new paths. A file whose writer lives stays claimed, unless `beside_writer`: then it goes too, under the
/// writer's pid with another start time.
pub fn put_back_left(files: &[PathBuf], back: Back, beside_writer: bool) -> io::Result<Vec<PathBuf>> {
    let mut moved = Vec::new();
    for claimed in files.iter().rev() {
        match put_back_one(claimed, &back, beside_writer) {
            Ok(path) => moved.extend(path.map(|path| (claimed, path))),
            Err(error) => {
                for (claimed, path) in moved {
                    // Fails where another claimer has the file by now: it is that one's.
                    let _ = take_back(&path, claimed);
                }
                return Err(error);
            }
        }
    }
    Ok(moved.into_iter().rev().map(|(_, path)| path).collect())
}

/// None where the file stays claimed, or is gone.
fn put_back_one(claimed: &Path, back: &Back, beside_writer: bool) -> io::Result<Option<PathBuf>> {
    let name = claimed.file_name().and_then(|name| name.to_str()).and_then(parse_file_name);
    let (Some(dir), Some((pid, start))) = (records_dir(claimed), name) else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    let lives = same_process(pid, start);
    if lives && !beside_writer {
        return Ok(None);
    }
    mark(claimed, pid, start, back)?;
    // A name of the writer's pid with a start time it does not have reads as a gone writer's.
    let mut under = if lives { start + 1 } else { start };
    loop {
        if under == start || !same_process(pid, under) {
            match put_back_as(claimed, dir.join(file_name(pid, under))) {
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                moved => return moved,
            }
        }
        under += 1;
    }
}

fn mark(claimed: &Path, pid: u32, start: u64, back: &Back) -> io::Result<()> {
    let asks = |entry: &Entry| matches!(entry, Entry::Unknown { key, .. } if key == "back");
    let mut record = match back {
        Back::Keep => return Ok(()),
        _ => read_unfollowed(claimed)?,
    };
    match back {
        Back::Set(component) => {
            let line = Entry::Unknown { key: "back".to_string(), value: component.as_bytes().to_vec() };
            if !record.head.contains(&line) {
                record.head.push(line);
            }
        }
        _ => record.head.retain(|entry| !asks(entry)),
    }
    rewrite(claimed, pid, start, &record)
}

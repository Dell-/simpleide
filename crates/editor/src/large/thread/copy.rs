//! The copy waiting slot of the tab's thread and its answer.

use std::io::{self, ErrorKind};

use super::{Looked, Open, Reply, What, Worker};
use crate::large::{Place, bom_len};

/// The most bytes of the file a copy takes, and the most bytes of text it gives.
const MOST: usize = 16 * 1024 * 1024;

/// An end of what is copied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEnd {
    /// A byte offset of the file; past its end stands for its end.
    Byte(u64),
    /// `chars` characters of the decoded text of the row starting at `row`, U+FFFD counted as one, so that the row's
    /// character count is the end of its text, before its line ending.
    Chars { row: Place, chars: usize },
}

/// The text of a copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copied {
    /// The bytes between the ends, decoded by the file's encoding: line endings as in the file, invalid input U+FFFD,
    /// no BOM.
    pub text: String,
    /// One of the two bounds, 16 MiB of the file's bytes or of the text, cut it, at a whole character.
    pub cut: bool,
}

pub(super) struct Copying {
    pub(super) seq: u64,
    from: TextEnd,
    to: TextEnd,
    open: Open,
    read: Option<ReadSoFar>,
}

impl Copying {
    pub(super) fn new(seq: u64, from: TextEnd, to: TextEnd, open: Open) -> Copying {
        Copying { seq, from, to, open, read: None }
    }
}

struct ReadSoFar {
    at: u64,
    end: u64,
    /// `end`, or the byte bound before it.
    stop: u64,
    text: String,
}

impl Worker {
    pub(super) fn byte_of(&mut self, end: TextEnd) -> io::Result<u64> {
        Ok(match end {
            TextEnd::Byte(byte) => byte.min(self.len).max(bom_len(&self.format)),
            TextEnd::Chars { row, chars } => self.reader.read_row_to(row, chars)?.0.bytes.end,
        })
    }

    /// Takes the waiting copy a step further. True when it did something.
    pub(super) fn answer_copy(&mut self, reply: &dyn Fn(Reply)) -> bool {
        let Some(mut copy) = self.copy.take() else { return false };
        let seq = copy.seq;
        if self.gone {
            reply(Reply::Copied { seq, copied: None });
            return true;
        }
        let read = match self.copy_block(&mut copy) {
            Ok(None) => {
                self.copy = Some(copy);
                return true;
            }
            Ok(Some(copied)) => Ok(copied),
            Err(error) => Err(error.kind()),
        };
        // A rewrite not yet reported must not put bytes of the new file, cut at old offsets, on the clipboard.
        let looked = self.look_at(copy.open);
        if looked != Looked::Same {
            reply(Reply::Looked(looked));
        }
        match read {
            _ if looked.drops_offsets() => reply(Reply::Copied { seq, copied: None }),
            // Ends naming one byte hold nothing, and nothing must not replace what the clipboard holds.
            Ok(copied) => reply(Reply::Copied { seq, copied: Some(copied).filter(|copied| !copied.text.is_empty()) }),
            Err(kind) => reply(Reply::Failed(What::Copy(seq), kind)),
        }
        true
    }

    /// Decodes about a block more; the text once all of it is read.
    fn copy_block(&mut self, copy: &mut Copying) -> io::Result<Option<Copied>> {
        let read = match &mut copy.read {
            Some(read) => read,
            None => {
                let (from, to) = (self.byte_of(copy.from)?, self.byte_of(copy.to)?);
                // Rows cut from elsewhere overlap, so the ends can be asked for in the other order.
                let (at, end) = (from.min(to), from.max(to));
                let stop = end.min(at + MOST as u64);
                copy.read.insert(ReadSoFar { at, end, stop, text: String::new() })
            }
        };
        let turn = read.at + self.setup.block as u64;
        while read.at < read.stop && read.at < turn {
            let (character, size) = self.reader.char_at(read.at, read.end)?.ok_or(ErrorKind::UnexpectedEof)?;
            let next = read.at + size as u64;
            if next > read.stop || read.text.len() + character.len_utf8() > MOST {
                return Ok(Some(Copied { text: std::mem::take(&mut read.text), cut: true }));
            }
            read.text.push(character);
            read.at = next;
        }
        let done = read.at >= read.stop;
        Ok(done.then(|| Copied { text: std::mem::take(&mut read.text), cut: read.stop < read.end }))
    }
}

//! The look of the tab's thread at its file: another version is taken over through a new handle.

use std::io::{self, ErrorKind};

use super::{Looked, Open, Worker};
use crate::file::{self, Endings, TextFormat};
use crate::large::{LineIndex, Reader, Refresh, Source, read_full};

pub(super) fn head_format<S: Source>(source: &mut S) -> io::Result<TextFormat> {
    let mut head = [0; 3];
    let read = read_full(source, 0, &mut head)?;
    Ok(TextFormat { encoding: file::head_encoding(&head[..read]), endings: Endings::None, exact: true })
}

/// Stands for the handle of a file that is gone. Nothing reads it.
struct NoFile;

impl Source for NoFile {
    fn len(&self) -> io::Result<u64> {
        Err(ErrorKind::NotFound.into())
    }

    fn read_at(&mut self, _: u64, _: &mut [u8]) -> io::Result<usize> {
        Err(ErrorKind::NotFound.into())
    }
}

impl Worker {
    pub(super) fn look_at(&mut self, open: Open) -> Looked {
        let (mut source, stamp) = match open() {
            Ok(opened) => opened,
            Err(error)
                if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory | ErrorKind::InvalidInput) =>
            {
                self.gone = true;
                // An open handle would keep a deleted name from coming back on Windows.
                self.read_from(Box::new(NoFile));
                return Looked::Gone;
            }
            Err(_) => return Looked::Same,
        };
        let len = stamp.len;
        let Ok(refresh) = self.index.refresh(&mut source, stamp.clone()) else { return Looked::Same };
        if refresh == Refresh::Kept && !self.gone {
            return Looked::Same;
        }
        if refresh == Refresh::Rebuilt {
            // A head that cannot be read fails again at the first rows, which says so.
            self.format = head_format(&mut source).unwrap_or(self.format);
            self.index = LineIndex::new(self.format, self.setup.block, self.setup.step, stamp);
            if let Some(painter) = &mut self.painter {
                painter.restart();
            }
        }
        (self.len, self.gone, self.scan_failed) = (len, false, false);
        self.read_from(source);
        self.find_in_changed(refresh);
        Looked::Changed { refresh, len }
    }

    /// Reads from `source` from now on. What was asked of the version before is dropped, for the view asks again; the
    /// cache, which holds a short last block for good, goes with the old reader.
    fn read_from(&mut self, source: Box<dyn Source + Send>) {
        self.reader = Reader::new(source, self.format, self.setup.block, self.setup.cache_bound);
        (self.wanted, self.reveal, self.view, self.unnumbered) = (None, None, None, None);
        self.unmarked = None;
    }
}

//! A settings file that exists twice: the user's own in the state folder, and a project's in its `.side`.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::places::Places;
use crate::project_text::LOCKED_REASON;
use crate::side::{self, Document, Pairs, SideError, Written};
use crate::signed::{self, Read};
use crate::{os, private_file};

/// One such file: its name in both places, and the `#` line it starts with.
#[derive(Clone, Copy, Debug)]
pub struct LevelFile {
    pub name: &'static str,
    pub header: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LevelError {
    Lock { path: PathBuf },
    File(SideError),
}

impl LevelError {
    pub fn path(&self) -> &Path {
        match self {
            LevelError::Lock { path } => path,
            LevelError::File(error) => error.path(),
        }
    }

    /// Why, as a notice says it.
    pub fn reason(&self) -> String {
        match self {
            LevelError::Lock { .. } => LOCKED_REASON.into(),
            LevelError::File(error) => error.reason(),
        }
    }
}

/// What a project's file holds for this installation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectLines {
    /// None for a file that never was.
    Lines(Pairs),
    /// The user stays on the defaults for the file.
    Refused,
    /// This project had the file, and it is gone.
    Deleted,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProjectChange {
    /// The file on the disk was in use, so the change was made to its lines.
    pub in_use: bool,
    /// The file was deleted outside and is made again.
    pub restored: bool,
}

impl LevelFile {
    pub fn global(&self, places: &Places) -> PathBuf {
        places.state().join(self.name)
    }

    /// `None`: no file.
    pub fn read_global(&self, places: &Places) -> Result<Option<Pairs>, LevelError> {
        match side::read_document(self.global(places)) {
            Ok(document) => Ok(document.map(|document| document.pairs())),
            // A file stands where the folder should be, so there is no such file; the first write tells what is wrong.
            Err(SideError::Read { kind: io::ErrorKind::NotADirectory, .. }) => Ok(None),
            Err(error) => Err(LevelError::File(error)),
        }
    }

    /// Puts what `change` makes of the file's pairs in their place; `deadline` bounds the wait for the lock. A file that
    /// is not lines is set aside first and counts as none. `None` from `change` leaves the file as it is.
    pub fn change_global<T>(
        &self,
        places: &Places,
        deadline: Instant,
        change: impl FnOnce(Option<&Pairs>) -> (Option<Pairs>, T),
    ) -> Result<T, LevelError> {
        let state = places.state();
        os::ensure_private_dir(state).map_err(|error| write_error(state, &error))?;
        let file = self.global(places);
        let lock_file = state.join(format!("{}.lock", self.name));
        let locked = private_file::lock(&lock_file, deadline).map_err(|error| write_error(&lock_file, &error))?;
        let Some(_lock) = locked else {
            return Err(LevelError::Lock { path: file });
        };
        let current = match self.read_global(places) {
            Ok(pairs) => pairs,
            Err(_) => {
                private_file::move_aside(&file).map_err(|error| write_error(&file, &error))?;
                None
            }
        };
        let (pairs, made) = change(current.as_ref());
        if let Some(pairs) = pairs.filter(|pairs| current.as_ref() != Some(pairs)) {
            private_file::write_file(&file, side::render(self.header, &pairs))
                .map_err(|error| write_error(&file, &error))?;
        }
        Ok(made)
    }

    /// The lines of the project's file, used only as far as `signed` knows it.
    pub fn read_project(&self, places: &Places, project: &Path) -> Result<ProjectLines, LevelError> {
        Ok(match signed::read(places, project, self.name).map_err(LevelError::File)? {
            Read::File(document) => ProjectLines::Lines(document.pairs()),
            Read::Missing { was_here: false } => ProjectLines::Lines(Pairs::new()),
            Read::Refused => ProjectLines::Refused,
            Read::Missing { was_here: true } => ProjectLines::Deleted,
        })
    }

    /// `held`: the lines that the window has from its last read. A file in use is changed; in place of any other that
    /// may be written, `held` changed makes the whole file. `restores`: `change` changes nothing, only a file that is not
    /// in use is to be written.
    pub fn change_project<T>(
        &self,
        places: &Places,
        project: &Path,
        held: &Pairs,
        restores: bool,
        change: impl FnOnce(&Pairs) -> (Document, T),
    ) -> Result<(ProjectChange, T), LevelError> {
        let on_disk = match signed::read(places, project, self.name) {
            Ok(Read::File(document)) => Some(document),
            Ok(Read::Refused | Read::Missing { .. }) => None,
            // An opening found it unreadable and told of it, so it is replaced like a refused one.
            Err(error) if signed::is_unreadable(project, self.name, &error) => None,
            Err(error) => return Err(LevelError::File(error)),
        };
        let current = match &on_disk {
            // No line of a file elsewhere is copied into the project.
            Some(_) if signed::is_linked(project, self.name) => Pairs::new(),
            Some(document) => document.pairs(),
            None => held.clone(),
        };
        let (document, made) = change(&current);
        let pairs = document.pairs();
        let unchanged = match &on_disk {
            Some(on_disk) => restores || pairs == on_disk.pairs(),
            // Nothing held and nothing to say: no `.side` is made for it, but what stands there is written over when asked.
            None => held.is_empty() && pairs.is_empty() && !(restores && signed::stands(project, self.name)),
        };
        let mut done = ProjectChange { in_use: on_disk.is_some(), restored: false };
        if !unchanged {
            let baseline = on_disk.as_ref().and_then(Document::baseline);
            let written = signed::write(places, project, self.name, &document, baseline.as_ref());
            done.restored = matches!(written.map_err(LevelError::File)?, Written::Restored(_));
        }
        Ok((done, made))
    }
}

fn write_error(path: &Path, error: &io::Error) -> LevelError {
    LevelError::File(side::write_error(path, error))
}

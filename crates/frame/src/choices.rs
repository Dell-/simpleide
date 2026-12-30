//! The components switched off, as the user's file holds them: the one place that joins its format and the file.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use component_set::Choices;
use component_set::settings;
use contract::LaunchFacts;
use workbench::components_file::{self, FileError};
use workbench::places::Places;

/// As long as a notice says the file stayed locked.
const LOCK_WAIT: Duration = Duration::from_secs(2);

/// The user's choices; every part is on without a file. A file that cannot be read is an error and stays as it is.
pub fn read(app_home: &Path) -> Result<Choices, FileError> {
    components_file::read(app_home, settings::parse).map(|found| found.choices().clone())
}

/// What of the user's was not had, so that every part counts as on.
pub(crate) enum NotHad {
    File(FileError),
    /// The program's own folder, which the file stands in.
    Folder(FileError),
}

/// The choices a launch runs with: every part is on without a home, and with a file or a folder that is refused,
/// whose error comes with them.
pub(crate) fn for_launch(facts: &dyn LaunchFacts) -> (Choices, Option<NotHad>) {
    let error = match facts.app_home() {
        Ok(app_home) => match read(&app_home) {
            Ok(choices) => return (choices, None),
            Err(error) => Some(NotHad::File(error)),
        },
        Err(why) => refused_folder(facts, &why).map(NotHad::Folder),
    };
    (Choices::all_on(), error)
}

/// The folder that could not be made or reached; none for a user without a home.
pub(crate) fn refused_folder(facts: &dyn LaunchFacts, why: &str) -> Option<FileError> {
    let path = Places::app_home_path(&|name| facts.var(name))?;
    let prefix = format!("{}: ", path.display());
    let reason = why.strip_prefix(&prefix).unwrap_or(why).to_string();
    Some(FileError { path, reason })
}

/// Saves each named part as on (`true`) or off; the others stay as the file has them now. A file that was not
/// understood is set aside: its new path is returned.
pub fn switch(app_home: &Path, switched: &[(&str, bool)]) -> Result<Option<PathBuf>, FileError> {
    components_file::change(app_home, Instant::now() + LOCK_WAIT, settings::parse, |found| {
        let mut choices = found.choices().clone();
        apply(&mut choices, switched.iter().copied());
        found.with_choices(choices).render()
    })
}

pub(crate) fn apply<'a>(choices: &mut Choices, switched: impl Iterator<Item = (&'a str, bool)>) {
    for (id, on) in switched {
        if on { choices.set_on(id) } else { choices.set_off(id) }
    }
}

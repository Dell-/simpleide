//! What gone windows left in the records folder.

use std::io;
use std::path::PathBuf;

use contract::LaunchFacts;
use gpui_kit::App;
use workbench::record;

use super::own_record::{Record, records_folder};

/// Removes what gone windows left in the records folder: a record holds folders and tab labels, and after a crash
/// nothing reads it. `read` stays: this launch may still need it when its writer has crashed.
pub(super) fn remove_gone_records(facts: &dyn LaunchFacts, read: Option<PathBuf>, cx: &App) {
    let Some(records) = records_folder(facts) else { return };
    cx.background_executor()
        .spawn(async move {
            let gone = match record::list_gone(&records) {
                Ok(gone) => gone,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return,
                Err(error) => return log::warn!("cannot list {}: {error}", records.display()),
            };
            gone.into_iter().filter(|path| Some(path) != read.as_ref()).map(Record).for_each(drop);
        })
        .detach();
}

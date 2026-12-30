//! What gone windows left in the records folder.

use std::io;
use std::path::PathBuf;

use contract::LaunchFacts;
use gpui_kit::App;
use workbench::record;

use super::own_record::records_folder;

/// Removes what gone windows left in the records folder, as far as it names no living process that no living window's
/// record names: a record holds folders and tab labels. `read` stays: this launch may still need it when its writer has crashed.
pub(super) fn remove_gone_records(facts: &dyn LaunchFacts, read: Option<PathBuf>, cx: &App) {
    let Some(records) = records_folder(facts) else { return };
    cx.background_executor()
        .spawn(async move {
            match record::sweep(&records, read.as_deref()) {
                Ok(failed) => {
                    for (path, error) in failed {
                        log::warn!("cannot sweep {}: {error}", path.display());
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => log::warn!("cannot list {}: {error}", records.display()),
            }
        })
        .detach();
}

//! The words of the Updates component: plain values of this crate, from plain input, so the texts
//! are tested without a window. A path arrives as text that is already shown (the caller applies `display_path`).

use std::io::ErrorKind;
use std::ops::Range;

use crate::RestartCause;

/// One message: the title, the detail and the part of the title that is a path. The update messages have no path
/// in the detail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub title: String,
    pub detail: String,
    pub path: Option<Range<usize>>,
}

/// Why the new window did not come up: what `{reason}` of the restart messages says. The system's reasons start with a
/// capital ("Permission denied"); the texts use lower case.
pub enum RestartReason<'a> {
    /// The program could not be started: the system's reason.
    Spawn(&'a str),
    /// It started and ended: the exit status.
    Exited(&'a str),
    /// It gave no answer in time.
    Timeout,
}

impl<'a> From<&'a RestartCause> for RestartReason<'a> {
    fn from(cause: &'a RestartCause) -> Self {
        match cause {
            RestartCause::Spawn(reason) => RestartReason::Spawn(reason),
            RestartCause::Exited(status) => RestartReason::Exited(status),
            RestartCause::Timeout => RestartReason::Timeout,
        }
    }
}

impl RestartReason<'_> {
    fn words(&self) -> String {
        match self {
            RestartReason::Spawn(reason) => lower_first(reason).trim_end_matches('.').to_string(),
            RestartReason::Exited(status) => format!("the new window ended ({status})"),
            RestartReason::Timeout => "no answer after 10 s".into(),
        }
    }
}

fn message(title: String, detail: String) -> Message {
    Message { title, detail, path: None }
}

/// `path` is the manifest's path as shown; `reason` what the manifest reader reported.
pub fn cannot_read_update(path: &str, reason: &str, current: &str) -> Message {
    let reason = reason.trim_end_matches('.');
    let prefix = "Cannot read the update ";
    Message {
        title: format!("{prefix}{path}: {reason}."),
        detail: format!("This window keeps running {current}. The update is ignored until it is published again."),
        path: Some(prefix.len()..prefix.len() + path.len()),
    }
}

/// The installed program or its manifest could not be written; `dir` is the install folder as shown.
pub fn cannot_install_write(new: &str, kind: ErrorKind, dir: &str, current: &str) -> Message {
    let kept = format!("Nothing was changed; this window keeps running {current}.");
    let (reason, fix) = match kind {
        ErrorKind::PermissionDenied => (
            "permission denied".to_string(),
            format!("Check that you can write to {dir}, then use Update to {new} again."),
        ),
        ErrorKind::StorageFull => {
            ("no space left on device".to_string(), format!("Free some disk space, then use Update to {new} again."))
        }
        kind => (kind.to_string().to_lowercase(), format!("Use Update to {new} again.")),
    };
    message(format!("Cannot install {new}: {reason}."), format!("{kept} {fix}"))
}

/// How a user gets a whole install again.
fn install_again() -> &'static str {
    if crate::os::has_installer() {
        "run tools/install/linux.sh from the simple-ide repository"
    } else {
        "download simple-ide again and put the new program in the place of the old one"
    }
}

/// The install failed and a file it had replaced could not be put back.
pub fn cannot_install_mixed(new: &str, current: &str) -> Message {
    message(
        format!("Cannot install {new}: the old files could not be put back."),
        format!(
            "The installed simple-ide may now hold files of two builds; this window keeps running {current}. \
             Before you close it, {}.",
            install_again()
        ),
    )
}

/// The new build is missing, does not start or reports another version.
pub fn cannot_install_check(new: &str, reason: &str, current: &str) -> Message {
    let reason = reason.trim_end_matches('.');
    message(
        format!("Cannot install {new}: the new build does not start ({reason})."),
        format!("Nothing was changed; this window keeps running {current}. Publish the build again."),
    )
}

/// A `--version`, of the new build or of the installed program, gave no answer in 10 s.
pub fn cannot_install_timeout(new: &str, current: &str) -> Message {
    message(
        format!("Cannot install {new}: no answer after 10 s."),
        format!("Nothing was changed; this window keeps running {current}. Use Update to {new} again."),
    )
}

/// The new build did not come up and the previous one was put back.
pub fn cannot_start_new(new: &str, reason: RestartReason, current: &str) -> Message {
    message(
        format!("Cannot start simple-ide {new}: {}.", reason.words()),
        format!("{current} was put back; this window keeps running with its terminals."),
    )
}

/// The installed build did not come up and there was nothing to put back.
pub fn cannot_restart(reason: RestartReason, current: &str) -> Message {
    message(
        format!("Cannot restart simple-ide: {}.", reason.words()),
        format!("This window keeps running {current} with its terminals."),
    )
}

/// The new build did not come up and the previous one could not be put back (`reason` is why not).
pub fn cannot_put_back(current: &str, new: &str, reason: &str) -> Message {
    message(
        format!(
            "Cannot put simple-ide {current} back after {new} did not start: {}.",
            lower_first(reason).trim_end_matches('.')
        ),
        format!(
            "This window keeps running {current} with its terminals, but a new window may not start. \
             Before you close it, {}.",
            install_again()
        ),
    )
}

fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|first| first.to_lowercase().chain(chars).collect()).unwrap_or_default()
}

/// "Update to {new}?"
pub fn install_title(new: &str) -> String {
    format!("Update to {new}?")
}

/// "Restart to update?"
pub fn restart_title() -> String {
    "Restart to update?".into()
}

/// "You have {current}. Published {published}, commit {short}." without the parts the manifest does not have.
pub fn install_facts(current: &str, published: Option<&str>, commit: Option<&str>) -> String {
    let short = commit.map(|commit| commit.chars().take(SHORT_COMMIT).collect::<String>());
    let tail = match (published, short) {
        (Some(published), Some(short)) => format!(" Published {published}, commit {short}."),
        (Some(published), None) => format!(" Published {published}."),
        (None, Some(short)) => format!(" Commit {short}."),
        (None, None) => String::new(),
    };
    format!("You have {current}.{tail}")
}

const SHORT_COMMIT: usize = 7;

/// "Installing ends no terminal. {new} starts after Restart to Update or the next time you open simple-ide."
pub fn install_keeps_running(new: &str) -> String {
    format!("Installing ends no terminal. {new} starts after Restart to Update or the next time you open simple-ide.")
}

/// What the user does where the app does not install updates.
pub fn install_by_hand(new: &str) -> String {
    format!(
        "simple-ide cannot replace itself in the folder it runs from. Download {new} from its page, close simple-ide and \
         put the new program in the place of the old one."
    )
}

/// What the user does where Homebrew installed the app. With the full name Homebrew looks for a new version when its
/// last look is older than a few minutes, not a day.
pub fn install_by_homebrew(new: &str) -> String {
    format!(
        "Homebrew installed this copy and updates it. Run brew upgrade dell-/tap/simple-ide in a terminal, then close \
         simple-ide and start it again to run {new}. If Homebrew finds nothing new yet, try again later."
    )
}

/// "{new} is installed; this window still runs {current}."
pub fn restart_facts(new: &str, current: &str) -> String {
    format!("{new} is installed; this window still runs {current}.")
}

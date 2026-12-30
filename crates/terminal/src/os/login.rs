//! What a shell needs when the app was started from Finder and not from another shell.

use std::ffi::OsString;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{OnceLock, mpsc};
use std::time::Duration;

/// The host starts its first shell under its locks, so the question about the locale may not hold them longer.
const LOCALE_LIMIT: Duration = Duration::from_secs(2);

/// The shells that take `-l`; another one could end at once over it.
const LOGIN_SHELLS: [&str; 9] = ["bash", "csh", "dash", "fish", "ksh", "nu", "sh", "tcsh", "zsh"];

/// macOS gives an app started from Finder a short `PATH`; the user's own is set by the files that only a login shell
/// reads, so a terminal starts one there, as Terminal does.
pub(crate) fn shell_arguments(shell: &str) -> Vec<String> {
    if cfg!(target_os = "macos") && takes_login(shell) { vec!["-l".into()] } else { Vec::new() }
}

fn takes_login(shell: &str) -> bool {
    Path::new(shell).file_name().is_some_and(|name| LOGIN_SHELLS.iter().any(|known| name == *known))
}

/// The `LANG` for an app started from Finder, which macOS gives no locale at all, so that text is UTF-8. A full name and not
/// `LC_CTYPE=UTF-8`: `ssh` passes it on, and Linux has no locale called `UTF-8`.
pub(crate) fn missing_lang(var: impl Fn(&str) -> Option<OsString>) -> Option<&'static str> {
    static LANG: OnceLock<String> = OnceLock::new();
    let is_set = ["LC_ALL", "LC_CTYPE", "LANG"].into_iter().any(|name| var(name).is_some_and(|value| !value.is_empty()));
    if !cfg!(target_os = "macos") || is_set {
        return None;
    }
    Some(LANG.get_or_init(|| {
        let mut ask = Command::new("/usr/bin/defaults");
        ask.args(["read", "-g", "AppleLocale"]);
        let region = said_within(ask, LOCALE_LIMIT).unwrap_or_default();
        lang_of(&region, |name| Path::new("/usr/share/locale").join(name).is_dir())
    }))
}

/// What `ask` prints, or nothing once `bound` has passed.
fn said_within(mut ask: Command, bound: Duration) -> Option<String> {
    let mut child = ask.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut output = child.stdout.take()?;
    let (told, answer) = mpsc::channel();
    // Read beside the wait: whatever else holds the pipe open cannot hold the caller. With no thread to be had the
    // sender is dropped, which ends the wait at once.
    let _ = std::thread::Builder::new().spawn(move || {
        let mut said = String::new();
        if output.read_to_string(&mut said).is_ok() {
            let _ = told.send(said);
        }
    });
    let said = answer.recv_timeout(bound).ok();
    let _ = child.kill();
    let _ = child.wait();
    said
}

/// The locale of `region`, macOS's name of the user's settings (`uk_UA`, `en_UA@currency=USD`), when the system has it.
fn lang_of(region: &str, exists: impl Fn(&str) -> bool) -> String {
    let name = region.trim().split('@').next().unwrap_or_default();
    let is_plain = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    Some(format!("{name}.UTF-8")).filter(|lang| is_plain && exists(lang)).unwrap_or_else(|| "en_US.UTF-8".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bug: `LANG` names a locale the system lacks, so programs fall back to ASCII.
    #[test]
    fn the_language_is_the_users_where_the_system_has_it() {
        let exists = |name: &str| ["uk_UA.UTF-8", "en_US.UTF-8"].contains(&name);
        assert_eq!(lang_of("uk_UA\n", exists), "uk_UA.UTF-8");
        assert_eq!(lang_of("uk_UA@currency=USD\n", exists), "uk_UA.UTF-8");
        for unknown in ["en_UA\n", "zh-Hans_CN", "../x", ""] {
            assert_eq!(lang_of(unknown, exists), "en_US.UTF-8", "{unknown}");
        }
    }

    /// Bug: a program that never answers holds the shell's start, and with it the host, for good.
    #[cfg(unix)]
    #[test]
    fn a_question_that_is_not_answered_is_given_up() {
        let mut silent = Command::new("sleep");
        silent.arg("20");
        let asked = std::time::Instant::now();
        assert_eq!(said_within(silent, Duration::from_millis(100)), None);
        assert!(asked.elapsed() < Duration::from_secs(10), "waited {:?}", asked.elapsed());

        let mut answering = Command::new("echo");
        answering.arg("uk_UA");
        assert_eq!(said_within(answering, Duration::from_secs(10)).as_deref(), Some("uk_UA\n"));
    }

    /// Bug: a shell that does not know `-l` ends at once, and every terminal closes.
    #[test]
    fn only_a_shell_known_by_name_is_a_login_shell() {
        assert!(["/bin/zsh", "/opt/homebrew/bin/fish", "bash"].into_iter().all(takes_login));
        assert!(!["/opt/homebrew/bin/elvish", "/bin/zsh-wrapper", ""].into_iter().any(takes_login));
    }
}

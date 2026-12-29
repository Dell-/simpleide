//! What differs by operating system when `git` is run.

use std::process::Command;

/// Keeps a console window from flashing up at each run.
pub(crate) fn no_window(command: &mut Command) {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(command, 0x0800_0000); // CREATE_NO_WINDOW
    #[cfg(not(windows))]
    let _ = command;
}

/// macOS has a `git` that is only a stand-in until the developer tools are there: each run opens a window that offers to
/// install them. Asking for the tools' folder opens none.
pub(crate) fn is_installed() -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::process::Stdio;
        use std::sync::atomic::{AtomicBool, Ordering};

        // Only a "yes" is kept: the tools can be installed while the window is open.
        static INSTALLED: AtomicBool = AtomicBool::new(false);
        if !INSTALLED.load(Ordering::Relaxed) {
            let asked = Command::new("/usr/bin/xcode-select")
                .arg("-p")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            INSTALLED.store(asked.is_ok_and(|status| status.success()), Ordering::Relaxed);
        }
        INSTALLED.load(Ordering::Relaxed)
    }
    #[cfg(not(target_os = "macos"))]
    true
}

/// The one line Git printed, without its end.
pub(crate) fn prefix(output: &[u8]) -> &[u8] {
    #[cfg(windows)]
    if let Some(prefix) = output.strip_suffix(b"\r\n") {
        return prefix;
    }
    output.strip_suffix(b"\n").unwrap_or(output)
}

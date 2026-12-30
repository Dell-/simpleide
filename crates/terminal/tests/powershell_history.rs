//! The arguments every test starts PowerShell with keep it off the history of the PC's user. Nothing is typed here and
//! only yes or no is printed.
#![cfg(windows)]

use std::process::{Command, Stdio};

mod powershell;

#[test]
fn powershell_with_the_tests_arguments_saves_no_history_and_names_a_file_of_the_test() {
    let dir = tempfile::tempdir().unwrap();
    let history = dir.path().join("history.txt");
    let script = format!(
        "{}; $now = Get-PSReadLineOption; \
         if ($now.HistorySaveStyle -eq 'SaveNothing' -and $now.HistorySavePath -eq '{}') {{ 'yes' }} else {{ 'no' }}",
        powershell::history_off(&history),
        history.display()
    );
    let output = Command::new(powershell::windows_powershell())
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", &script])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "yes");
}

//! How a test starts PowerShell. `-NoProfile` leaves the history of the PC's user on, so it is switched off by the
//! start arguments: a typed line would be saved before it could switch anything.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

pub fn windows_powershell() -> PathBuf {
    let root = std::env::var_os("SystemRoot").expect("Windows names its folder");
    Path::new(&root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
}

/// The script that keeps PowerShell's history in `history` and never writes it.
pub fn history_off(history: &Path) -> String {
    let file = history.display().to_string().replace('\'', "''");
    format!(
        "Set-PSReadLineOption -HistorySaveStyle SaveNothing -HistorySavePath '{file}'; \
         if ((Get-Command Set-PSReadLineOption).Parameters.ContainsKey('PredictionSource')) \
         {{ Set-PSReadLineOption -PredictionSource None }}"
    )
}

pub fn arguments(history: &Path) -> Vec<String> {
    let mut arguments: Vec<String> = ["-NoLogo", "-NoProfile", "-NoExit", "-Command"].map(String::from).into();
    arguments.push(history_off(history));
    arguments
}

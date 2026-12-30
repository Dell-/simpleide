//! The shell Windows starts and the way it is written for the pseudoconsole, by value.

use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use terminal::lookup::System;
use terminal::{ShellCommand, shell_command, windows_shell};

#[cfg(unix)]
fn installed() -> PathBuf {
    Path::new("/pf").join("PowerShell").join("7").join("pwsh.exe")
}

#[cfg(unix)]
fn on_path(folder: &str) -> PathBuf {
    Path::new(folder).join("pwsh.exe")
}

#[cfg(unix)]
fn built_in() -> PathBuf {
    Path::new("/system32").join("WindowsPowerShell").join("v1.0").join("powershell.exe")
}

/// The row's name, the variables, the files that are there and the shell expected.
#[cfg(unix)]
type Row<'a> = (&'a str, &'a [(&'a str, &'a str)], Vec<PathBuf>, PathBuf);

// The made-up folders start with `/`, which is a whole path only on Unix.
#[cfg(unix)]
#[test]
fn powershell_7_is_taken_from_its_folder_then_from_path_then_windows_powershell() {
    let windows_apps = "/user/AppData/Local/Microsoft/WindowsApps";
    let path = format!("relative;{windows_apps};\"/a;b\";/bin");
    let both: &[(&str, &str)] = &[("ProgramFiles", "/pf"), ("Path", &path)];
    let rows: [Row; 10] = [
        ("its own folder wins", both, vec![installed(), on_path("/bin")], installed()),
        ("then Path, in order", both, vec![on_path("/bin"), on_path("/a;b")], on_path("/a;b")),
        ("a later folder of Path", both, vec![on_path("/bin")], on_path("/bin")),
        ("a relative folder is skipped", both, vec![on_path("relative")], built_in()),
        ("the Store's aliases are skipped", both, vec![on_path(windows_apps)], built_in()),
        ("no PowerShell 7", both, vec![], built_in()),
        ("a batch file is not taken", both, vec![Path::new("/bin").join("pwsh.cmd")], built_in()),
        ("PATH in capitals", &[("PATH", "/bin")], vec![on_path("/bin")], on_path("/bin")),
        ("a relative ProgramFiles", &[("ProgramFiles", "pf")], vec![Path::new("pf").join("PowerShell/7/pwsh.exe")], built_in()),
        ("no variables", &[], vec![installed()], built_in()),
    ];
    for (row, variables, files, expected) in rows {
        let var = |name: &str| variables.iter().find(|(n, _)| *n == name).map(|(_, v)| OsString::from(v));
        let is_file = |file: &Path| files.iter().any(|known| known == file);
        assert_eq!(windows_shell(&var, &is_file, Path::new("/system32")), expected, "{row}");
    }
}

#[test]
fn on_windows_the_program_is_quoted_and_the_arguments_are_left_to_be_escaped() {
    let pwsh = r"C:\Program Files\PowerShell\7\pwsh.exe";
    let args = vec!["a b".to_string(), "say \"hi\"".to_string()];
    let windows = ShellCommand { program: format!("\"{pwsh}\""), args: args.clone(), escape_args: true };
    assert_eq!(shell_command(System::Windows, pwsh, args.clone()).unwrap(), windows);
    for system in [System::Linux, System::Macos] {
        let unix = ShellCommand { program: "/opt/my shell".into(), args: args.clone(), escape_args: false };
        assert_eq!(shell_command(system, "/opt/my shell", args.clone()).unwrap(), unix);
    }
}

#[test]
fn on_windows_a_shell_with_a_quote_or_a_nul_or_without_a_whole_path_is_refused() {
    let refused = [
        "C:\\a\" & calc.exe \"\\pwsh.exe",
        "C:\\pwsh.exe\0",
        "powershell.exe",
        "C:tools\\pwsh.exe",
        "\\tools\\pwsh.exe",
        ".\\pwsh.exe",
        "",
    ];
    for shell in refused {
        let kind = shell_command(System::Windows, shell, Vec::new()).map_err(|error| error.kind());
        assert_eq!(kind, Err(ErrorKind::InvalidInput), "{shell:?}");
    }
    for shell in ["c:/tools/pwsh.exe", r"\\server\share\pwsh.exe"] {
        assert!(shell_command(System::Windows, shell, Vec::new()).is_ok(), "{shell:?}");
    }
}

// What is no whole path differs by system, so these rows mean something only on Windows.
#[cfg(windows)]
#[test]
fn a_folder_of_path_without_a_drive_or_a_root_is_skipped() {
    let var = |name: &str| (name == "Path").then(|| OsString::from(r"C:tools;\tools;.;;C:\bin"));
    let asked = std::cell::RefCell::new(Vec::new());
    let is_file = |file: &Path| {
        asked.borrow_mut().push(file.to_path_buf());
        false
    };
    windows_shell(&var, &is_file, Path::new(r"C:\system32"));
    assert_eq!(asked.into_inner(), [PathBuf::from(r"C:\bin\pwsh.exe")]);
}

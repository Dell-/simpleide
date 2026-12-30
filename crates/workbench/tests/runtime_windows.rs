//! The program's own folders on a real Windows.
#![cfg(windows)]

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use workbench::places::{Places, RuntimeDirError};

fn env_of(pairs: Vec<(&'static str, PathBuf)>) -> impl Fn(&str) -> Option<OsString> {
    move |name| pairs.iter().find(|(key, _)| *key == name).map(|(_, value)| value.clone().into_os_string())
}

// Bug: a second folder of the user's data, or a variable of a Unix-like shell moving it.
#[test]
fn the_state_is_the_apps_own_folder_and_the_runtime_folder_is_run_in_it() {
    let profile = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let mut pairs = vec![("USERPROFILE", profile.path().to_path_buf())];
    for name in ["HOME", "XDG_STATE_HOME", "XDG_CONFIG_HOME", "XDG_RUNTIME_DIR"] {
        pairs.push((name, elsewhere.path().to_path_buf()));
    }

    let places = Places::from_env(&env_of(pairs)).expect("places");

    let own = profile.path().join(".simple-ide");
    assert_eq!(places.state(), own);
    assert_eq!(places.runtime(), own.join("run"));
    assert_eq!(places.config(), None);
    assert_eq!(Places::from_env(&env_of(vec![("HOME", elsewhere.path().into())])), None);
}

#[test]
fn the_runtime_folder_is_made_once_and_kept() {
    let home = tempfile::tempdir().unwrap();
    let places = Places::at(&home.path().join("own"));
    let folder = places.prepare_runtime().expect("made").to_path_buf();
    std::fs::write(folder.join("kept"), "").unwrap();

    places.prepare_runtime().expect("there already");

    assert!(folder.join("kept").exists());
}

/// Protected, entries, the first one's rights and inheritance, whether owner and entry are this user: no account is
/// named.
fn list_of(folder: &Path) -> String {
    const ASK: &str = "$a = Get-Acl -LiteralPath $env:FOLDER; $t = [Security.Principal.SecurityIdentifier]; \
        $me = [Security.Principal.WindowsIdentity]::GetCurrent().User; $r = @($a.GetAccessRules($true, $true, $t)); \
        \"$($a.AreAccessRulesProtected); $($r.Count); $($r[0].FileSystemRights); $($r[0].InheritanceFlags); \
        $($a.GetOwner($t) -eq $me); $($r[0].IdentityReference -eq $me)\"";
    let asked = Command::new("powershell.exe").args(["-NoProfile", "-Command", ASK]).env("FOLDER", folder).output().unwrap();
    assert!(asked.status.success());
    String::from_utf8_lossy(&asked.stdout).trim().to_owned()
}

// Bug: a list the host refuses to listen in, or a folder that is there already is "repaired". `terminal`'s
// access_windows shows that its judge accepts this list.
#[test]
fn the_runtime_folders_list_is_the_users_alone_and_a_folder_there_already_keeps_its_own() {
    let home = tempfile::tempdir().unwrap();
    let places = Places::at(home.path());
    let folder = places.prepare_runtime().expect("made").to_path_buf();
    assert_eq!(list_of(&folder), "True; 1; FullControl; ContainerInherit, ObjectInherit; True; True");

    let opened = Command::new("icacls.exe").arg(&folder).args(["/grant", "*S-1-1-0:(OI)(CI)F"]).output().unwrap();
    assert!(opened.status.success());
    places.prepare_runtime().expect("there already");

    assert!(list_of(&folder).starts_with("True; 2; "), "{}", list_of(&folder));
}

fn refused_as_not_a_folder(home: &Path) {
    let refused = Places::at(home).prepare_runtime().expect_err("refused");
    assert!(matches!(refused, RuntimeDirError::NotAFolder(ref path) if *path == home.join("run")), "{refused}");
}

// Bug: a file or a junction in the folder's place passes as the folder.
#[test]
fn a_file_or_a_junction_in_the_folders_place_is_refused() {
    let home = tempfile::tempdir().unwrap();
    std::fs::write(home.path().join("run"), "").unwrap();
    refused_as_not_a_folder(home.path());

    let home = tempfile::tempdir().unwrap();
    let target = tempfile::tempdir().unwrap();
    let linked = Command::new("cmd.exe")
        .args(["/d", "/c", "mklink", "/J"])
        .arg(home.path().join("run"))
        .arg(target.path())
        .output()
        .unwrap();
    assert!(linked.status.success());
    refused_as_not_a_folder(home.path());
    // The junction goes first, so that removing the home cannot reach into its target.
    std::fs::remove_dir(home.path().join("run")).unwrap();
}

// Breaks (bug): a folder shown as `~\\...` where a shell of Unix's kind has set HOME.
#[test]
fn no_shown_path_is_shortened_to_the_home() {
    let env = env_of(vec![("HOME", r"C:\profile".into()), ("USERPROFILE", r"C:\profile".into())]);
    assert_eq!(workbench::home_to_shorten(env), None);
}

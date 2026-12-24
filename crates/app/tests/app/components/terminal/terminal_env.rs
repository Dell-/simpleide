//! The window's terminal gets the test's temporary HOME: the seam `terminal_component::test_support::use_env`
//! gives the shells more variables, and the test helper `temp_home_env` gives the five (HOME and the four XDG_*_HOME).

use std::path::Path;

use crate::temp_home::temp_home_env;
use super::*;

// Breaks: the seam is not wired to the terminal the window starts (`env` stays empty in the component's SessionConfig),
// so the shell has the process's HOME, here the user's. A bug. The terminal starts after the seam is set (the folder
// is chosen after it), and its shell prints each of the five variables.
#[gpui_kit::test]
fn the_windows_terminal_shows_the_temporary_home_and_the_four_xdg_folders(cx: &mut TestAppContext) {
    let (_guard, folder) = dir();
    let (_home_guard, home_root) = dir();
    let env = temp_home_env(&home_root);
    assert_eq!(env.len(), 5, "the helper gives the five variables: {env:?}");
    let app = open(cx, None);
    cx.update(|cx| terminal_component::test_support::use_env(cx, &env));
    app.click("open-folder-primary", cx);
    app.choose(&folder, cx);
    for name in ["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME"] {
        app.run(&format!("echo \"V:{name}=${name}\""), cx);
    }
    for (name, value) in &env {
        app.wait_for_text(&format!("V:{name}={value}"), cx);
    }
}

// Breaks: one of the five is missing, relative or shared by two variables, or lies outside the given root or at or above
// the process's HOME; a second call under another root gives the same folders (two tests share one HOME). A bug.
#[test]
fn the_helper_gives_five_distinct_absolute_folders_under_the_root_and_other_ones_under_another() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (root_a, root_b) = (a.path().canonicalize().unwrap(), b.path().canonicalize().unwrap());
    let (first, second) = (temp_home_env(&root_a), temp_home_env(&root_b));
    let real_home = PathBuf::from(std::env::var("HOME").expect("the test process has a HOME"));
    let mut seen = std::collections::HashSet::new();
    assert_eq!(first.len(), 5, "exactly the five variables: {first:?}");
    for name in ["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME"] {
        let of = |env: &[(String, String)]| env.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone()).unwrap_or_default();
        let folder = PathBuf::from(of(&first));
        assert!(folder.is_absolute() && folder.starts_with(&root_a) && folder != root_a, "{name} under the root: {folder:?}");
        assert!(!real_home.starts_with(&folder), "{name} ({folder:?}) is the real HOME or above it");
        assert!(seen.insert(folder), "{name} shares its folder with another variable");
        assert!(Path::new(&of(&second)).starts_with(&root_b), "{name} under the second root");
        assert_ne!(of(&first), of(&second), "{name} is the same under two roots");
    }
}

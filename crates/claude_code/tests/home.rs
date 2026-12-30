//! Where Claude Code's files are, and the fixture helper.
mod common;

use std::ffi::OsString;
#[cfg(target_os = "linux")]
use std::fs;
use std::path::PathBuf;

use claude_code::home::ClaudeHome;

fn lookup(pairs: Vec<(&'static str, PathBuf)>) -> impl Fn(&str) -> Option<OsString> {
    move |name| pairs.iter().find(|(key, _)| *key == name).map(|(_, value)| value.clone().into_os_string())
}

/// Break: a relative `CLAUDE_CONFIG_DIR` read against the process's folder, or `.claude.json` looked for beside the
/// configured folder instead of inside it, or `None` handed out with a `HOME`, or `Some` without one. All bugs.
/// The `None` case sits in the same test as the `Some` cases, so a stub that returns `None` turns nothing green.
#[test]
fn the_home_comes_from_an_absolute_config_dir_else_from_home() {
    // Absolute paths of this platform, never touched.
    let base = std::env::temp_dir().join("claude-home-test");
    let home = base.join("h");
    let config = base.join("cfg");

    let both = ClaudeHome::from_env(&lookup(vec![("HOME", home.clone()), ("CLAUDE_CONFIG_DIR", config.clone())]))
        .expect("an absolute CLAUDE_CONFIG_DIR gives a home");
    assert_eq!(both.dir(), config);
    assert_eq!(both.user_config(), config.join(".claude.json"));

    let only_home = ClaudeHome::from_env(&lookup(vec![("HOME", home.clone())])).expect("HOME gives a home");
    assert_eq!(only_home.dir(), home.join(".claude"));
    assert_eq!(only_home.user_config(), home.join(".claude.json"));

    // A relative (or empty) CLAUDE_CONFIG_DIR is ignored, not read against the process's folder.
    for relative in ["rel/cfg", ""] {
        let ignored = ClaudeHome::from_env(&lookup(vec![("HOME", home.clone()), ("CLAUDE_CONFIG_DIR", PathBuf::from(relative))]))
            .expect("HOME still gives a home");
        assert_eq!(ignored.dir(), home.join(".claude"), "CLAUDE_CONFIG_DIR={relative:?}");
        assert_eq!(ignored.user_config(), home.join(".claude.json"), "CLAUDE_CONFIG_DIR={relative:?}");
    }

    // Nothing to build a home from.
    assert_eq!(ClaudeHome::from_env(&lookup(vec![])), None);
    assert_eq!(ClaudeHome::from_env(&lookup(vec![("CLAUDE_CONFIG_DIR", PathBuf::from("rel/cfg"))])), None);
}

/// Break: a temporary folder built from the process environment (the test sets none), an absolute
/// `CLAUDE_CODE_TMPDIR` ignored or a relative one used, another user's folder (a fixed uid), or `at` handing out a
/// folder. A bug.
#[cfg(target_os = "linux")]
#[test]
fn the_temporary_folder_is_per_user_and_only_for_a_home_from_the_environment() {
    use std::os::unix::fs::MetadataExt;
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("mine");
    fs::write(&file, "x").unwrap();
    let uid = fs::metadata(&file).unwrap().uid();
    let claude = format!("claude-{uid}");

    let temp_of = |pairs: Vec<(&'static str, PathBuf)>| ClaudeHome::from_env(&lookup(pairs)).unwrap().temp().map(|p| p.to_path_buf());
    let home = PathBuf::from("/h/anna");
    assert_eq!(
        temp_of(vec![("HOME", home.clone()), ("CLAUDE_CODE_TMPDIR", PathBuf::from("/srv/scratch"))]),
        Some(PathBuf::from("/srv/scratch").join(&claude))
    );
    assert_eq!(
        temp_of(vec![("HOME", home.clone()), ("CLAUDE_CODE_TMPDIR", PathBuf::from("rel/scratch"))]),
        Some(PathBuf::from("/tmp").join(&claude)),
        "a relative CLAUDE_CODE_TMPDIR is ignored"
    );
    assert_eq!(temp_of(vec![("HOME", home)]), Some(PathBuf::from("/tmp").join(&claude)));
    assert_eq!(
        temp_of(vec![("CLAUDE_CONFIG_DIR", PathBuf::from("/cfg"))]),
        Some(PathBuf::from("/tmp").join(&claude)),
        "a home from CLAUDE_CONFIG_DIR has it too"
    );
    assert_eq!(claude_code::os::user_id(), Some(uid));

    let made = ClaudeHome::at("/some/dir");
    assert_eq!(made.temp(), None, "at(dir) has no temporary folder");
    let with = made.with_temp("/some/tmp/claude-1");
    assert_eq!(with.temp(), Some(std::path::Path::new("/some/tmp/claude-1")));
    assert_eq!(with.dir(), std::path::Path::new("/some/dir"), "the folder is unchanged");
}

/// Break: a helper that hands a started child the user's HOME, or moves HOME without the four XDG folders
/// (no test may touch the user's HOME). A bug.
#[test]
fn temp_home_env_moves_home_and_the_four_xdg_folders_into_one_temporary_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let env = common::temp_home_env(tmp.path());
    let mut names: Vec<&str> = env.iter().map(|(name, _)| name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["HOME", "XDG_CACHE_HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME"]);
    let mut values = std::collections::BTreeSet::new();
    for (name, value) in &env {
        let path = std::path::Path::new(value);
        assert!(path.starts_with(tmp.path()), "{name}={value} is outside the temporary folder");
        assert_ne!(std::env::var(name).ok().as_deref(), Some(value.as_str()));
        values.insert(value.clone());
    }
    assert_eq!(values.len(), 5, "five distinct folders");
    for name in ["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME"] {
        if let Ok(owner) = std::env::var(name) {
            assert!(!env.iter().any(|(_, v)| *v == owner), "{name} of the process leaked into the child's environment");
        }
    }
}

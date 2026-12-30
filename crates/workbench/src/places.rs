//! The per-user places of the app: where the state files live.

use std::ffi::OsString;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

/// Why the runtime folder cannot be used; the path is named in the text.
#[derive(Debug)]
pub enum RuntimeDirError {
    /// This system has no arm yet.
    NotBuilt,
    /// The path exists and is not a folder (a symlink counts: it is not followed).
    NotAFolder(PathBuf),
    /// The folder belongs to another user.
    NotOwned(PathBuf),
    /// The system refused to read, make or change the folder.
    Io { path: PathBuf, source: io::Error },
}

impl fmt::Display for RuntimeDirError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RuntimeDirError::NotBuilt => write!(f, "the runtime folder is not built for this system"),
            RuntimeDirError::NotAFolder(path) => write!(f, "{} is not a folder", path.display()),
            RuntimeDirError::NotOwned(path) => write!(f, "{} belongs to another user", path.display()),
            RuntimeDirError::Io { path, source } => write!(f, "{}: {source}", path.display()),
        }
    }
}

impl std::error::Error for RuntimeDirError {}

/// The per-user folders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Places {
    config: Option<PathBuf>,
    state: PathBuf,
    runtime: PathBuf,
}

impl Places {
    /// The places from an environment given as a lookup of variable names (never `std::env` here); `None` when no
    /// home can be found.
    pub fn from_env(env: &dyn Fn(&str) -> Option<OsString>) -> Option<Places> {
        let state = crate::os::state_dir(env)?;
        Some(Places { config: crate::os::config_dir(env), runtime: crate::os::runtime_dir(env, &state), state })
    }

    /// Where `prepare_app_home` makes the folder; `None` without a home.
    pub fn app_home_path(env: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
        crate::os::absolute_var(env, crate::os::HOME_VARIABLE).map(|home| home.join(".simple-ide"))
    }

    /// Prepares the app's own folder `.simple-ide` in the user's home (`HOME`, on Windows `USERPROFILE`): what belongs to
    /// no single project.
    pub fn prepare_app_home(env: &dyn Fn(&str) -> Option<OsString>) -> Result<PathBuf, String> {
        let path = Self::app_home_path(env)
            .ok_or_else(|| format!("app home unavailable: {} must be absolute", crate::os::HOME_VARIABLE))?;
        crate::os::ensure_private_dir(&path)
            .map_err(|source| RuntimeDirError::Io { path: path.clone(), source }.to_string())?;
        Ok(path)
    }

    /// Places rooted at `dir`: `state` is exactly `dir`, `config` is `<dir>/config`, `runtime` `<dir>/run`.
    pub fn at(dir: &Path) -> Places {
        Places { config: Some(dir.join("config")), state: dir.to_path_buf(), runtime: dir.join("run") }
    }

    /// The folder of the settings; `None` when the environment has neither `XDG_CONFIG_HOME` nor `HOME`.
    pub fn config(&self) -> Option<&Path> {
        self.config.as_deref()
    }

    /// The folder of the host sockets; it may not exist yet: `prepare_runtime` makes it.
    pub fn runtime(&self) -> &Path {
        &self.runtime
    }

    /// Makes the runtime folder ready (0700, the user's own) and returns it.
    pub fn prepare_runtime(&self) -> Result<&Path, RuntimeDirError> {
        crate::os::prepare_runtime_dir(&self.runtime)?;
        Ok(&self.runtime)
    }

    /// The folder of the recent-projects list and other state kept by the app.
    pub fn state(&self) -> &Path {
        &self.state
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let map: HashMap<String, OsString> = pairs.iter().map(|(k, v)| (k.to_string(), OsString::from(v))).collect();
        move |name| map.get(name).cloned()
    }

    // Break (bug): the app name missing or doubled in the state folder.
    #[test]
    fn absolute_xdg_state_home_gives_var_slash_app() {
        let env = env_of(&[("XDG_STATE_HOME", "/data/st"), ("HOME", "/home/ann")]);
        let places = Places::from_env(&env).expect("places");
        assert_eq!(places.state(), Path::new("/data/st/simple-ide"));
    }

    // Break (bug): a relative or empty variable is used, writing into the working folder.
    #[test]
    fn unset_empty_or_relative_xdg_state_home_falls_back_to_home() {
        for pairs in [
            vec![("HOME", "/home/ann")],
            vec![("HOME", "/home/ann"), ("XDG_STATE_HOME", "")],
            vec![("HOME", "/home/ann"), ("XDG_STATE_HOME", "rel/state")],
        ] {
            let env = env_of(&pairs);
            let places = Places::from_env(&env).expect("places");
            assert_eq!(places.state(), Path::new("/home/ann/.local/state/simple-ide"), "{pairs:?}");
        }
    }

    // Break (bug): a cleaned environment aborts the start (panic / unwrap) instead of `None`.
    #[test]
    fn no_home_and_no_variable_gives_none() {
        assert_eq!(Places::from_env(&env_of(&[])), None);
        assert_eq!(Places::from_env(&env_of(&[("XDG_STATE_HOME", "rel")])), None);
    }

    fn dir_in(env: &[(&str, &str)], name: &str) -> PathBuf {
        let places = Places::from_env(&env_of(env)).expect("places");
        match name {
            "config" => places.config().expect("config").to_path_buf(),
            _ => places.runtime().to_path_buf(),
        }
    }

    // Break (bug): the app name missing or doubled.
    #[test]
    fn config_and_runtime_are_var_slash_app() {
        let env = [("XDG_CONFIG_HOME", "/c"), ("XDG_RUNTIME_DIR", "/r"), ("HOME", "/home/ann")];
        assert_eq!(dir_in(&env, "config"), Path::new("/c/simple-ide"));
        assert_eq!(dir_in(&env, "runtime"), Path::new("/r/simple-ide"));
    }

    // Break (bug): a relative XDG_RUNTIME_DIR puts the sockets in the working folder.
    #[test]
    fn unset_empty_or_relative_variables_fall_back() {
        for extra in [vec![], vec![("XDG_CONFIG_HOME", ""), ("XDG_RUNTIME_DIR", "")], vec![("XDG_CONFIG_HOME", "c"), ("XDG_RUNTIME_DIR", "r")]] {
            let mut env = vec![("HOME", "/home/ann")];
            env.extend(extra);
            assert_eq!(dir_in(&env, "config"), Path::new("/home/ann/.config/simple-ide"), "{env:?}");
            assert_eq!(dir_in(&env, "runtime"), Path::new("/home/ann/.local/state/simple-ide/run"), "{env:?}");
        }
    }

    // Break (bug): a missing HOME makes the window lose the state folder it could use.
    #[test]
    fn state_home_alone_gives_places_without_config() {
        let places = Places::from_env(&env_of(&[("XDG_STATE_HOME", "/s")])).expect("places");
        assert_eq!(places.state(), Path::new("/s/simple-ide"));
        assert_eq!(places.runtime(), Path::new("/s/simple-ide/run"));
        assert_eq!(places.config(), None);
    }

    // Break (bug): a build that reports a folder it never made.
    #[cfg(not(unix))]
    #[test]
    fn other_systems_report_not_built() {
        let scratch = tempfile::tempdir().unwrap();
        assert!(matches!(Places::at(scratch.path()).prepare_runtime(), Err(RuntimeDirError::NotBuilt)));
    }
}

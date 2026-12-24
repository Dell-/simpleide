//! The temporary HOME of a test's shells: `HOME` and the four `XDG_*_HOME`, each under the test's own folder.
//! Every test that starts a shell passes the result to `terminal_component::test_support::use_env`.

use std::path::Path;

/// `HOME`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_STATE_HOME`, `XDG_CACHE_HOME` as absolute, distinct folders under `root`.
#[allow(dead_code)]
pub fn temp_home_env(root: &Path) -> Vec<(String, String)> {
    let home = root.join("home");
    let at = |name: &str, folder: &str| (name.to_string(), home.join(folder).to_string_lossy().into_owned());
    vec![
        ("HOME".to_string(), home.to_string_lossy().into_owned()),
        at("XDG_CONFIG_HOME", ".config"),
        at("XDG_DATA_HOME", ".local/share"),
        at("XDG_STATE_HOME", ".local/state"),
        at("XDG_CACHE_HOME", ".cache"),
    ]
}

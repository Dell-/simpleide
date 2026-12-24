//! Launch facts of a test's own user, with what Terminal's check asks for.

use ::frame::registry::ExecutableLaunchFacts;
use contract::{LaunchFacts, RuntimeProblem};

use super::*;

/// Only the named answers are the test's user's; the terminals' helper and runtime folder are those of `test_facts`.
pub(crate) struct UserFacts {
    terminal: ExecutableLaunchFacts,
    user_home: Option<PathBuf>,
    app_home: Option<PathBuf>,
}

impl UserFacts {
    pub(crate) fn new(user_home: Option<&Path>, app_home: Option<&Path>) -> Self {
        Self {
            terminal: crate::frame::test_facts(&[]),
            user_home: user_home.map(Path::to_path_buf),
            app_home: app_home.map(Path::to_path_buf),
        }
    }
}

impl LaunchFacts for UserFacts {
    fn helper(&self, name: &str) -> PathBuf {
        if name != ::terminal::host::HELPER_NAME {
            return PathBuf::new();
        }
        self.terminal.helper(name)
    }

    fn var(&self, name: &str) -> Option<std::ffi::OsString> {
        if name != ide_link::HOME_VARIABLE {
            return None;
        }
        self.user_home.clone().map(Into::into)
    }

    fn app_home(&self) -> Result<PathBuf, String> {
        self.app_home.clone().ok_or_else(|| "app home unavailable".into())
    }

    fn runtime(&self) -> Result<PathBuf, RuntimeProblem> {
        self.terminal.runtime()
    }
}

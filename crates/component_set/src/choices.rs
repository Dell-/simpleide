//! The user's own choices: the ids switched off, nothing else.

use std::collections::BTreeSet;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choices {
    off: BTreeSet<String>,
}

impl Choices {
    /// Every part on: the choices of a first launch.
    pub fn all_on() -> Choices {
        Choices::default()
    }

    /// The given ids switched off by the user (ids the build does not include are allowed and kept).
    pub fn off(ids: &[&str]) -> Choices {
        Choices { off: ids.iter().map(|s| s.to_string()).collect() }
    }

    pub fn is_off(&self, id: &str) -> bool {
        self.off.contains(id)
    }

    /// The ids switched off, in id order.
    pub fn off_ids(&self) -> Vec<String> {
        self.off.iter().cloned().collect()
    }

    pub fn set_off(&mut self, id: &str) {
        self.off.insert(id.to_string());
    }

    pub fn set_on(&mut self, id: &str) {
        self.off.remove(id);
    }
}

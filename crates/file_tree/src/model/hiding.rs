//! What the rules of hiding say of the tree's entries.

use std::path::Path;

use super::FileTree;
use crate::{HiddenBy, HideRules};

impl FileTree {
    pub fn hide_rules(&self) -> &HideRules {
        &self.hide_rules
    }

    /// The selection goes on as with `show_hidden`.
    pub fn set_hide_rules(&mut self, rules: HideRules) {
        if !self.shows_hidden
            && let Some(heir) = self.heir(|path| self.any_part(path, |part| self.hidden_under(&rules, part)))
        {
            self.selected = Some(heir);
        }
        self.hide_rules = rules;
    }

    /// Whether the system hides the entry itself, whatever the rules say of that.
    pub fn is_system_hidden(&self, path: &Path) -> bool {
        let entry = path.parent().zip(path.file_name()).and_then(|(dir, name)| {
            self.folders.get(dir)?.children.iter().find(|entry| name == entry.name.as_str())
        });
        entry.is_some_and(|entry| entry.system_hidden)
    }

    fn hidden_under(&self, rules: &HideRules, path: &Path) -> bool {
        rules.hides(path, rules.system_rule() && self.is_system_hidden(path))
    }

    fn any_part(&self, path: &Path, of: impl Fn(&Path) -> bool) -> bool {
        path.ancestors().filter(|part| !part.as_os_str().is_empty()).any(of)
    }

    pub fn hides(&self, path: &Path) -> bool {
        self.hidden_under(&self.hide_rules, path)
    }

    /// Whether the entry or a folder above it is hidden.
    pub fn hides_any_part(&self, path: &Path) -> bool {
        self.any_part(path, |part| self.hides(part))
    }

    pub fn hidden_by(&self, path: &Path) -> Option<HiddenBy> {
        self.hide_rules.hidden_by(path, self.is_system_hidden(path))
    }
}

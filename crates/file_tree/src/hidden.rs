//! Which entries the tree leaves out until the user asks for them: two lists of rules, the user's own and the project's.

mod rule;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::Path;

use crate::os;
pub use rule::{Rule, RuleFault};
use rule::{Shape, matches};

const MOST_LINES: usize = 1000;
const LONGEST_LINE: usize = 1024;
/// VS Code's default (`files.exclude`), then the folders where editors keep a project's settings, this program's first. The
/// same on every system: a project's other dot names stay visible.
const INITIAL: [&str; 14] = [
    ".git",
    ".svn",
    ".hg",
    ".jj",
    ".DS_Store",
    "Thumbs.db",
    ".side",
    ".idea",
    ".vscode",
    ".vs",
    ".zed",
    ".fleet",
    ".cursor",
    ".windsurf",
];
/// How many of `INITIAL` each release of it had, the oldest first: names are only ever added, at the end.
const RELEASES: [usize; 2] = [6, INITIAL.len()];
/// The line of the global file that says which release of `INITIAL` its rows know. Not one of `HideList::KEYS`: an older
/// program carries it along.
const DEFAULTS: &str = "defaults";

/// Why a row is drawn as a hidden one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hidden {
    No,
    /// A rule hides it.
    Listed,
    /// It lies in a hidden folder.
    Inside,
}

/// A row of a list: what the rule fits is hidden, or always shown though a wider rule hides it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HideRow {
    pub rule: Rule,
    pub shown: bool,
}

/// The rows of one level, in the order they were added; the order decides nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HideList {
    pub rows: Vec<HideRow>,
    /// The global rules a project does without; the global list has none.
    pub removed: Vec<Rule>,
    /// The tree opens with the hidden entries shown. None: this level does not say.
    pub show_everything: Option<bool>,
    /// What the system hides is hidden too: names with a dot in front, or the attribute on Windows.
    pub system_rule: Option<bool>,
}

/// What hides an entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HiddenBy {
    Global(Rule),
    Project(Rule),
    System,
}

impl HideList {
    /// The keys of its lines in a file.
    pub const KEYS: [&str; 5] = ["hide", "show", "removed", "show-everything", "system-rule"];

    /// The global list while the user has none of their own.
    pub fn initial() -> Self {
        let rows = INITIAL.map(|name| HideRow { rule: Rule::parse(name).expect("a plain name"), shown: false });
        Self { rows: rows.into(), ..Self::default() }
    }

    /// Why so many or so long lines are no list: each would cost every entry of the tree.
    pub fn too_much(lines: &[(String, Vec<u8>)]) -> Option<String> {
        let own = || lines.iter().filter(|(key, _)| Self::KEYS.contains(&key.as_str()));
        if own().count() > MOST_LINES {
            return Some(format!("it has more than {MOST_LINES} lines"));
        }
        let long = own().any(|(_, value)| value.len() > LONGEST_LINE);
        long.then(|| format!("a line of it is longer than {LONGEST_LINE} bytes"))
    }

    /// The list of a file's lines, and the lines that say nothing, as they are written. Other keys are not its own.
    pub fn from_lines(lines: &[(String, Vec<u8>)]) -> (Self, Vec<String>) {
        let (mut list, mut refused) = (Self::default(), Vec::new());
        for (key, value) in lines.iter().filter(|(key, _)| Self::KEYS.contains(&key.as_str())) {
            let text = String::from_utf8_lossy(value);
            if let "show-everything" | "system-rule" = key.as_str() {
                let on = match value.as_slice() {
                    b"on" => Some(true),
                    b"off" => Some(false),
                    _ => None,
                };
                if on.is_none() {
                    refused.push(format!("{key} = {text}"));
                } else if key == "system-rule" {
                    list.system_rule = on;
                } else {
                    list.show_everything = on;
                }
                continue;
            }
            let rule = std::str::from_utf8(value).ok().and_then(|text| Rule::parse(text).ok());
            match (rule, key.as_str()) {
                (None, _) => refused.push(format!("{key} = {text}")),
                (Some(rule), "removed") => list.remove_global(rule),
                (Some(rule), key) => list.add(rule, key == "show"),
            }
        }
        (list, refused)
    }

    /// The list of the global file's lines, which hold all its rows: the names that a later release of the initial list
    /// brought come on top, once. One that the user took off since stays off.
    pub fn from_global_lines(lines: &[(String, Vec<u8>)]) -> (Self, Vec<String>) {
        let (mut list, refused) = Self::from_lines(lines);
        let initial = Self::initial().rows;
        let known = Self::release_of(lines).unwrap_or_else(|| {
            // Written before the line was: a list with first names and none of the later ones is as old as they are. One
            // with none at all was emptied by the user.
            let has = |rows: &[HideRow]| rows.iter().any(|row| list.row(&row.rule).is_some());
            let (first, later) = initial.split_at(RELEASES[0]);
            if has(first) && !has(later) { 1 } else { RELEASES.len() }
        });
        let from = known.checked_sub(1).map_or(0, |at| RELEASES.get(at).copied().unwrap_or(INITIAL.len()));
        for row in initial.into_iter().skip(from) {
            if list.row(&row.rule).is_none() {
                list.rows.push(row);
            }
        }
        (list, refused)
    }

    fn release_of(lines: &[(String, Vec<u8>)]) -> Option<usize> {
        let values = lines.iter().filter(|(key, _)| key == DEFAULTS);
        values.filter_map(|(_, value)| std::str::from_utf8(value).ok()?.parse().ok()).max()
    }

    /// What the global file is once `self` stands in place of its list: the lines of a newer version are kept.
    pub fn global_lines(&self, file: &[(String, Vec<u8>)]) -> Vec<(String, Vec<u8>)> {
        let release = Self::release_of(file).map_or(RELEASES.len(), |release| release.max(RELEASES.len()));
        let mut lines = self.lines_over(file);
        lines.retain(|(key, _)| key != DEFAULTS);
        lines.push((DEFAULTS.to_owned(), release.to_string().into_bytes()));
        lines
    }

    /// Its lines, then those of `file` that are not a list's own.
    pub fn lines_over(&self, file: &[(String, Vec<u8>)]) -> Vec<(String, Vec<u8>)> {
        let mut lines = self.lines();
        lines.extend(file.iter().filter(|(key, _)| !Self::KEYS.contains(&key.as_str())).cloned());
        lines
    }

    /// The lines of its file, sorted, so that two people's changes meet in few places.
    pub fn lines(&self) -> Vec<(String, Vec<u8>)> {
        let rows = self.rows.iter().map(|row| (if row.shown { "show" } else { "hide" }, &row.rule));
        let removed = self.removed.iter().map(|rule| ("removed", rule));
        let mut lines: Vec<_> =
            rows.chain(removed).map(|(key, rule)| (key.to_owned(), rule.to_string().into_bytes())).collect();
        for (key, value) in [("show-everything", self.show_everything), ("system-rule", self.system_rule)] {
            lines.extend(value.map(|on| (key.to_owned(), if on { "on" } else { "off" }.into())));
        }
        lines.sort();
        lines
    }

    /// This list with what differs between `before` and `after`: the act of one window on what another one may have
    /// changed meanwhile. The two swapped take the act back.
    pub fn changed(&self, before: &Self, after: &Self) -> Self {
        let mut list = self.clone();
        for row in before.rows.iter().filter(|row| !after.rows.contains(row)) {
            list.drop_rule(&row.rule);
        }
        for row in after.rows.iter().filter(|row| !before.rows.contains(row)) {
            list.put(row.clone());
        }
        list.removed.retain(|rule| !before.removed.contains(rule) || after.removed.contains(rule));
        for rule in after.removed.iter().filter(|rule| !before.removed.contains(rule)) {
            list.remove_global(rule.clone());
        }
        if before.show_everything != after.show_everything {
            list.show_everything = after.show_everything;
        }
        if before.system_rule != after.system_rule {
            list.system_rule = after.system_rule;
        }
        list
    }

    /// The list once the entry `from` is `to`: the rows about it and about what lies below it go along. None when it has no
    /// such row.
    pub fn renamed(&self, from: &Path, to: &Path) -> Option<Self> {
        let (from, to) = (rule::slashed(from)?, rule::slashed(to)?);
        let moved: Vec<_> =
            self.rows.iter().filter_map(|row| Some((row, row.rule.renamed(&from, &to)?))).collect();
        if moved.is_empty() {
            return None;
        }
        let mut list = self.clone();
        for (row, _) in &moved {
            list.drop_rule(&row.rule);
        }
        for (row, rule) in moved {
            list.put(HideRow { rule, shown: row.shown });
        }
        Some(list)
    }

    pub fn row(&self, rule: &Rule) -> Option<&HideRow> {
        self.rows.iter().find(|row| row.rule.same(rule))
    }

    /// In place of a row of the same rule.
    pub fn put(&mut self, row: HideRow) {
        self.drop_rule(&row.rule);
        self.rows.push(row);
    }

    /// One row per rule: a second one of the same rule replaces it, but in a file "shown" wins whatever stands last.
    fn add(&mut self, rule: Rule, shown: bool) {
        match self.rows.iter_mut().find(|row| row.rule.same(&rule)) {
            Some(row) => row.shown |= shown,
            None => self.rows.push(HideRow { rule, shown }),
        }
    }

    /// Whether a project does without this global rule.
    pub fn is_removed(&self, rule: &Rule) -> bool {
        self.removed.iter().any(|removed| removed.same(rule))
    }

    pub fn remove_global(&mut self, rule: Rule) {
        if !self.is_removed(&rule) {
            self.removed.push(rule);
        }
    }

    pub fn put_back(&mut self, rule: &Rule) {
        self.removed.retain(|removed| !removed.same(rule));
    }

    pub fn drop_rule(&mut self, rule: &Rule) {
        self.rows.retain(|row| !row.rule.same(rule));
    }
}

/// The two lists as they act together.
#[derive(Clone, Debug)]
pub struct HideRules {
    global: HideList,
    project: HideList,
    levels: [Level; 2],
}

impl Default for HideRules {
    fn default() -> Self {
        Self::new(HideList::initial(), HideList::default())
    }
}

impl HideRules {
    pub fn new(global: HideList, project: HideList) -> Self {
        let kept = global.rows.iter().filter(|row| !project.is_removed(&row.rule));
        let levels = [Level::of(project.rows.iter()), Level::of(kept)];
        Self { global, project, levels }
    }

    pub fn global(&self) -> &HideList {
        &self.global
    }

    pub fn project(&self) -> &HideList {
        &self.project
    }

    pub fn show_everything(&self) -> bool {
        self.project.show_everything.or(self.global.show_everything).unwrap_or_default()
    }

    pub fn system_rule(&self) -> bool {
        self.project.system_rule.or(self.global.system_rule).unwrap_or_default()
    }

    /// Whether a rule hides the entry itself; `path` is relative to the open folder, `by_system`: the system hides it.
    pub fn hides(&self, path: &Path, by_system: bool) -> bool {
        let system = by_system && self.system_rule();
        // A name that is no text cannot be in a list.
        let (Some(path), Some(name)) = (rule::slashed(path), path.file_name().and_then(|name| name.to_str())) else {
            return system;
        };
        let (path, name) = (folded(&path), folded(name));
        self.levels.iter().find_map(|level| level.shows(&path, &name)).map_or(system, |shown| !shown)
    }

    /// The row to blame when `hides` says so.
    pub fn hidden_by(&self, path: &Path, by_system: bool) -> Option<HiddenBy> {
        if !self.hides(path, by_system) {
            return None;
        }
        let of = |list: &HideList, removed: &HideList| {
            let (path, name) = (rule::slashed(path)?, path.file_name()?.to_str()?);
            let (path, name) = (folded(&path), folded(name));
            let rows = list.rows.iter().filter(|row| !row.shown && !removed.is_removed(&row.rule));
            let fitting = rows.map(|row| (row.rule.folded(), &row.rule)).filter(|(shape, _)| matches(shape, &path, &name));
            fitting.min_by_key(|(shape, _)| shape.rank()).map(|(_, rule)| rule.clone())
        };
        let own = of(&self.project, &HideList::default()).map(HiddenBy::Project);
        Some(own.or_else(|| of(&self.global, &self.project).map(HiddenBy::Global)).unwrap_or(HiddenBy::System))
    }

    /// The project's list once this one entry is hidden; none when its name cannot be kept.
    pub fn hiding(&self, path: &Path, by_system: bool) -> Option<HideList> {
        self.with(path, by_system, false)
    }

    /// The project's list once this one entry is shown. A global row is never touched.
    pub fn showing(&self, path: &Path, by_system: bool) -> Option<HideList> {
        self.with(path, by_system, true)
    }

    /// The global list alone, as a project with no list of its own has it.
    pub fn global_alone(&self) -> Self {
        Self::new(self.global.clone(), HideList::default())
    }

    /// The global list once the entry at this path is hidden, or shown, in every project; none when the path cannot be
    /// kept. The project's list is left out of the question. A name or a pattern stays on the list, for it acts elsewhere.
    pub fn everywhere(&self, path: &Path, by_system: bool, shown: bool) -> Option<HideList> {
        let rule = Rule::of_path(path)?;
        let mut global = self.global.clone();
        global.drop_rule(&rule);
        if Self::new(global.clone(), HideList::default()).hides(path, by_system) == shown {
            global.add(rule, shown);
        }
        Some(global)
    }

    fn with(&self, path: &Path, by_system: bool, shown: bool) -> Option<HideList> {
        let rule = Rule::of_path(path)?;
        let mut project = self.project.clone();
        project.drop_rule(&rule);
        // The entry needs no row of its own when what is left does the same.
        if Self::new(self.global.clone(), project.clone()).hides(path, by_system) == shown {
            project.add(rule, shown);
        }
        Some(project)
    }
}

/// The rows of one level, ready for a question per entry; the values say whether the entry is shown.
#[derive(Clone, Debug, Default)]
struct Level {
    paths: HashMap<String, bool>,
    names: HashMap<String, bool>,
    patterns: Vec<(Shape, bool)>,
}

impl Level {
    fn of<'a>(rows: impl Iterator<Item = &'a HideRow>) -> Self {
        let mut level = Self::default();
        for HideRow { rule, shown } in rows {
            match rule.folded() {
                Shape::Path(path) => *level.paths.entry(path).or_default() |= shown,
                Shape::Name(name) => *level.names.entry(name).or_default() |= shown,
                pattern => level.patterns.push((pattern, *shown)),
            }
        }
        level
    }

    /// A path goes before a name, a name before a pattern; of two patterns that fit, "shown" wins.
    fn shows(&self, path: &str, name: &str) -> Option<bool> {
        let exact = self.paths.get(path).or_else(|| self.names.get(name)).copied();
        exact.or_else(|| {
            let fits = self.patterns.iter().filter(|(pattern, _)| matches(pattern, path, name));
            fits.map(|(_, shown)| *shown).reduce(|one, other| one || other)
        })
    }
}

fn folded(text: &str) -> String {
    if os::FILE_NAMES_IGNORE_CASE { text.to_lowercase() } else { text.to_owned() }
}

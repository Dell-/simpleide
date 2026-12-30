//! The rows of the page: which rules are shown on a side, and what each says of itself.

use contract::settings::SettingsLevel;
use file_tree::{HideList, HideRow, Rule, SYSTEM_HIDES, is_system_hidden_name};
use gpui_kit::{App, SharedString};

use super::Page;

pub(super) const EVERYTHING: Toggle = Toggle {
    id: "tree-everything",
    name: "Show everything",
    says: "The tree opens with hidden files shown. The eye above the tree still hides them.",
    of: |list| list.show_everything,
    set: |list, on| list.show_everything = on,
};
pub(super) const SYSTEM: Toggle = Toggle {
    id: "tree-system-rule",
    name: "Hide what the system hides",
    says: SYSTEM_HIDES,
    of: |list| list.system_rule,
    set: |list, on| list.system_rule = on,
};

/// A switch of the page; a project's own value goes before the global one.
pub(super) struct Toggle {
    pub(super) id: &'static str,
    pub(super) name: &'static str,
    pub(super) says: &'static str,
    pub(super) of: fn(&HideList) -> Option<bool>,
    pub(super) set: fn(&mut HideList, Option<bool>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// Of the shown side: its x takes it away.
    Own,
    /// Shown on the project's side; its x takes it away for this project.
    FromGlobal,
    /// A global one the project does without: its arrow puts it back.
    Removed,
}

#[derive(Clone, Debug)]
pub(super) struct ListRow {
    pub(super) row: HideRow,
    pub(super) kind: Kind,
    /// A removed one that the system's rule hides all the same.
    pub(super) by_system: bool,
    pub(super) note: Option<SharedString>,
}

impl ListRow {
    pub(super) fn text(&self) -> String {
        self.row.rule.shown()
    }

    /// Whether what it fits is seen in the tree.
    pub(super) fn is_open(&self) -> bool {
        if self.kind == Kind::Removed { !self.by_system } else { self.row.shown }
    }
}

pub(super) struct Group {
    pub(super) title: SharedString,
    pub(super) rows: Vec<ListRow>,
}

impl Page {
    fn rows(&self, list: &HideList, kind: impl Fn(&Rule) -> Kind, project: &HideList, cx: &App) -> Vec<ListRow> {
        let hidden = self.hidden.read(cx);
        let system_rule = hidden.rules().system_rule();
        let mut rows: Vec<_> = list
            .rows
            .iter()
            .map(|row| {
                let kind = kind(&row.rule);
                let by_system = system_rule && row.rule.name().is_some_and(is_system_hidden_name);
                let note = if kind == Kind::Removed {
                    let now = if by_system { "still hidden by the system's rule" } else { "shown here" };
                    format!("Removed in {}: {now}. Global keeps it.", self.project)
                } else {
                    let removed = !self.is_project() && project.is_removed(&row.rule);
                    let notes = [
                        row.rule.is_name().then(|| "in any folder".to_owned()),
                        row.shown.then(|| "always shown".to_owned()),
                        removed.then(|| format!("removed in {}", self.project)),
                        hidden.is_missing(&row.rule).then(|| "not in the project now".to_owned()),
                    ];
                    notes.into_iter().flatten().collect::<Vec<_>>().join(", ")
                };
                ListRow { row: row.clone(), kind, by_system, note: (!note.is_empty()).then(|| note.into()) }
            })
            .filter(|row| self.typed.is_empty() || row.text().to_lowercase().contains(&self.typed))
            .collect();
        rows.sort_by_cached_key(|row| (row.text().trim_start_matches('/').to_lowercase(), row.text()));
        rows
    }

    /// The groups that have a row, or all while nothing is searched for.
    pub(super) fn list_groups(&self, cx: &App) -> Vec<Group> {
        let hidden = self.hidden.read(cx);
        let (global, project) = (hidden.list(SettingsLevel::Global), hidden.list(SettingsLevel::Project));
        let mut groups = if self.is_project() {
            let kept = |rule: &Rule| if project.is_removed(rule) { Kind::Removed } else { Kind::FromGlobal };
            vec![
                Group { title: format!("Added in {}", self.project).into(), rows: self.rows(project, |_| Kind::Own, project, cx) },
                Group { title: "From Global".into(), rows: self.rows(global, kept, project, cx) },
            ]
        } else {
            vec![Group { title: "Hidden files".into(), rows: self.rows(global, |_| Kind::Own, project, cx) }]
        };
        if !self.typed.is_empty() {
            groups.retain(|group| !group.rows.is_empty());
        }
        groups
    }

    pub(super) fn toggles(&self) -> Vec<Toggle> {
        let found = |toggle: &Toggle| self.typed.is_empty() || toggle.name.to_lowercase().contains(&self.typed);
        [EVERYTHING, SYSTEM].into_iter().filter(found).collect()
    }

    pub(super) fn finds_anything(&self, cx: &App) -> bool {
        !self.toggles().is_empty() || !self.list_groups(cx).is_empty()
    }

    /// What Reset All brings back and takes away; none: the side is as after it.
    pub(super) fn reset_to(&self, cx: &App) -> Option<(HideList, Vec<String>)> {
        let hidden = self.hidden.read(cx);
        let now = hidden.list(self.level);
        let after = if self.is_project() { HideList::default() } else { HideList::initial() };
        let named = |rows: &mut dyn Iterator<Item = String>| rows.collect::<Vec<_>>().join(", ");
        let mut says = Vec::new();
        let back = after.rows.iter().filter(|row| !now.rows.contains(row)).map(|row| row.rule.shown());
        let goes = now.rows.iter().filter(|row| !after.rows.contains(row)).map(|row| row.rule.shown());
        for (word, rows) in [
            ("Comes back", named(&mut back.chain(now.removed.iter().map(Rule::shown)))),
            ("Goes", named(&mut { goes })),
        ] {
            if !rows.is_empty() {
                says.push(format!("{word}: {rows}."));
            }
        }
        if [EVERYTHING, SYSTEM].iter().any(|toggle| (toggle.of)(now).is_some()) {
            says.push(if self.is_project() { "The switches follow Global." } else { "Both switches go off." }.to_owned());
        }
        (!says.is_empty()).then_some((after, says))
    }
}

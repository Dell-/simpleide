//! What the app cannot do on the system it runs on: one pattern for the notice and for the issue that reports it.

use crate::shortcuts::System;

pub const REPORT: &str = "Report on GitHub";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotBuilt<'a> {
    pub feature: &'a str,
    pub cannot: &'a str,
    pub lacks: &'a str,
    pub kept: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotHere {
    pub title: String,
    pub detail: String,
    pub issue_title: String,
    pub issue_body: String,
}

pub fn not_here(what: NotBuilt, system: System, version: &str) -> NotHere {
    let NotBuilt { feature, cannot, lacks, kept } = what;
    let system = system.name();
    NotHere {
        title: format!("Cannot {cannot}: simple-ide {lacks} on {system} yet."),
        detail: format!("{kept} Please report it on GitHub, so that we know it is needed."),
        issue_title: format!("[{feature}] Not built for {system}"),
        issue_body: format!("Feature: {feature}\nSystem: {system}\nsimple-ide: {version}"),
    }
}

pub fn not_built_here(what: NotBuilt) -> NotHere {
    not_here(what, System::HERE, env!("CARGO_PKG_VERSION"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notices::{Notice, Notices, TERMINAL_NOT_BUILT};

    const SYSTEMS: [(System, &str); 3] =
        [(System::Linux, "Linux"), (System::Macos, "macOS"), (System::Windows, "Windows")];

    fn notice(said: &NotHere) -> Notice {
        Notice { id: 0, title: said.title.clone(), detail: said.detail.clone(), path: None, detail_path: None }
    }

    #[test]
    fn the_terminal_is_said_in_the_same_two_lines_on_every_system() {
        for (system, name) in SYSTEMS {
            let said = not_here(TERMINAL_NOT_BUILT, system, "0.5.87");
            assert_eq!(said.title, format!("Cannot open a terminal or an agent: simple-ide has no terminals on {name} yet."));
            assert_eq!(
                said.detail,
                "The rest of simple-ide works without them. Please report it on GitHub, so that we know it is needed."
            );
            for line in [&said.title, &said.detail] {
                assert!(!line.contains(['/', '\\', '~']), "no path: {line}");
            }
        }
    }

    #[test]
    fn each_word_of_a_part_is_where_the_pattern_puts_it() {
        let what = NotBuilt { feature: "Feature", cannot: "do this", lacks: "lacks that", kept: "Kept." };
        let said = not_here(what, System::Linux, "1.2.3");
        assert_eq!(said.title, "Cannot do this: simple-ide lacks that on Linux yet.");
        assert_eq!(said.detail, "Kept. Please report it on GitHub, so that we know it is needed.");
        assert_eq!(said.issue_title, "[Feature] Not built for Linux");
        assert_eq!(REPORT, "Report on GitHub");
    }

    #[test]
    fn the_issue_names_the_feature_the_system_and_the_version_only() {
        let said = not_here(TERMINAL_NOT_BUILT, System::Windows, "0.5.87");
        assert_eq!(said.issue_title, "[Terminal] Not built for Windows");
        assert_eq!(said.issue_body, "Feature: Terminal\nSystem: Windows\nsimple-ide: 0.5.87");
    }

    #[test]
    fn one_cause_is_shown_once() {
        let (one, two) =
            (not_built_here(TERMINAL_NOT_BUILT), not_built_here(TERMINAL_NOT_BUILT));
        assert_eq!(one, two);
        assert!(!one.title.is_empty());
        let mut notices = Notices::default();
        notices.push(notice(&one));
        notices.push(notice(&two));
        assert_eq!(notices.shown().len(), 1);
    }
}

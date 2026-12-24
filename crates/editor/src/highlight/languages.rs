//! The built-in list, as data (AR-14). The tables are in `languages/`.

use super::{Language, Rule, class};

/// A rule that colours its match and stays in the state.
pub(crate) const fn rule(pattern: &'static str, class: &'static str) -> Rule {
    Rule { pattern, class: Some(class), next: None }
}

/// A rule that colours its match and moves to state `next`.
pub(crate) const fn enter(pattern: &'static str, class: &'static str, next: usize) -> Rule {
    Rule { pattern, class: Some(class), next: Some(next) }
}

/// A rule that moves to state `next` without colouring (an empty pattern such as `\z` ends a line-bound construct).
pub(crate) const fn leave(pattern: &'static str, next: usize) -> Rule {
    Rule { pattern, class: None, next: Some(next) }
}

pub mod c;
pub mod cpp;
pub mod css;
pub mod diff;
pub mod dockerfile;
pub mod go;
pub mod html;
pub mod ini;
pub mod java;
pub mod javascript;
pub mod json;
pub mod makefile;
pub mod markdown;
pub mod python;
pub mod rust;
pub mod shell;
pub mod sql;
pub mod toml;
pub mod typescript;
pub mod xml;
pub mod yaml;

/// The block comment of the C family: state 1 of a language whose code is state 0. A language puts it at index 1.
pub(crate) static BLOCK_COMMENT: [Rule; 2] = [enter(r"\*/", class::COMMENT, 0), rule(r"[^*]+|\*", class::COMMENT)];

/// Every built-in language, each compiled at its first use by the caller.
pub fn languages() -> Vec<Language> {
    vec![
        rust::rust(),
        json::json(),
        toml::toml(),
        markdown::markdown(),
        yaml::yaml(),
        shell::shell(),
        python::python(),
        javascript::javascript(),
        typescript::typescript(),
        html::html(),
        css::css(),
        c::c(),
        cpp::cpp(),
        xml::xml(),
        sql::sql(),
        ini::ini(),
        dockerfile::dockerfile(),
        makefile::makefile(),
        diff::diff(),
        go::go(),
        java::java(),
    ]
}

#[cfg(test)]
#[path = "languages_tests.rs"]
mod languages_tests;

#[cfg(test)]
#[path = "samples_table.rs"]
mod samples_table;
#[cfg(test)]
#[path = "samples_tests.rs"]
mod samples_tests;

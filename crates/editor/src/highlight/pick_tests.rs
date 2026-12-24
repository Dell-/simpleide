//! Unit tests of `pick`. Registered in `pick.rs`.

use super::*;
use crate::highlight::test_support::Rng;

const fn names(names: &'static [&'static str]) -> FileTypes {
    FileTypes { names, extensions: &[] }
}

const fn exts(extensions: &'static [&'static str]) -> FileTypes {
    FileTypes { names: &[], extensions }
}

const fn cand(files: FileTypes, contributed: bool) -> Candidate {
    Candidate { files, contributed }
}

/// The identity of the answer, whatever the list order: (the candidate's first extension or name, contributed).
fn who(file: &str, list: &[Candidate]) -> Option<(&'static str, bool)> {
    pick(file, list).map(|i| {
        let c = list[i];
        (c.files.extensions.first().or(c.files.names.first()).copied().unwrap_or(""), c.contributed)
    })
}

/// Break: an extension beating an exact name, or the name matched as a suffix (`Makefile.mk`, `my.Makefile`).
/// A bug (an exact name beats an extension).
#[test]
fn an_exact_name_beats_an_extension() {
    let list = [cand(exts(&["mk"]), false), cand(names(&["Makefile"]), false)];
    assert_eq!(pick("Makefile", &list), Some(1));
    assert_eq!(pick("x.mk", &list), Some(0));
    assert_eq!(pick("Makefile.mk", &list), Some(0));
    assert_eq!(pick("my.Makefile", &list), None);
    // Even against a longer extension.
    let list = [cand(exts(&["build.gradle"]), false), cand(names(&["build.gradle"]), false)];
    assert_eq!(pick("build.gradle", &list), Some(1));
}

/// Break: two contributions that fit equally (the point gives them in component id order) told apart by their file
/// types, so the later component's can win. A bug (then the registry's order).
#[test]
fn of_two_equal_candidates_the_earlier_wins() {
    let list = [cand(exts(&["ts", "zz"]), true), cand(exts(&["ts"]), true)];
    assert_eq!(pick("x.ts", &list), Some(0));
    assert_eq!(pick("x.ts", &[list[1], list[0]]), Some(0));
}

/// Break: the tie broken by list order or by a map's iteration order (the same file coloured differently at the
/// next launch). Equal specificity: contributed beats built-in; 200 seeded shuffles give one answer. A bug
/// (the same at every launch).
#[test]
fn a_contribution_beats_the_built_in_in_any_list_order() {
    let base = [
        cand(exts(&["ts"]), false),
        cand(exts(&["d.ts"]), false),
        cand(exts(&["ts"]), true),
        cand(names(&["Makefile"]), false),
        cand(exts(&["mk"]), true),
    ];
    let expect = [
        ("a.d.ts", Some(("d.ts", false))),
        ("x.ts", Some(("ts", true))),
        ("Makefile", Some(("Makefile", false))),
        ("x.mk", Some(("mk", true))),
        ("x.xyz", None),
    ];
    let mut rng = Rng(7);
    for round in 0..200 {
        let mut list = base;
        for i in (1..list.len()).rev() {
            list.swap(i, rng.below(i + 1));
        }
        for (file, want) in expect {
            assert_eq!(who(file, &list), want, "{file} in round {round}");
        }
    }
    // Without the contributed pair: the built-in `ts` is the only one.
    assert_eq!(who("x.ts", &base[..2]), Some(("ts", false)));
    // Contributed against built-in alone, in both list orders.
    let two = [cand(exts(&["ts"]), true), cand(exts(&["ts"]), false)];
    assert_eq!(pick("x.ts", &two), Some(0));
    assert_eq!(pick("x.ts", &[two[1], two[0]]), Some(1));
}

/// Break (bug): the code of a Markdown fence is plain because its info string is not a file extension.
#[test]
fn a_fence_names_its_language_by_name_extension_or_file_name() {
    let languages = crate::highlight::languages();
    let name = |info| of_fence(info, &languages).map(|index| languages[index].name);
    for (info, language) in [
        ("rust", "Rust"),
        ("rs", "Rust"),
        ("rust,ignore", "Rust"),
        ("Python", "Python"),
        ("ts title=a.ts", "TypeScript"),
        ("console", "Shell"),
        ("c++", "C++"),
        ("dockerfile", "Dockerfile"),
        ("jsonc", "JSON"),
    ] {
        assert_eq!(name(info), Some(language), "{info}");
    }
    assert_eq!((name(""), name("mermaid")), (None, None));
}

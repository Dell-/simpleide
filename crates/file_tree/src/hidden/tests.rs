use std::path::Path;

use super::*;

fn list(hide: &[&str], show: &[&str], removed: &[&str]) -> HideList {
    let line = |key: &'static str| move |text: &&str| (key.to_owned(), text.as_bytes().to_vec());
    let lines: Vec<_> = hide
        .iter()
        .map(line("hide"))
        .chain(show.iter().map(line("show")))
        .chain(removed.iter().map(line("removed")))
        .collect();
    let (list, refused) = HideList::from_lines(&lines);
    assert_eq!(refused, Vec::<String>::new());
    list
}

fn hides(global: &HideList, project: &HideList, path: &str) -> bool {
    HideRules::new(global.clone(), project.clone()).hides(Path::new(path), false)
}

// Breaks (bug): a rule reaches further than it says (`/docs/old` hides `src/docs/old`, `*` takes a `/`, `git` hides
// `.git`), or a pattern with two stars misses.
#[test]
fn a_rule_fits_exactly_what_it_says() {
    let table = [
        ("target", "target", true),
        ("target", "a/b/target", true),
        ("target", "targets", false),
        ("target/", "a/target", true),
        ("/docs/old", "docs/old", true),
        ("docs/old", "docs/old", true),
        ("/docs/old", "src/docs/old", false),
        ("/docs/old", "docs", false),
        ("/build", "a/build", false),
        ("*.log", "logs/a.log", true),
        ("*.log", ".log", true),
        ("*.log", "a.log.txt", false),
        ("a*b*c", "a1b2c", true),
        ("a*b*c", "ac", false),
        ("a*a", "a", false),
        ("*", "anything", true),
        ("**.log", "a.log", true),
        ("/logs/*.log", "logs/a.log", true),
        ("/logs/*.log", "logs/deep/a.log", false),
        ("/*/cache", "a/cache", true),
        ("/*/cache", "a/b/cache", false),
        (r"\*.log", "a.log", false),
        (r"\*.log", "*.log", true),
    ];
    for (rule, path, expected) in table {
        assert_eq!(hides(&list(&[rule], &[], &[]), &HideList::default(), path), expected, "{rule} on {path}");
    }
}

// Breaks (bug): a rule that means nothing, or leaves the project, is taken.
#[test]
fn a_rule_that_says_nothing_is_refused_with_the_reason() {
    use RuleFault::*;
    let table = [("", Empty), ("  ", Empty), ("/", Empty), ("..", NotInProject), ("/a/../b", NotInProject)];
    let more = [("a//b", NotInProject), ("//a", NotInProject), ("./a", NotInProject), ("a\nb", UnseenSign)];
    for (text, fault) in table.into_iter().chain(more) {
        assert_eq!(Rule::parse(text), Err(fault), "{text:?}");
    }
}

// Breaks (bug): the wrong row decides: Global over the project, a pattern over a path, hidden over an equal shown one.
#[test]
fn the_project_goes_first_then_a_path_a_name_and_a_pattern_and_shown_wins_among_equals() {
    let none = HideList::default();
    let global = list(&["target", "*.log", "/a/keep"], &[], &[]);
    let table = [
        (list(&[], &["*.log"], &[]), "x.log", false),
        (list(&[], &["/logs/keep.log"], &[]), "logs/keep.log", false),
        (list(&[], &["/logs/keep.log"], &[]), "logs/other.log", true),
        (list(&["*.log"], &["keep.log"], &[]), "keep.log", false),
        (list(&["/a/keep.log"], &["keep.log"], &[]), "a/keep.log", true),
        (list(&["a*"], &["*b"], &[]), "ab", false),
        (list(&["*b"], &["a*"], &[]), "ab", false),
        (list(&["one"], &["one"], &[]), "one", false),
        // A row of the project decides even where Global's is narrower.
        (list(&[], &["keep"], &[]), "a/keep", false),
        (list(&[], &[], &["target"]), "target", false),
        (list(&[], &[], &["target"]), "x.log", true),
        (list(&["/target"], &[], &["target"]), "target", true),
        (none.clone(), "target", true),
    ];
    for (project, path, expected) in table {
        assert_eq!(hides(&global, &project, path), expected, "{:?} on {path}", project.lines());
    }
}

// Breaks (bug): an exception inside a hidden folder brings the folder back, or what lies in it counts as shown.
#[test]
fn what_lies_in_a_hidden_folder_is_hidden_with_it() {
    let rules = HideRules::new(list(&["logs"], &[], &[]), list(&[], &["/logs/keep.log"], &[]));
    assert!(rules.hides(Path::new("logs"), false) && !rules.hides(Path::new("logs/keep.log"), false));
}

// Breaks (bug): Hide or Always Show does not do it, changes another entry, leaves a row that does nothing, or touches
// Global.
#[test]
fn hide_and_always_show_change_the_projects_list_by_one_entry() {
    let rules = HideRules::new(list(&["*.log"], &[], &[]), HideList::default());
    let of = |rules: &HideRules, project: HideList| HideRules::new(rules.global().clone(), project);

    let hidden = of(&rules, rules.hiding(Path::new("docs/old"), false).expect("a plain path"));
    assert_eq!(hidden.project(), &list(&["/docs/old"], &[], &[]));
    assert!(hidden.hides(Path::new("docs/old"), false) && !hidden.hides(Path::new("src/docs/old"), false));
    assert_eq!(hidden.showing(Path::new("docs/old"), false), Some(HideList::default()));

    let shown = of(&rules, rules.showing(Path::new("keep.log"), false).expect("a plain path"));
    assert_eq!(shown.project(), &list(&[], &["/keep.log"], &[]));
    assert!(!shown.hides(Path::new("keep.log"), false) && shown.hides(Path::new("a/keep.log"), false));
    assert_eq!(shown.hiding(Path::new("keep.log"), false), Some(HideList::default()));

    assert_eq!(rules.hiding(Path::new("a.log"), false), Some(HideList::default()), "it is hidden already");
    assert_eq!(rules.showing(Path::new("a.txt"), false), Some(HideList::default()), "it is shown already");
    assert_eq!(rules.hiding(Path::new(""), false), None);
    assert_eq!(rules.hiding(Path::new("line\nbreak"), false), None);
}

// Breaks (bug): hiding a file whose name has a star or a `\` hides its neighbours too, or is lost by the file.
#[test]
fn a_name_with_the_signs_of_a_pattern_is_hidden_alone_and_survives_the_file() {
    // Where a `\` parts folders, no name has one.
    let can_be = |name: &&&str| !(std::path::is_separator('\\') && name.contains('\\'));
    for name in ["a*b", r"a\*b", r"a\b", r"a\\"].iter().filter(can_be) {
        let project = HideRules::default().hiding(Path::new(name), false).expect("it can be kept");
        let (read, refused) = HideList::from_lines(&project.lines());
        assert_eq!((&read, refused.len()), (&project, 0), "{name}");
        let rules = HideRules::new(HideList::initial(), read);
        assert!(rules.hides(Path::new(name), false) && !rules.hides(Path::new("a-b"), false), "{name}");
    }
    let spaced = HideRules::default().hiding(Path::new(" ends with a space "), false);
    assert_eq!(spaced, None, "the file would give back another name");
}

// Breaks (bug): a line is lost or doubled by the file, a damaged one takes the good ones with it, or a colleague's
// removal of a rule that is not in this computer's Global is dropped.
#[test]
fn the_lines_of_a_list_come_back_and_a_damaged_one_is_named() {
    let kept = list(&["target", "/docs/old", "*.log"], &["/logs/keep.log"], &["not-here"]);
    let (read, refused) = HideList::from_lines(&kept.lines());
    assert_eq!(read.lines(), kept.lines());
    assert!(refused.is_empty());

    let line = |key: &str, value: &[u8]| (key.to_owned(), value.to_vec());
    let lines =
        [line("hide", b"a"), line("hide", b".."), line("show", b"\xff"), line("later", b"x"), line("hide", b"a")];
    let (read, refused) = HideList::from_lines(&lines);
    assert_eq!(read, list(&["a"], &[], &[]));
    assert_eq!(refused, ["hide = ..", "show = \u{fffd}"]);
}

// Break (bug): letter case is not treated as the system's files treat it.
#[test]
fn letter_case_counts_where_it_counts_for_files() {
    assert_eq!(HideRules::default().hides(Path::new("THUMBS.DB"), false), os::FILE_NAMES_IGNORE_CASE);
    assert_eq!(hides(&list(&["*.LOG"], &[], &[]), &HideList::default(), "a.log"), os::FILE_NAMES_IGNORE_CASE);
}

// Breaks (bug): the change of one window takes away what another one added meanwhile, or its undo does.
#[test]
fn a_change_is_made_to_what_stands_there_now_and_so_is_its_undo() {
    let before = list(&["target", "*.log"], &[], &["dist"]);
    let after = HideList { system_rule: Some(true), ..list(&["*.log", "/docs"], &["target"], &["build"]) };
    let theirs = list(&["target", "*.log", "theirs"], &[], &["dist", "out"]);
    let sorted = |list: &HideList| list.lines();
    let made = theirs.changed(&before, &after);
    let expected = HideList {
        system_rule: Some(true),
        ..list(&["*.log", "/docs", "theirs"], &["target"], &["build", "out"])
    };
    assert_eq!(sorted(&made), sorted(&expected));
    assert_eq!(sorted(&made.changed(&after, &before)), sorted(&theirs));
}

// Breaks (bug): the system's rule beats a row of the list, or acts though no level turns it on; the project's switch does
// not go before the global one; a switch is lost in the file.
#[test]
fn the_systems_rule_comes_after_the_list_and_the_projects_switch_first() {
    let on = HideList { system_rule: Some(true), ..list(&[], &[".env"], &[]) };
    let off = HideList { system_rule: Some(false), ..HideList::default() };
    let hides = |global: &HideList, project: &HideList, path: &str| {
        HideRules::new(global.clone(), project.clone()).hides(Path::new(path), true)
    };
    let none = HideList::default();
    assert!(!hides(&none, &none, ".cache"));
    assert!(hides(&on, &none, ".cache") && !hides(&on, &none, ".env"));
    assert!(!hides(&on, &off, ".cache") && hides(&off, &on, ".cache"));
    assert_eq!(HideList::from_lines(&on.lines()), (on, Vec::new()));
    let (list, refused) = HideList::from_lines(&[("system-rule".to_owned(), b"perhaps".to_vec())]);
    assert_eq!((list, refused), (none, vec!["system-rule = perhaps".to_owned()]));
}

// Breaks (bug): the tooltip of a hidden row blames a rule that does not decide, or a level that does not have it.
#[test]
fn the_rule_that_hides_an_entry_is_named() {
    let global = HideList { system_rule: Some(true), ..list(&["*.log", "target"], &[], &[]) };
    let rules = HideRules::new(global, list(&["/a/target"], &["keep.log"], &[]));
    let of = |path: &str| rules.hidden_by(Path::new(path), path.starts_with('.'));
    let rule = |text| Rule::parse(text).unwrap();
    assert_eq!(of("a/target"), Some(HiddenBy::Project(rule("/a/target"))));
    assert_eq!(of("b/target"), Some(HiddenBy::Global(rule("target"))));
    assert_eq!(of("x.log"), Some(HiddenBy::Global(rule("*.log"))));
    assert_eq!(of(".cache"), Some(HiddenBy::System));
    assert_eq!(of("keep.log"), None);
}

// Breaks (bug, security): a list that came with a project makes the app look outside the project's folder, on Windows at a
// server that the list names.
#[test]
fn only_a_path_inside_the_project_is_looked_up() {
    let path = |text: &str| Rule::parse(text).unwrap().path().map(Path::to_path_buf);
    assert_eq!(path("/docs/old"), Some("docs/old".into()));
    assert_eq!(path("docs"), None);
    if Path::new(r"C:\x").is_absolute() {
        for text in [r"/\\\\server\\share\\x", "/C:/x", r"/..\\..\\x"] {
            assert_eq!(path(text), None, "{text}");
        }
    }
}

// Breaks (bug, security): a row reads as another name than the one it hides.
#[test]
fn a_sign_that_cannot_be_seen_is_written_out() {
    let rule = Rule::parse("a\u{202e}gpj.\u{200b}exe").unwrap();
    assert_eq!(rule.shown(), r"a\u{202e}gpj.\u{200b}exe");
    assert_eq!(rule.to_string(), "a\u{202e}gpj.\u{200b}exe", "the file keeps the name");
    assert_eq!(Rule::parse("\u{442}\u{435}\u{43a}\u{430} 1").unwrap().shown(), "\u{442}\u{435}\u{43a}\u{430} 1");
}

// Breaks (bug, security): an accepted file with a hundred thousand rows freezes the window.
#[test]
fn a_file_with_too_many_or_too_long_lines_is_no_list() {
    let lines = |count: usize, value: &str| vec![("hide".to_owned(), value.as_bytes().to_vec()); count];
    assert_eq!(HideList::too_much(&lines(1000, "a")), None);
    assert_eq!(HideList::too_much(&lines(1001, "a")).as_deref(), Some("it has more than 1000 lines"));
    assert!(HideList::too_much(&lines(1, &"a".repeat(1025))).is_some());
}

// Breaks (bug): a hidden folder comes back when it is renamed, what a rule says below it is lost, or a rule about another
// entry whose name only starts the same goes along.
#[test]
fn the_paths_of_a_list_go_along_with_a_rename() {
    let before = list(&["/docs/old", "/docs/old/a/x", "/docs/older", "old", "/docs/old/*.log"], &["/docs/old/b"], &[]);
    let after = before.renamed(Path::new("docs/old"), Path::new("new")).unwrap();
    let expected = list(&["/new", "/new/a/x", "/docs/older", "old", "/new/*.log"], &["/new/b"], &[]);
    assert_eq!(after.lines(), expected.lines());
    assert_eq!(before.renamed(Path::new("src"), Path::new("lib")), None);
    assert_eq!(before.renamed(Path::new("docs/old/a/x/y"), Path::new("z")), None, "below the row's own path");
}

// Breaks (bug): a pick for every project is a rule of the name alone, which hides it in every folder; or a click on what a
// name or a pattern hides does not show it at that place, or a second click leaves a row behind.
#[test]
fn a_pick_for_every_project_is_the_path_and_a_second_one_takes_it_back() {
    let old = Path::new("docs/old");
    let rules = |global: HideList| HideRules::new(global, HideList::default());
    let hidden = rules(HideList::default()).everywhere(old, false, false).unwrap();
    assert_eq!(hidden.lines(), list(&["/docs/old"], &[], &[]).lines());
    assert!(!rules(hidden.clone()).hides(Path::new("old"), false), "that path alone");
    assert_eq!(rules(hidden).everywhere(old, false, true).unwrap().lines(), HideList::default().lines());

    let shown = rules(list(&["old"], &[], &[])).everywhere(old, false, true).unwrap();
    assert_eq!(shown.lines(), list(&["old"], &["/docs/old"], &[]).lines(), "the name hides it elsewhere");
    assert_eq!(rules(shown).everywhere(old, false, false).unwrap().lines(), list(&["old"], &[], &[]).lines());
    let own = HideRules::new(HideList::default(), list(&["old"], &[], &[]));
    assert!(!own.global_alone().hides(old, false));
}

// Breaks (bug): a saved global list never gets a name that the initial list gained later, gets one back that the user took
// off, or an emptied list fills again.
#[test]
fn a_saved_global_list_gets_the_later_names_once() {
    let hide = |names: &[&str]| -> Vec<_> { names.iter().map(|name| ("hide".to_owned(), name.as_bytes().to_vec())).collect() };
    let line = |key: &str, value: &str| (key.to_owned(), value.as_bytes().to_vec());
    let read = |lines: &[(String, Vec<u8>)]| HideList::from_global_lines(lines).0;
    let with = |mut lines: Vec<_>, more: (String, Vec<u8>)| {
        lines.push(more);
        lines
    };
    let whole = HideList::initial();

    assert_eq!(read(&hide(&INITIAL[..6])).lines(), whole.lines(), "saved by 0.5.87");
    assert_eq!(read(&hide(&[".git", "mine"])).rows.len(), 2 + 8, "one first name is left");
    for kept in [&[".git", ".vscode"][..], &["mine"], &[]] {
        assert_eq!(read(&hide(kept)).lines(), list(kept, &[], &[]).lines(), "{kept:?} is the user's own choice");
    }
    let shown = with(hide(&[".git"]), line("show", ".vscode"));
    assert!(read(&shown).row(&Rule::parse(".vscode").unwrap()).unwrap().shown);

    // Written once, the choice stands, also with a line of a newer version, and through an older program.
    let mut off = whole.clone();
    off.drop_rule(&Rule::parse(".vscode").unwrap());
    let file = off.global_lines(&[line("later", "x")]);
    assert_eq!(read(&file).lines(), off.lines());
    assert!(file.contains(&line("later", "x")) && file.contains(&line("defaults", "2")), "{file:?}");
    let first_only = list(&INITIAL[..6], &[], &[]);
    assert_eq!(read(&first_only.lines_over(&file)).lines(), first_only.lines());
    assert!(first_only.global_lines(&[line("defaults", "3")]).contains(&line("defaults", "3")), "a newer version's");
}

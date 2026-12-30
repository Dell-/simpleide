//! The manifest's `keeps` and `helper` keys: what is read, what is written and which names are refused.

use update::{Helper, Manifest, ManifestError, Version, helper_version_line, is_helper_name};

const PUBLISHED: &str = "format = 1\nversion = 0.9.0\nbinary = simple-ide-0.9.0\nsize = 5\n";

/// Bug: an old build's manifest becomes unreadable.
#[test]
fn a_manifest_without_keeps_and_helpers_reads_with_both_lists_empty() {
    let manifest = Manifest::parse(PUBLISHED).unwrap();
    assert_eq!((manifest.keeps, manifest.helpers), (vec![], vec![]));
}

/// Bug: a written manifest loses its helper, so the installed build no longer names what it needs.
#[test]
fn keeps_and_helpers_are_read_and_written_back() {
    let text = format!(
        "{PUBLISHED}keeps = terminal 1\nkeeps = terminal-host 1\nhelper = simple-ide-terminal-host 42\n\
         helper = simple-ide-second 7\nnote = New\n"
    );
    let manifest = Manifest::parse(&text).unwrap();
    assert_eq!(manifest.keeps, [("terminal".to_string(), 1), ("terminal-host".to_string(), 1)]);
    let helpers = [
        Helper { name: "simple-ide-terminal-host".into(), size: 42 },
        Helper { name: "simple-ide-second".into(), size: 7 },
    ];
    assert_eq!(manifest.helpers, helpers);

    let written = manifest.write();
    let at = |line: &str| written.find(&format!("\n{line}\n")).unwrap_or_else(|| panic!("no `{line}` in {written}"));
    for line in [
        "keeps = terminal 1",
        "keeps = terminal-host 1",
        "helper = simple-ide-terminal-host 42",
        "helper = simple-ide-second 7",
    ] {
        assert!(at("size = 5") < at(line) && at(line) < at("note = New"), "`{line}` out of place in {written}");
    }
    assert_eq!(Manifest::parse(&written), Ok(manifest));
}

/// Bug: a name from a release that is an option of `tar`, a path out of the folder, or one of the install's own files.
#[test]
fn a_helper_name_that_does_not_fit_the_pattern_is_refused() {
    let too_long = format!("simple-ide-{}", "a".repeat(54));
    let names = [
        "../x",
        "--to-command=sh",
        "-x",
        "simple-ide",
        "manifest",
        "manifest.previous",
        "simple-ide.previous",
        "updates",
        "simple-ide-0.6.0",
        "simple-ide-",
        "simple-ide-Host",
        "simple-ide-a2",
        "simple-ide-a--b",
        "simple-ide-a-",
        "simple-ide-a/b",
        "simple-ide-a b",
        &too_long,
    ];
    for name in names {
        let text = format!("{PUBLISHED}helper = {name} 3\n");
        assert_eq!(Manifest::parse(&text), Err(ManifestError::Invalid("helper")), "{name}");
        assert!(!is_helper_name(name), "{name}");
    }
}

/// Bug: a check so strict that a good build, or the longest and the fullest the rule allows, is refused.
#[test]
fn a_helper_name_that_fits_is_taken_up_to_the_limits() {
    let longest = format!("simple-ide-{}", "a".repeat(53));
    for name in ["simple-ide-terminal-host", "simple-ide-x", &longest] {
        assert!(is_helper_name(name), "{name}");
    }
    let eight: String = "abcdefgh".chars().map(|letter| format!("helper = simple-ide-{letter} 3\n")).collect();
    let manifest = Manifest::parse(&format!("{PUBLISHED}{eight}")).unwrap();
    assert_eq!(manifest.helpers.len(), 8);
}

/// Bug: one file installed twice over itself, an unbounded list, or a size that is read as nothing.
#[test]
fn a_repeated_a_ninth_and_a_sizeless_helper_and_a_broken_keeps_line_are_refused() {
    let nine: String = "abcdefghi".chars().map(|letter| format!("helper = simple-ide-{letter} 3\n")).collect();
    let cases = [
        ("helper = simple-ide-a 3\nhelper = simple-ide-a 4\n", "helper"),
        (nine.as_str(), "helper"),
        ("helper = simple-ide-a big\n", "helper"),
        ("helper = simple-ide-a\n", "helper"),
        ("keeps = terminal x\n", "keeps"),
        ("keeps = terminal\n", "keeps"),
        ("keeps = Terminal 1\n", "keeps"),
    ];
    for (lines, key) in cases {
        let text = format!("{PUBLISHED}{lines}");
        assert_eq!(Manifest::parse(&text), Err(ManifestError::Invalid(key)), "{lines}");
    }
}

/// Bug: the line the install expects differs from the one the helper and the scripts use. The literal mirrors the
/// scripts' check (tools/install/linux.sh).
#[test]
fn the_line_a_helper_prints_is_its_name_and_the_version() {
    let version = Version::parse("0.3.1").unwrap();
    assert_eq!(helper_version_line("simple-ide-terminal-host", &version), "simple-ide-terminal-host 0.3.1");
}

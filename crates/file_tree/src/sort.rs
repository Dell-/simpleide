//! The tree order: folders first, case ignored, digit runs by value.

use std::cmp::Ordering;
use std::iter::Peekable;
use std::str::Chars;

use crate::Entry;

pub fn sort_entries(entries: &mut [Entry]) {
    entries.sort_by(|a, b| {
        b.kind
            .is_folder()
            .cmp(&a.kind.is_folder())
            .then_with(|| natural_cmp(&a.name, &b.name))
            .then_with(|| a.name.cmp(&b.name))
    });
}

/// Case ignored, runs of digits compared by value ("file2" before "file10").
fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let (x, y) = (digit_run(&mut a), digit_run(&mut b));
                let (x, y) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
                match x.len().cmp(&y.len()).then_with(|| x.cmp(y)) {
                    Ordering::Equal => {}
                    other => return other,
                }
            }
            (Some(x), Some(y)) => {
                a.next();
                b.next();
                match x.to_lowercase().cmp(y.to_lowercase()) {
                    Ordering::Equal => {}
                    other => return other,
                }
            }
        }
    }
}

fn digit_run(chars: &mut Peekable<Chars>) -> String {
    let mut run = String::new();
    while let Some(c) = chars.next_if(char::is_ascii_digit) {
        run.push(c);
    }
    run
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EntryKind::*;

    fn entry(name: &str, kind: crate::EntryKind) -> Entry {
        Entry { name: name.into(), kind, target: None, system_hidden: false }
    }

    fn names(entries: &[Entry]) -> Vec<&str> {
        entries.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn folders_first_case_ignored_numbers_by_value() {
        let mut entries = vec![
            entry("b.txt", File),
            entry("file10", File),
            entry("Zed", Folder),
            entry("file2", File),
            entry("alpha", Folder),
            entry("A.txt", File),
        ];
        sort_entries(&mut entries);
        assert_eq!(names(&entries), ["alpha", "Zed", "A.txt", "b.txt", "file2", "file10"]);
    }

    #[test]
    fn leading_zeros_do_not_change_the_value_and_only_break_a_tie() {
        let mut entries =
            vec![entry("file10", File), entry("file2", File), entry("file02", File), entry("file1", File)];
        sort_entries(&mut entries);
        assert_eq!(names(&entries), ["file1", "file02", "file2", "file10"]);
    }

    #[test]
    fn links_to_folders_sort_with_folders_broken_links_with_files() {
        let mut entries = vec![
            entry("a-broken", BrokenLink),
            entry("b-file", File),
            entry("z-link", LinkToFolder),
            entry("y-dir", Folder),
            entry("c-link", LinkToFile),
        ];
        sort_entries(&mut entries);
        assert_eq!(names(&entries), ["y-dir", "z-link", "a-broken", "b-file", "c-link"]);
    }

    #[test]
    fn names_equal_ignoring_case_keep_a_fixed_order() {
        let mut one = vec![entry("Readme", File), entry("readme", File)];
        let mut two = vec![entry("readme", File), entry("Readme", File)];
        sort_entries(&mut one);
        sort_entries(&mut two);
        assert_eq!(one, two);
    }
}

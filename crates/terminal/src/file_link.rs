//! The name of a file on the screen: a program writes `src/a.rs:12`, and the user opens it with a click.

use std::ops::Range;
use std::path::{Path, PathBuf};

/// How many entries of a folder are asked for a name that is not in the folder itself.
const MOST_ENTRIES: usize = 200;

/// A file as a program wrote it; `resolve` tells whether there is one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileName {
    pub path: String,
    /// Both count from 1.
    pub line: Option<u32>,
    pub column: Option<u32>,
}

/// The questions about names nobody waits for any more, while the disk has not answered: each holds a thread.
#[derive(Debug, Default)]
pub struct Unanswered(Vec<FileName>);

impl Unanswered {
    const MOST: usize = 2;

    /// Whether the disk may be asked for `name`. One that does not answer is asked once, so it leaves room for another.
    pub fn may_ask(&self, name: &FileName) -> bool {
        self.0.len() < Self::MOST && !self.0.contains(name)
    }

    pub fn left(&mut self, name: FileName) {
        self.0.push(name);
    }

    pub fn answered(&mut self, name: &FileName) {
        if let Some(at) = self.0.iter().position(|left| left == name) {
            self.0.remove(at);
        }
    }
}

/// The word around `at` that may be a file's name, without the marks of a sentence around it.
pub(crate) fn word_at(text: &[char], at: usize) -> Option<Range<usize>> {
    let ends = |c: &char| {
        c.is_whitespace() || c.is_control() || matches!(c, '\u{2500}'..='\u{259f}') || "\"'`<>|()[]{},;*=".contains(*c)
    };
    if ends(text.get(at)?) {
        return None;
    }
    let mut start = text[..at].iter().rposition(ends).map_or(0, |before| before + 1);
    let mut end = text[at..].iter().position(ends).map_or(text.len(), |after| at + after);
    while end > start && ".:!?…".contains(text[end - 1]) {
        end -= 1;
    }
    // A mention of a file in a prompt.
    if text[start] == '@' {
        start += 1;
    }
    (start..end).contains(&at).then_some(start..end)
}

/// A name with its place: `a.rs`, `a.rs:12`, `a.rs:12:3`, `a.rs:12-20`, `a.rs#L12`, `a.rs#L12-L20`, `file:///a.rs`.
pub(crate) fn parse(word: &str) -> Option<FileName> {
    let (path, line, column) = place_of(word);
    let path = match path.strip_prefix("file://") {
        // A host may stand before the path; a file of another computer is not found here.
        Some(rest) => decoded(&rest[rest.find('/')?..])?,
        None if path.contains("://") => return None,
        None => path.to_string(),
    };
    let named = path.contains(['/', '\\', '.']) && path.contains(|c: char| c.is_alphanumeric());
    named.then_some(FileName { path, line, column })
}

/// The path, the line and the column of a word. What follows the place is not the name: `grep -n` puts the line of the
/// file right behind it (`a.rs:12:use`).
pub(crate) fn place_of(word: &str) -> (&str, Option<u32>, Option<u32>) {
    if let Some((path, place)) = word.rsplit_once('#')
        && let Some((line, _)) = number(place.strip_prefix('L').unwrap_or(place))
    {
        return (path, Some(line), None);
    }
    for (colon, _) in word.match_indices(':') {
        let Some((line, rest)) = number(&word[colon + 1..]) else { continue };
        let column = rest.strip_prefix(':').and_then(number).map(|(column, _)| column);
        return (&word[..colon], Some(line), column);
    }
    (word, None, None)
}

/// The number `text` starts with, of `12-20` the first, and what follows; only the end or `:` may.
fn number(text: &str) -> Option<(u32, &str)> {
    let digits = |text: &str| text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    let (first, mut rest) = text.split_at(digits(text));
    if let Some(range) = rest.strip_prefix('-') {
        let end = range.trim_start_matches('L');
        rest = &end[digits(end)..];
    }
    let number = first.parse().ok().filter(|number| *number > 0)?;
    (rest.is_empty() || rest.starts_with(':')).then_some((number, rest))
}

/// `%20` and the like in the path of a link.
fn decoded(path: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let [first, after @ ..] = rest {
        rest = after;
        if *first == b'%'
            && let Some(byte) =
                after.get(..2).and_then(|hex| u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok())
        {
            bytes.push(byte);
            rest = &after[2..];
        } else {
            bytes.push(*first);
        }
    }
    let path = String::from_utf8(bytes).ok()?;
    // `file:///C:/a.rs`
    let drive = matches!(path.as_bytes(), [b'/', letter, b':', b'/', ..] if letter.is_ascii_alphabetic());
    Some(if drive { path[1..].to_string() } else { path })
}

impl FileName {
    /// The file: a relative name counts from the first of `folders` that has it, else from the only folder inside one of
    /// them that has it (a program started in a project of the open folder). Blocks on the disk.
    pub fn resolve(&self, folders: &[PathBuf], home: Option<&Path>) -> Option<PathBuf> {
        let found = |path: PathBuf| path.is_file().then_some(path);
        if let (Some(rest), Some(home)) = (self.path.strip_prefix("~/"), home) {
            return found(home.join(rest));
        }
        if Path::new(&self.path).is_absolute() {
            return found(PathBuf::from(&self.path));
        }
        folders.iter().find_map(|folder| found(folder.join(&self.path))).or_else(|| {
            // A bare name would be guessed too often.
            folders.iter().filter(|_| self.path.contains('/')).find_map(|folder| {
                let inside = std::fs::read_dir(folder)
                    .ok()?
                    .take(MOST_ENTRIES)
                    .flatten()
                    .map(|entry| entry.path().join(&self.path));
                let mut files = inside.filter_map(found);
                files.next().filter(|_| files.next().is_none())
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(path: &str, line: Option<u32>, column: Option<u32>) -> Option<FileName> {
        Some(FileName { path: path.into(), line, column })
    }

    // Breaks (bug): each pass of the pointer over a name whose disk does not answer holds one more thread, until no other
    // name can be asked for.
    #[test]
    fn a_name_the_disk_does_not_answer_for_is_asked_once() {
        let file = |path: &str| name(path, None, None).unwrap();
        let mut unanswered = Unanswered::default();
        unanswered.left(file("a"));
        assert!(!unanswered.may_ask(&file("a")));
        assert!(unanswered.may_ask(&file("b")));
        unanswered.left(file("b"));
        assert!(!unanswered.may_ask(&file("c")));
        unanswered.answered(&file("a"));
        assert!(unanswered.may_ask(&file("a")));
        assert!(!unanswered.may_ask(&file("b")));
    }

    // Breaks (bug): the name a program printed is cut wrong, or its line is lost.
    #[test]
    fn a_name_is_found_in_the_text_with_its_place() {
        for (text, wanted) in [
            ("- game/src/Ship.cpp: the pose", name("game/src/Ship.cpp", None, None)),
            ("- game/src/Ship.cpp:1476: the draw", name("game/src/Ship.cpp", Some(1476), None)),
            ("  --> src/Ship.rs:12:5", name("src/Ship.rs", Some(12), Some(5))),
            ("(src/Ship.cpp#L14-L20).", name("src/Ship.cpp", Some(14), None)),
            ("src/Ship.cpp:12:use std::io;", name("src/Ship.cpp", Some(12), None)),
            ("src/Ship.cpp:12:5:use", name("src/Ship.cpp", Some(12), Some(5))),
            ("Ship.md:7:## T", name("Ship.md", Some(7), None)),
            ("Ship.md:7up:", name("Ship.md:7up", None, None)),
            ("see `Ship.cpp:7-9`, then", name("Ship.cpp", Some(7), None)),
            ("│ @src/Ship.cpp │", name("src/Ship.cpp", None, None)),
            ("file:///a%20b/Ship.cpp", name("/a b/Ship.cpp", None, None)),
            ("https://host/Ship.cpp", None),
            ("the Ship sails", None),
        ] {
            let chars: Vec<char> = text.chars().collect();
            let at = chars.windows(4).position(|four| four == ['S', 'h', 'i', 'p']).unwrap();
            let word: String = chars[word_at(&chars, at).unwrap()].iter().collect();
            assert_eq!(parse(&word), wanted, "{text}");
        }
        assert_eq!(word_at(&['a', ' ', 'b'], 1), None);
        assert_eq!(word_at(&['a', '.'], 1), None);
    }

    // Breaks (bug): a name relative to the program's folder is not found, or a wrong file of the same name is taken.
    #[test]
    fn a_relative_name_counts_from_the_folders() {
        let guard = tempfile::tempdir().unwrap();
        let root = guard.path();
        for file in ["one/src/a.rs", "two/src/a.rs", "two/src/b.rs"] {
            std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
            std::fs::write(root.join(file), "").unwrap();
        }
        let resolve = |word: &str, folders: &[PathBuf]| parse(word).unwrap().resolve(folders, Some(root));
        assert_eq!(resolve("src/a.rs", &[root.join("two"), root.into()]), Some(root.join("two/src/a.rs")));
        assert_eq!(resolve("src/b.rs", &[root.into()]), Some(root.join("two/src/b.rs")));
        assert_eq!(resolve("src/a.rs", &[root.into()]), None, "two have it");
        assert_eq!(resolve("~/one/src/a.rs", &[]), Some(root.join("one/src/a.rs")));
        assert_eq!(resolve("two/src", &[root.into()]), None, "a folder");
    }
}

//! One rule as the user writes it: a name, a path from the project's folder or a pattern.

use std::fmt;
use std::path::{Component, Path};

use super::folded;

/// `target` fits what is so named in every folder, `/docs/old` one entry, `*.log` what the pattern fits. `*` stands for
/// any characters but `/`; a `\` before a `*` or a `\` makes it an ordinary sign.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule(Shape);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Shape {
    Name(String),
    /// Without the first `/`.
    Path(String),
    /// The pieces between the stars, two or more.
    NamePattern(Vec<String>),
    PathPattern(Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleFault {
    Empty,
    /// It has `.` or `..` as a part, or an empty part.
    NotInProject,
    /// A line break or another sign that cannot be seen.
    UnseenSign,
}

impl Shape {
    /// Which goes first: a path, a name, a pattern.
    pub(super) fn rank(&self) -> u8 {
        match self {
            Shape::Path(_) => 0,
            Shape::Name(_) => 1,
            Shape::NamePattern(_) | Shape::PathPattern(_) => 2,
        }
    }
}

impl Rule {
    /// What it says in the words of a sentence; `folder` is the open folder's name.
    pub fn meaning(&self, folder: &str) -> String {
        match &self.0 {
            Shape::Name(name) => format!("Every file and folder named {}", seen(name)),
            Shape::Path(path) => format!("Only {} of {folder}", seen(path)),
            Shape::NamePattern(_) => format!("Every file and folder whose name fits {}", self.shown()),
            Shape::PathPattern(_) => format!("What fits {} in {folder}", self.shown()),
        }
    }

    /// A `/` anywhere but at the end makes it a path; one at the end says nothing.
    pub fn parse(text: &str) -> Result<Self, RuleFault> {
        let text = text.trim();
        if text.chars().any(char::is_control) {
            return Err(RuleFault::UnseenSign);
        }
        let text = text.strip_suffix('/').unwrap_or(text);
        let is_path = text.contains('/');
        let text = text.strip_prefix('/').unwrap_or(text);
        if text.is_empty() {
            return Err(RuleFault::Empty);
        }
        if text.split('/').any(|part| matches!(part, "" | "." | "..")) {
            return Err(RuleFault::NotInProject);
        }
        let mut pieces = pieces(text);
        Ok(Self(match (is_path, pieces.len()) {
            (false, 1) => Shape::Name(pieces.remove(0)),
            (true, 1) => Shape::Path(pieces.remove(0)),
            (false, _) => Shape::NamePattern(pieces),
            (true, _) => Shape::PathPattern(pieces),
        }))
    }

    /// The rule for this one entry; none for the open folder itself and for a name that `parse` would not give back.
    pub fn of_path(path: &Path) -> Option<Self> {
        let rule = Self(Shape::Path(slashed(path)?));
        (Self::parse(&rule.to_string()).as_ref() == Ok(&rule)).then_some(rule)
    }

    /// The rule for everything of this name; none for a name that `parse` would not give back.
    pub fn of_name(name: &str) -> Option<Self> {
        let rule = Self(Shape::Name(name.to_owned()));
        (Self::parse(&rule.to_string()).as_ref() == Ok(&rule)).then_some(rule)
    }

    /// The one entry it is about, from the project's folder; none for a name, a pattern, and a path that leaves the folder:
    /// on Windows `C:\x` and `\\server\share` are other places, and looking there would call a server that a project names.
    pub fn path(&self) -> Option<&Path> {
        let Shape::Path(path) = &self.0 else { return None };
        let path = Path::new(path);
        path.components().all(|part| matches!(part, Component::Normal(_))).then_some(path)
    }

    /// The rule once `from` is `to`: a path that is `from` or lies below it goes along. None when it stays as it is, a name
    /// always does, and when the new path cannot be written as a rule.
    pub(super) fn renamed(&self, from: &str, to: &str) -> Option<Self> {
        let shape = match &self.0 {
            Shape::Path(path) => Shape::Path(moved(path, from, to)?),
            // Whole folders in front of the first star.
            Shape::PathPattern(pieces) => {
                let (folders, rest) = pieces[0].rsplit_once('/')?;
                let first = format!("{}/{rest}", moved(folders, from, to)?);
                Shape::PathPattern([&[first], &pieces[1..]].concat())
            }
            Shape::Name(_) | Shape::NamePattern(_) => return None,
        };
        let rule = Self(shape);
        (Self::parse(&rule.to_string()).as_ref() == Ok(&rule)).then_some(rule)
    }

    /// As it is shown: a sign that cannot be seen, or that turns the text, is written out.
    pub fn shown(&self) -> String {
        seen(&self.to_string())
    }

    /// The last name it fits; none for a pattern.
    pub fn name(&self) -> Option<&str> {
        match &self.0 {
            Shape::Name(name) => Some(name),
            Shape::Path(path) => path.rsplit('/').next(),
            Shape::NamePattern(_) | Shape::PathPattern(_) => None,
        }
    }

    /// Whether both fit the same entries on this system.
    pub fn same(&self, other: &Self) -> bool {
        self.folded() == other.folded()
    }

    pub(super) fn folded(&self) -> Shape {
        let all = |pieces: &[String]| pieces.iter().map(|piece| folded(piece)).collect();
        match &self.0 {
            Shape::Name(name) => Shape::Name(folded(name)),
            Shape::Path(path) => Shape::Path(folded(path)),
            Shape::NamePattern(pieces) => Shape::NamePattern(all(pieces)),
            Shape::PathPattern(pieces) => Shape::PathPattern(all(pieces)),
        }
    }
}

impl fmt::Display for Rule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let written = |piece: &String| piece.replace('\\', r"\\").replace('*', r"\*");
        let all = |pieces: &[String]| pieces.iter().map(written).collect::<Vec<_>>().join("*");
        match &self.0 {
            Shape::Name(name) => f.write_str(&written(name)),
            Shape::Path(path) => write!(f, "/{}", written(path)),
            Shape::NamePattern(pieces) => f.write_str(&all(pieces)),
            Shape::PathPattern(pieces) => write!(f, "/{}", all(pieces)),
        }
    }
}

fn seen(text: &str) -> String {
    let is_unseen = |sign: char| {
        (sign.is_whitespace() && sign != ' ')
            || sign.is_control()
            || matches!(sign, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
                | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
                | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}'
                | '\u{e0000}'..='\u{e0fff}')
    };
    let mut seen = String::with_capacity(text.len());
    for sign in text.chars() {
        if is_unseen(sign) { seen.extend(sign.escape_unicode()) } else { seen.push(sign) }
    }
    seen
}

/// The text between the stars; stars side by side are one.
fn pieces(text: &str) -> Vec<String> {
    let mut pieces = vec![String::new()];
    let mut signs = text.chars().peekable();
    let mut after_star = false;
    while let Some(sign) = signs.next() {
        let star = sign == '*';
        if star && !after_star {
            pieces.push(String::new());
        } else if !star {
            let plain = if sign == '\\' { signs.next_if(|next| matches!(next, '*' | '\\')) } else { None };
            pieces.last_mut().expect("never empty").push(plain.unwrap_or(sign));
        }
        after_star = star;
    }
    pieces
}

fn moved(path: &str, from: &str, to: &str) -> Option<String> {
    let mut parts = path.split('/');
    let below = from.split('/').all(|part| parts.next().is_some_and(|own| folded(own) == folded(part)));
    below.then(|| std::iter::once(to).chain(parts).collect::<Vec<_>>().join("/"))
}

/// The path with `/` between its parts on every system; none for the open folder itself and for a name that is no text.
pub(super) fn slashed(path: &Path) -> Option<String> {
    let parts: Option<Vec<&str>> =
        path.components().map(|part| if let Component::Normal(name) = part { name.to_str() } else { None }).collect();
    parts.filter(|parts| !parts.is_empty()).map(|parts| parts.join("/"))
}

/// Whether a pattern fits; all three are folded.
pub(super) fn matches(pattern: &Shape, path: &str, name: &str) -> bool {
    match pattern {
        Shape::Name(own) => own == name,
        Shape::Path(own) => own == path,
        Shape::NamePattern(pieces) => fits(pieces, name),
        Shape::PathPattern(pieces) => {
            // A star never takes a `/`, so the parts can be compared one by one.
            // Counted first: this runs for each entry of the tree, and a list may hold a thousand long patterns.
            let slashes = |text: &str| text.matches('/').count();
            pieces.iter().map(|piece| slashes(piece)).sum::<usize>() == slashes(path)
                && by_part(pieces).iter().zip(path.split('/')).all(|(own, part)| fits(own, part))
        }
    }
}

fn by_part(pieces: &[String]) -> Vec<Vec<String>> {
    let mut parts: Vec<Vec<String>> = vec![Vec::new()];
    for piece in pieces {
        for (at, text) in piece.split('/').enumerate() {
            if at > 0 {
                parts.push(Vec::new());
            }
            parts.last_mut().expect("never empty").push(text.to_owned());
        }
    }
    parts
}

/// The first piece at the start, the last at the end, the others in order between them: each at the first place it fits.
fn fits(pieces: &[String], text: &str) -> bool {
    let [first, between @ .., last] = pieces else {
        return pieces.first().is_some_and(|only| only == text);
    };
    let Some(mut rest) = text.strip_prefix(first.as_str()).and_then(|rest| rest.strip_suffix(last.as_str())) else {
        return false;
    };
    between.iter().all(|piece| {
        let found = rest.find(piece.as_str());
        rest = found.map_or(rest, |at| &rest[at + piece.len()..]);
        found.is_some()
    })
}

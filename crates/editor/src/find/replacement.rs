//! What a replacement puts in the place of a match. The expansion is ours:
//! `regex`'s own reads `$1a` as a group named `1a` and puts in nothing.

use std::borrow::Cow;
use std::ops::Range;

use regex::{Captures, Regex};

use super::{Matcher, OVERLAP, PIECE, char_before};

impl Matcher {
    /// Whether `replacement` reads groups, so that the line of the match is wanted to put it in.
    pub fn expands(&self, replacement: &str) -> bool {
        self.regex.is_some() && self.expression && replacement.contains('$')
    }

    /// The text that goes in the place of `found`, a match of `line`; the line may carry its line end. With the
    /// expression toggle on, `$0` to `$99`, `$&` and `$$` are read.
    pub fn replacement<'a>(&self, line: &str, found: Range<usize>, replacement: &'a str) -> Cow<'a, str> {
        let Some(regex) = self.regex.as_deref().filter(|_| self.expands(replacement)) else {
            return Cow::Borrowed(replacement);
        };
        let line = line.strip_suffix('\n').map_or(line, |line| line.strip_suffix('\r').unwrap_or(line));
        match captures(regex, line, &found) {
            // A cut match is shorter than what the engine saw: its groups end where it does.
            Some((captures, head)) => Cow::Owned(expand(&captures, found.end - head, replacement)),
            None => Cow::Borrowed(replacement),
        }
    }
}

/// The groups of the match at `found`, and where in `line` the engine's text started, which the offsets of the groups
/// count from.
fn captures<'t>(regex: &Regex, line: &'t str, found: &Range<usize>) -> Option<(Captures<'t>, usize)> {
    let head = char_before(line, found.start);
    let seen_to = |end: usize| regex.captures_at(&line[head..end], found.start - head);
    if line.len() <= PIECE {
        return seen_to(line.len()).map(|captures| (captures, head));
    }
    // A longer line was searched in pieces. More of it than the match gives the same match, unless it was cut at a
    // piece's end: then the engine saw one character past it.
    let same = |captures: &Captures| captures.get(0).is_some_and(|whole| head + whole.end() == found.end);
    let one_more = found.end + line[found.end..].chars().next().map_or(0, char::len_utf8);
    let captures = seen_to(line.floor_char_boundary(found.end + OVERLAP)).filter(same).or_else(|| seen_to(one_more));
    captures.map(|captures| (captures, head))
}

/// `replacement` with what `captures` found, of it no more than ends at `end`.
fn expand(captures: &Captures, end: usize, replacement: &str) -> String {
    let group = |number: usize| {
        captures.get(number).map_or("", |group| &group.as_str()[..group.len().min(end.saturating_sub(group.start()))])
    };
    let mut new = String::new();
    let mut rest = replacement;
    while let Some(dollar) = rest.find('$') {
        new.push_str(&rest[..dollar]);
        rest = &rest[dollar + 1..];
        let (put, taken) = match rest.as_bytes().first() {
            Some(b'$') => ("$", 1),
            Some(b'&') => (group(0), 1),
            _ => named(rest, captures.len()).map_or(("$", 0), |(number, digits)| (group(number), digits)),
        };
        new.push_str(put);
        rest = &rest[taken..];
    }
    new.push_str(rest);
    new
}

/// The group named by the digits at the start of `text`, of an expression with `groups` of them, the whole match
/// counted, and how many digits name it: two when the expression has that group.
fn named(text: &str, groups: usize) -> Option<(usize, usize)> {
    let digit = |at: usize| text.as_bytes().get(at).filter(|byte| byte.is_ascii_digit()).map(|byte| usize::from(byte - b'0'));
    let first = digit(0)?;
    let both = digit(1).filter(|_| first > 0).map(|second| 10 * first + second);
    match both.filter(|&number| number < groups) {
        Some(number) => Some((number, 2)),
        None => (first < groups).then_some((first, 1)),
    }
}

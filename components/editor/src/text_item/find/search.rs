//! What a search and a Replace All do off the UI thread.

use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};

use editor::find::{Matcher, Query, QueryError, Start};
use gpui_kit::component::input::Rope;

pub(super) struct Answer {
    pub(super) cut: bool,
    pub(super) matcher: Matcher,
}

/// In the order of the text.
pub(super) type Places = Vec<Range<u32>>;
pub(super) type Found = Result<(Places, Answer), QueryError>;

/// Every match of the query in `text`, and whether one was cut; `None` when cancelled.
pub(super) fn search(
    query: &Query,
    text: &Rope,
    cancel: &AtomicBool,
) -> Option<Found> {
    let matcher = match Matcher::new(query) {
        Ok(matcher) => matcher,
        Err(error) => return Some(Err(error)),
    };
    let mut search = matcher.search(Start::Line);
    let mut matches = Vec::new();
    let mut found = |found: Range<usize>| matches.push(found.start as u32..found.end as u32);
    let go_on = || !cancel.load(Ordering::Relaxed);
    for chunk in text.chunks() {
        if !search.feed(chunk, &mut found, go_on) {
            return None;
        }
    }
    if !search.end(&mut found, go_on) {
        return None;
    }
    Some(Ok((matches, Answer { cut: search.cut(), matcher })))
}

/// `shown` with `replacement`, as `matcher` reads it for each match, in the places of the matches.
pub(super) fn replaced(shown: &str, matches: &[Range<u32>], matcher: &Matcher, replacement: &str) -> String {
    let mut new = String::with_capacity(shown.len());
    let mut at = 0;
    // The line of the match, found once for all its matches.
    let mut line = 0..0;
    for found in matches {
        let (start, end) = (found.start as usize, found.end as usize);
        if start >= line.end {
            let from = shown[..start].rfind('\n').map_or(0, |newline| newline + 1);
            let to = shown[start..].find('\n').map_or(shown.len(), |newline| start + newline + 1);
            line = from..to;
        }
        new.push_str(&shown[at..start]);
        new.push_str(&matcher.replacement(&shown[line.clone()], start - line.start..end - line.start, replacement));
        at = end;
    }
    new.push_str(&shown[at..]);
    new
}

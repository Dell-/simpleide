//! Which language a file gets: the same answer at every launch.

use super::{FileTypes, Language};

/// One language that may colour a file.
#[derive(Clone, Copy, Debug)]
pub struct Candidate {
    pub files: FileTypes,
    /// True for a highlighter a component contributes, false for the built-in list.
    pub contributed: bool,
}

/// The index in `candidates` of the language for `file_name` (the last path component), or `None`. Among the
/// candidates whose file types match: an exact name beats an extension, a longer extension a shorter one; then a
/// contributed candidate beats the built-in; between equals the earlier in `candidates` wins: a point gives its
/// contributions in component id order. Extensions match without regard to case, names exactly.
pub fn pick(file_name: &str, candidates: &[Candidate]) -> Option<usize> {
    let lowered = file_name.to_lowercase();
    candidates
        .iter()
        .enumerate()
        .filter_map(|(index, candidate)| Some((specificity(file_name, &lowered, candidate)?, index)))
        .max_by(|(a, i), (b, j)| a.cmp(b).then(j.cmp(i)))
        .map(|(_, index)| index)
}

/// The index in `languages` of the language that the info string of a Markdown fence names: its name (`rust`), one of
/// its extensions (`rs`) or its file name (`dockerfile`), or a usual other name; case does not count.
pub fn of_fence(info: &str, languages: &[Language]) -> Option<usize> {
    let word = info.split(|c: char| c.is_whitespace() || matches!(c, ',' | '{')).next()?.to_lowercase();
    let word = match word.as_str() {
        "shell-session" | "console" | "terminal" => "shell",
        "golang" => "go",
        "jsonc" | "json5" => "json",
        "node" => "javascript",
        "docker" => "dockerfile",
        "make" => "makefile",
        "python3" => "python",
        "h++" => "c++",
        other => other,
    };
    let is = |name: &&str| name.eq_ignore_ascii_case(word);
    languages
        .iter()
        .position(|l| is(&l.name) || l.files.extensions.iter().any(&is) || l.files.names.iter().any(&is))
}

/// How well a candidate fits: an exact name (2) beats any extension (1), then the longer extension, then a contributed
/// candidate.
type Specificity = (u8, usize, bool);

fn specificity(file_name: &str, lowered: &str, candidate: &Candidate) -> Option<Specificity> {
    let (kind, length) = if candidate.files.names.contains(&file_name) {
        (2, file_name.len())
    } else {
        let longest = candidate
            .files
            .extensions
            .iter()
            .filter(|extension| {
                let tail = format!(".{}", extension.to_lowercase());
                lowered.len() > tail.len() && lowered.ends_with(&tail)
            })
            .map(|extension| extension.len())
            .max()?;
        (1, longest)
    };
    Some((kind, length, candidate.contributed))
}

#[cfg(test)]
#[path = "pick_tests.rs"]
mod pick_tests;

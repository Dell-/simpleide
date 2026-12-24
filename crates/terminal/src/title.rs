//! What a program calls its window, which it writes to the terminal.

/// What Claude Code puts before the name of its session: idle, then at work, now and in earlier versions.
const MARKS: [char; 7] = ['✳', '◐', '◑', '◒', '◓', '⠂', '⠐'];
/// What it says while the session has no name.
const UNNAMED: &str = "Claude Code";
const LONGEST: usize = 200;

/// The name of the Claude Code session that wrote `title`; none for another program's title, such as a shell's
/// "user@host: folder", and none for the empty one Claude Code leaves at its end.
pub fn session_name(title: &str) -> Option<String> {
    let (mark, name) = title.split_once(' ')?;
    let mut mark = mark.chars();
    if !mark.next().is_some_and(|mark| MARKS.contains(&mark)) || mark.next().is_some() {
        return None;
    }
    let name: String = name.chars().filter(|c| !c.is_control()).take(LONGEST).collect();
    let name = name.trim();
    (!name.is_empty() && name != UNNAMED).then(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::session_name;

    // Breaks (bug): a tab takes a shell's title for a session, shows the mark, or is called "Claude Code".
    #[test]
    fn only_a_named_session_of_claude_code_gives_a_name() {
        for title in ["✳ release work", "◐ release work", "◑  release work "] {
            assert_eq!(session_name(title).as_deref(), Some("release work"), "{title:?}");
        }
        for title in ["", "✳", "✳ ", "✳ Claude Code", "Claude Code", "user@host: ~/p", "~ release work", "✳✳ a"]
        {
            assert_eq!(session_name(title), None, "{title:?}");
        }
    }
}

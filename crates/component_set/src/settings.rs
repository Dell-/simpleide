//! The settings file: `format = 1`, one `<id> = off` line per part the user switched off, `#` comments; lines it does
//! not understand and ids the build does not include are kept verbatim and in place.

use crate::Choices;

/// What was read from the file: the choices, and the lines to write back around them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    choices: Choices,
    lines: Vec<String>,
}

impl Settings {
    pub fn choices(&self) -> &Choices {
        &self.choices
    }

    /// The same file contents with other choices.
    pub fn with_choices(mut self, choices: Choices) -> Settings {
        self.choices = choices;
        self
    }
}

/// What one line of the file says; anything else is kept as it is.
enum Line<'a> {
    Format(&'a str),
    Off(&'a str),
    Other,
}

fn parse_line(line: &str) -> Line<'_> {
    let Some((key, value)) = line.split_once('=') else {
        return Line::Other;
    };
    let (key, value) = (key.trim(), value.trim());
    if key.starts_with('#') || key.is_empty() {
        return Line::Other;
    }
    match (key, value) {
        ("format", version) => Line::Format(version),
        (id, "off") => Line::Off(id),
        _ => Line::Other,
    }
}

/// The settings a file's bytes hold; no bytes are every part on. The error says why, without the file's name.
pub fn parse(bytes: &[u8]) -> Result<Settings, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "not UTF-8 text".to_string())?;
    let mut choices = Choices::all_on();
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    for line in &lines {
        match parse_line(line) {
            Line::Format("1") | Line::Other => {}
            // Fixed words: the value is the file's own text, and the reason is shown to the user.
            Line::Format(other) => {
                let reason = match other.parse::<u64>() {
                    Ok(0) => "format is below 1",
                    Ok(2..) => "made by a newer version",
                    _ => "format is not a number",
                };
                return Err(reason.to_string());
            }
            Line::Off(id) => choices.set_off(id),
        }
    }
    Ok(Settings { choices, lines })
}

impl Settings {
    /// The file's text. Off lines of ids that are still off stay where they are, lines of ids switched on are dropped,
    /// new off ids are appended, other lines are kept.
    pub fn render(&self) -> String {
        let mut out: Vec<String> = Vec::new();
        if !self.lines.iter().any(|l| matches!(parse_line(l), Line::Format(_))) {
            out.push("format = 1".to_string());
        }
        let mut written: Vec<&str> = Vec::new();
        for line in &self.lines {
            match parse_line(line) {
                Line::Off(id) if !self.choices.is_off(id) => {}
                Line::Off(id) => {
                    written.push(id);
                    out.push(line.clone());
                }
                _ => out.push(line.clone()),
            }
        }
        for id in self.choices.off_ids().iter().filter(|id| !written.contains(&id.as_str())) {
            out.push(format!("{id} = off"));
        }
        let mut text = out.join("\n");
        text.push('\n');
        text
    }
}

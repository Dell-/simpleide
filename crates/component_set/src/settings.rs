//! The settings file: `format = 1`, one `<id> = off` line per part the user switched off, `#` comments; lines it does
//! not understand and ids the build does not include are kept verbatim and in place.

use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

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

    /// The same file contents with other choices; the next `save` writes them.
    pub fn with_choices(mut self, choices: Choices) -> Settings {
        self.choices = choices;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsError {
    /// The file cannot be read as settings (not UTF-8, a `format` other than 1). The path is named.
    Unreadable(String),
    /// The file could not be written; the old file is as it was.
    Write(String),
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SettingsError::Unreadable(m) | SettingsError::Write(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for SettingsError {}

/// What one line of the file says; anything else is kept as it is.
enum Line<'a> {
    Format(&'a str),
    Off(&'a str),
    Other,
}

fn parse(line: &str) -> Line<'_> {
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

/// Reads the file. A missing file is `Ok(Settings::default())` (every part on) and creates nothing.
pub fn load(path: &Path) -> Result<Settings, SettingsError> {
    let text = match fs::read(path) {
        Ok(bytes) => String::from_utf8(bytes)
            .map_err(|_| SettingsError::Unreadable(format!("{}: not UTF-8 text", path.display())))?,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Settings::default()),
        Err(e) => return Err(SettingsError::Unreadable(format!("{}: {e}", path.display()))),
    };
    let mut choices = Choices::all_on();
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    for line in &lines {
        match parse(line) {
            Line::Format("1") | Line::Other => {}
            Line::Format(other) => {
                return Err(SettingsError::Unreadable(format!("{}: format {other} is not understood", path.display())));
            }
            Line::Off(id) => choices.set_off(id),
        }
    }
    Ok(Settings { choices, lines })
}

/// Writes the file as a whole through a temporary file in the same folder and a rename. Off lines of ids that are
/// still off stay where they are, lines of ids switched on are dropped, new off ids are appended, other lines are kept.
pub fn save(path: &Path, settings: &Settings) -> Result<(), SettingsError> {
    let write_error = |e: std::io::Error| SettingsError::Write(format!("{}: {e}", path.display()));
    let mut out: Vec<String> = Vec::new();
    if !settings.lines.iter().any(|l| matches!(parse(l), Line::Format(_))) {
        out.push("format = 1".to_string());
    }
    let mut written: Vec<&str> = Vec::new();
    for line in &settings.lines {
        match parse(line) {
            Line::Off(id) if !settings.choices.is_off(id) => {}
            Line::Off(id) => {
                written.push(id);
                out.push(line.clone());
            }
            _ => out.push(line.clone()),
        }
    }
    for id in settings.choices.off_ids().iter().filter(|id| !written.contains(&id.as_str())) {
        out.push(format!("{id} = off"));
    }
    let mut text = out.join("\n");
    text.push('\n');

    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(write_error)?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = Path::new(&temporary);
    let result = fs::write(temporary, text).and_then(|()| fs::rename(temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result.map_err(write_error)
}

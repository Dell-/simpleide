use std::fs;
use std::io;
use std::path::Path;

use crate::manifest::{last, pairs};

/// What the new window needs from the old one: its size and whether it was maximised.
#[derive(Clone, Debug, PartialEq)]
pub struct RestartRequest {
    pub size: Option<(f32, f32)>,
    pub maximized: bool,
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("restart file: {what}"))
}

impl RestartRequest {
    pub fn write(&self, path: &Path) -> io::Result<()> {
        let mut text = String::from("format = 1\n");
        if let Some((width, height)) = self.size {
            text.push_str(&format!("width = {width}\nheight = {height}\n"));
        }
        text.push_str(&format!("maximized = {}\n", self.maximized));
        fs::write(path, text)
    }

    pub fn read(path: &Path) -> io::Result<RestartRequest> {
        let text = fs::read_to_string(path)?;
        let pairs = pairs(&text).map_err(|line| invalid(&format!("line {line}")))?;
        let value = |key: &str| last(&pairs, key);
        let number = |key: &str| value(key).map(|v| v.parse::<f32>().map_err(|_| invalid(key))).transpose();

        if value("format") != Some("1") {
            return Err(invalid("format"));
        }
        let size = number("width")?.zip(number("height")?);
        let maximized = value("maximized").map(|v| v.parse().map_err(|_| invalid("maximized"))).transpose()?;
        Ok(RestartRequest { size, maximized: maximized.unwrap_or(false) })
    }
}

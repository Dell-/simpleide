use std::fmt;

/// `major.minor.patch`, ordered field by field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let mut numbers = text.split('.').map(number);
        let version = Version { major: numbers.next()??, minor: numbers.next()??, patch: numbers.next()?? };
        numbers.next().is_none().then_some(version)
    }
}

/// Digits only: `str::parse` would also take a sign.
fn number(part: &str) -> Option<u32> {
    if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    part.parse().ok()
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

const PREFIX: &str = "simple-ide ";

/// What `simple-ide --version` prints.
pub fn version_line(version: &Version) -> String {
    format!("{PREFIX}{version}")
}

pub fn parse_version_line(line: &str) -> Option<Version> {
    Version::parse(line.trim_end().strip_prefix(PREFIX)?)
}

use crate::{Version, version_line};

const MAX_HELPERS: usize = 8;
const MAX_HELPER_NAME: usize = 64;
pub(crate) const PROGRAM: &str = "simple-ide";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub version: Version,
    pub commit: Option<String>,
    pub published: Option<String>,
    pub binary: String,
    pub size: u64,
    /// What the build's components keep alive across an update: a component id and its version.
    pub keeps: Vec<(String, u32)>,
    /// The executables beside the program that the build is complete only with.
    pub helpers: Vec<Helper>,
    pub notes: Vec<String>,
}

/// A helper of a build: its name in the install folder and its size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Helper {
    pub name: String,
    pub size: u64,
}

/// Whether `name` fits the one pattern of a helper's name, `^simple-ide-[a-z]+(-[a-z]+)*$` (tools/install repeats
/// it): no option of a program, no path, no versioned build, none of the install's own files.
pub fn is_helper_name(name: &str) -> bool {
    let word = |word: &str| !word.is_empty() && word.bytes().all(|byte| byte.is_ascii_lowercase());
    name.len() <= MAX_HELPER_NAME && name.strip_prefix("simple-ide-").is_some_and(|words| words.split('-').all(word))
}

pub fn helper_version_line(name: &str, version: &Version) -> String {
    format!("{name} {version}")
}

/// The name in `updates/` of the file a build installs as `name`.
pub(crate) fn published_name(name: &str, version: &Version) -> String {
    format!("{name}-{version}")
}

/// The version of the build that a file in `updates/` belongs to: its program, a helper or a manifest of either name.
pub(crate) fn published_version(file_name: &str) -> Option<Version> {
    let (_, version) = file_name.strip_suffix(".manifest").unwrap_or(file_name).rsplit_once('-')?;
    Version::parse(version).or_else(|| Version::parse(version.strip_suffix(".2")?))
}

/// A file a build installs, the program or a helper, with what tells it from another build's.
pub(crate) struct Executable<'a> {
    pub name: &'a str,
    pub size: u64,
    pub version_line: String,
}

fn parse_helpers(pairs: &[(&str, &str)]) -> Option<Vec<Helper>> {
    let mut helpers: Vec<Helper> = Vec::new();
    for (_, value) in pairs.iter().filter(|(key, _)| *key == "helper") {
        let (name, size) = value.split_once(' ')?;
        if !is_helper_name(name) || helpers.iter().any(|helper| helper.name == name) || helpers.len() == MAX_HELPERS {
            return None;
        }
        helpers.push(Helper { name: name.into(), size: size.parse().ok()? });
    }
    Some(helpers)
}

fn parse_keeps(pairs: &[(&str, &str)]) -> Option<Vec<(String, u32)>> {
    let id_byte = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
    let kept = pairs.iter().filter(|(key, _)| *key == "keeps").map(|(_, value)| {
        let (id, version) = value.split_once(' ')?;
        (!id.is_empty() && id.bytes().all(id_byte)).then_some(())?;
        Some((id.to_string(), version.parse().ok()?))
    });
    kept.collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManifestError {
    /// A line (1-based) that is neither blank, a comment nor `key = value`.
    Syntax(usize),
    UnsupportedFormat(String),
    Missing(&'static str),
    Invalid(&'static str),
}

/// The `key = value` pairs of a format-1 file, in order; blank lines and `#` comments skipped.
/// An error is the 1-based number of a line without `=`.
pub(crate) fn pairs(text: &str) -> Result<Vec<(&str, &str)>, usize> {
    let mut found = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line.split_once('=').ok_or(index + 1)?;
        found.push((key.trim(), value.trim()));
    }
    Ok(found)
}

/// The value of the last pair with this key (a later line overrides an earlier one).
pub(crate) fn last<'a>(pairs: &[(&'a str, &'a str)], key: &str) -> Option<&'a str> {
    pairs.iter().rev().find(|(k, _)| *k == key).map(|(_, value)| *value)
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Manifest, ManifestError> {
        let pairs = pairs(text).map_err(ManifestError::Syntax)?;
        let last = |key: &str| last(&pairs, key);
        let required = |key: &'static str| last(key).ok_or(ManifestError::Missing(key));

        let format = required("format")?;
        if format != "1" {
            return Err(ManifestError::UnsupportedFormat(format.into()));
        }
        Ok(Manifest {
            version: Version::parse(required("version")?).ok_or(ManifestError::Invalid("version"))?,
            commit: last("commit").map(String::from),
            published: last("published").map(String::from),
            binary: required("binary")?.into(),
            size: required("size")?.parse().map_err(|_| ManifestError::Invalid("size"))?,
            keeps: parse_keeps(&pairs).ok_or(ManifestError::Invalid("keeps"))?,
            helpers: parse_helpers(&pairs).ok_or(ManifestError::Invalid("helper"))?,
            notes: pairs.iter().filter(|(k, _)| *k == "note").map(|(_, note)| note.to_string()).collect(),
        })
    }

    pub fn write(&self) -> String {
        let mut text = format!("# simple-ide build manifest\nformat = 1\nversion = {}\n", self.version);
        if let Some(commit) = &self.commit {
            text.push_str(&format!("commit = {commit}\n"));
        }
        if let Some(published) = &self.published {
            text.push_str(&format!("published = {published}\n"));
        }
        text.push_str(&format!("binary = {}\nsize = {}\n", self.binary, self.size));
        for (id, version) in &self.keeps {
            text.push_str(&format!("keeps = {id} {version}\n"));
        }
        for Helper { name, size } in &self.helpers {
            text.push_str(&format!("helper = {name} {size}\n"));
        }
        for note in &self.notes {
            text.push_str(&format!("note = {note}\n"));
        }
        text
    }

    /// Helpers first and the program last: the order in which they are renamed in.
    pub(crate) fn executables(&self) -> Vec<Executable<'_>> {
        let helpers = self.helpers.iter().map(|helper| Executable {
            name: &helper.name,
            size: helper.size,
            version_line: helper_version_line(&helper.name, &self.version),
        });
        let program = Executable { name: PROGRAM, size: self.size, version_line: version_line(&self.version) };
        helpers.chain([program]).collect()
    }
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ManifestError::Syntax(line) => write!(f, "line {line} is not `key = value`"),
            ManifestError::UnsupportedFormat(format) => write!(f, "unsupported format {format}"),
            ManifestError::Missing(key) => write!(f, "missing key `{key}`"),
            ManifestError::Invalid(key) => write!(f, "invalid value of `{key}`"),
        }
    }
}

impl std::error::Error for ManifestError {}

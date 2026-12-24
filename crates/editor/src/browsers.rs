//! The browsers installed in the system, by the freedesktop.org entries of its applications, and the start of one with a
//! file. A system without such entries has none here.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::os;

/// The names of the default browser's setting, the most exact first: `text/html` may name a text editor.
const DEFAULT_FOR: [&str; 3] = ["x-scheme-handler/https", "x-scheme-handler/http", "text/html"];
/// Drawn at 16 px, so the sizes near its double come first.
const ICON_SIZES: [&str; 8] = ["48x48", "32x32", "64x64", "128x128", "256x256", "scalable", "24x24", "16x16"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Browser {
    pub name: String,
    /// The browser's own icon, a PNG or SVG file.
    pub icon: Option<PathBuf>,
    /// The program and its arguments, with the entry's field codes.
    command: Vec<String>,
}

/// The folders that hold the entries and the settings, the user's first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Places {
    data: Vec<PathBuf>,
    config: Vec<PathBuf>,
    /// `XDG_CURRENT_DESKTOP`, lowercase: a desktop has settings of its own.
    desktops: Vec<String>,
}

impl Places {
    /// From the environment's variables; with no `HOME` there are none.
    pub fn new(var: impl Fn(&str) -> Option<OsString>) -> Self {
        let var = |name: &str| var(name).filter(|value| !value.is_empty());
        let Some(home) = var("HOME").map(PathBuf::from) else { return Self::default() };
        let folders = |own: &str, below: &str, shared: &str, default: &str| {
            let first = var(own).map_or_else(|| home.join(below), PathBuf::from);
            let rest = var(shared).unwrap_or_else(|| default.into()).to_string_lossy().into_owned();
            // As XDG Base Directory says: a path that is not absolute is ignored.
            let all = std::iter::once(first).chain(rest.split(':').map(PathBuf::from));
            all.filter(|folder| folder.is_absolute()).collect()
        };
        let desktops = var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_string_lossy().to_lowercase();
        Self {
            data: folders("XDG_DATA_HOME", ".local/share", "XDG_DATA_DIRS", "/usr/local/share:/usr/share"),
            config: folders("XDG_CONFIG_HOME", ".config", "XDG_CONFIG_DIRS", "/etc/xdg"),
            desktops: desktops.split(':').filter(|name| !name.is_empty()).map(Into::into).collect(),
        }
    }
}

/// An application's entry: what `[Desktop Entry]` says.
struct Entry {
    id: String,
    name: String,
    exec: String,
    icon: String,
    is_browser: bool,
}

/// The installed browsers: the system's default one first, the others by name.
pub fn installed(places: &Places) -> Vec<Browser> {
    let entries = entries(places);
    let default = default_browser(places, &entries);
    let mut browsers: Vec<&Entry> = Vec::new();
    for entry in entries.iter().filter(|entry| entry.is_browser) {
        if browsers.iter().all(|known| known.name != entry.name) {
            browsers.push(entry);
        }
    }
    browsers.sort_by_key(|entry| (Some(&entry.name) != default.as_ref(), entry.name.to_lowercase()));
    let made = browsers.into_iter().filter_map(|entry| {
        let command = words(&entry.exec);
        // An uninstalled program may leave its entry behind.
        let program = Path::new(command.first()?);
        let there = !program.is_absolute() || program.exists();
        there.then(|| Browser { name: entry.name.clone(), icon: icon_file(places, &entry.icon), command })
    });
    made.collect()
}

/// Of two entries with one id the user's own counts, also when it hides the other.
fn entries(places: &Places) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    for folder in &places.data {
        let Ok(files) = fs::read_dir(folder.join("applications")) else { continue };
        let mut paths: Vec<PathBuf> = files.flatten().map(|file| file.path()).collect();
        paths.sort();
        for path in paths.iter().filter(|path| path.extension() == Some(OsStr::new("desktop"))) {
            let Some(id) = path.file_name().map(|name| name.to_string_lossy().into_owned()) else { continue };
            if entries.iter().all(|known| known.id != id)
                && let Ok(text) = fs::read(path)
            {
                entries.push(entry(id, &String::from_utf8_lossy(&text)));
            }
        }
    }
    entries
}

fn entry(id: String, text: &str) -> Entry {
    let value = |key: &str| value(text, "Desktop Entry", key).unwrap_or_default();
    let lists = |key: &str, item: &str| value(key).split(';').any(|word| word == item);
    let hidden = value("NoDisplay") == "true" || value("Hidden") == "true";
    let opens_pages = lists("MimeType", "text/html") || lists("MimeType", "x-scheme-handler/http");
    let is_browser = !hidden && opens_pages && lists("Categories", "WebBrowser") && !value("Name").is_empty();
    Entry { name: value("Name").into(), exec: value("Exec").into(), icon: value("Icon").into(), is_browser, id }
}

/// The value of `key` in the group `[group]`.
fn value<'a>(text: &'a str, group: &str, key: &str) -> Option<&'a str> {
    let inside = |line: &&str| line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) == Some(group);
    let lines = text.lines().map(str::trim).skip_while(|line| !inside(line)).skip(1);
    let mut pairs = lines.take_while(|line| !line.starts_with('[')).filter_map(|line| line.split_once('='));
    pairs.find(|(name, _)| name.trim_end() == key).map(|(_, value)| value.trim_start())
}

/// The name of the browser the system opens a page in.
fn default_browser(places: &Places, entries: &[Entry]) -> Option<String> {
    let folders = places.config.iter().cloned().chain(places.data.iter().map(|folder| folder.join("applications")));
    let own = places.desktops.iter().map(|desktop| format!("{desktop}-mimeapps.list"));
    let names: Vec<String> = own.chain(["mimeapps.list".into()]).collect();
    let files = folders.flat_map(|folder| names.iter().map(move |name| folder.join(name)).collect::<Vec<_>>());
    let settings: Vec<String> = files.filter_map(|file| fs::read_to_string(file).ok()).collect();
    let ids = DEFAULT_FOR.iter().flat_map(|kind| {
        let of_kind = settings.iter().filter_map(|text| value(text, "Default Applications", kind));
        of_kind.flat_map(|ids| ids.split(';'))
    });
    // By name: the setting may name an entry that is not shown, beside the shown one of the same browser.
    let names = ids.filter_map(|id| entries.iter().find(|entry| entry.id == id)).map(|entry| &entry.name);
    let is_browser = |name: &&String| entries.iter().any(|entry| entry.is_browser && entry.name == **name);
    names.clone().find(is_browser).cloned()
}

fn icon_file(places: &Places, icon: &str) -> Option<PathBuf> {
    let drawable = |path: &Path| path.extension().is_some_and(|e| e == "png" || e == "svg") && path.is_file();
    if Path::new(icon).is_absolute() {
        return Some(PathBuf::from(icon)).filter(|path| drawable(path));
    }
    if icon.is_empty() || icon.contains('/') {
        return None;
    }
    let sizes = ICON_SIZES.iter().map(|size| format!("icons/hicolor/{size}/apps"));
    let folders: Vec<String> = sizes.chain(["pixmaps".into()]).collect();
    let files = folders.iter().flat_map(|folder| places.data.iter().map(move |data| data.join(folder)));
    files.flat_map(|folder| ["png", "svg"].map(|end| folder.join(format!("{icon}.{end}")))).find(|path| drawable(path))
}

/// The words of an `Exec` value: blanks part them, but not inside double quotes, where a backslash takes the next
/// character as it is.
fn words(exec: &str) -> Vec<String> {
    let (mut words, mut word, mut quoted) = (Vec::new(), None::<String>, false);
    // The value is a string of the entry, where a backslash is written twice.
    let exec = exec.replace("\\\\", "\\");
    let mut characters = exec.chars();
    while let Some(c) = characters.next() {
        match c {
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            '\\' if quoted => word.get_or_insert_default().extend(characters.next()),
            ' ' | '\t' if !quoted => words.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

impl Browser {
    /// Starts the browser with the file at `path`, an absolute path; a browser that runs already takes it over.
    pub fn open(&self, path: &Path) -> io::Result<()> {
        let mut command = self.command_for(path).into_iter();
        let program = command.next().ok_or(io::ErrorKind::NotFound)?;
        os::start_detached(&program, command)
    }

    fn command_for(&self, path: &Path) -> Vec<OsString> {
        let mut given = false;
        let mut words: Vec<OsString> = Vec::new();
        for word in &self.command {
            match word.as_str() {
                "%u" | "%U" => words.push(file_url(path).into()),
                "%f" | "%F" => words.push(path.into()),
                // The icon, the name and the place of the entry, and codes no longer in use.
                code if code.len() == 2 && code.starts_with('%') && code != "%%" => continue,
                word => {
                    words.push(word.replace("%%", "%").into());
                    continue;
                }
            }
            given = true;
        }
        if !given {
            words.push(file_url(path).into());
        }
        words
    }
}

fn file_url(path: &Path) -> String {
    let mut url = String::from("file://");
    for byte in path.as_os_str().as_encoded_bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'.' | b'_' | b'~' => url.push(char::from(*byte)),
            byte => url.push_str(&format!("%{byte:02X}")),
        }
    }
    url
}

/// Whether a browser shows a file of this name as a page.
pub fn is_page(path: &Path) -> bool {
    let known = |end: &OsStr| ["html", "htm", "xhtml"].iter().any(|known| end.eq_ignore_ascii_case(known));
    path.extension().is_some_and(known)
}

#[cfg(test)]
#[path = "browsers_tests.rs"]
mod tests;

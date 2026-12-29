//! The newest release for a copy of the app that cannot update itself: it only says what is out and where.

use std::fs;
use std::path::Path;
use std::time::SystemTime;

use crate::release::{REPOSITORY, release_manifest_name};
use crate::{Manifest, Version};

/// Every release holds the manifest of its Linux build. The version, date, commit and notes in it hold for the archives
/// of every system: a release is published only with all of them.
const DESCRIBED_BY: &str = "linux-x86_64";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub commit: Option<String>,
    pub published: Option<String>,
    pub notes: Vec<String>,
}

impl Release {
    /// Its page on GitHub, with the archives and how to run them.
    pub fn page(&self) -> String {
        format!("https://github.com/{REPOSITORY}/releases/tag/v{}", self.version)
    }
}

/// The page of a new issue of the repository with these texts filled in; nothing is sent until the user submits it.
pub fn new_issue_page(title: &str, body: &str) -> String {
    format!("https://github.com/{REPOSITORY}/issues/new?title={}&body={}", encoded(title), encoded(body))
}

fn encoded(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// The newest release on GitHub; `download` as for `fetch_release`. Every failure is a quiet `None`.
pub fn latest_release(download: impl Fn(Option<&Version>, &str, &Path) -> bool) -> Option<Release> {
    let started = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |since| since.as_nanos());
    let work = std::env::temp_dir().join(format!("simple-ide-release-{}-{started}", std::process::id()));
    // Fails on a folder that is there: it is not ours.
    fs::create_dir(&work).ok()?;
    let name = release_manifest_name(DESCRIBED_BY);
    let text = download(None, &name, &work).then(|| fs::read_to_string(work.join(&name)).ok()).flatten();
    let _ = fs::remove_dir_all(&work);
    let Manifest { version, commit, published, notes, .. } = Manifest::parse(&text?).ok()?;
    Some(Release { version, commit, published, notes })
}

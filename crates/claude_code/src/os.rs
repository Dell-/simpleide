//! The only place that names an operating system (AR-5): process facts from `/proc` on Linux. `None` is
//! "unknown on this system".

/// The parent of process `pid`.
pub fn parent_of(pid: u32) -> Option<u32> {
    stat_word(pid, 1)
}

/// The start time of process `pid` (clock ticks since boot on Linux).
pub fn start_time(pid: u32) -> Option<u64> {
    stat_word(pid, 19)
}

/// The user id of this process.
pub fn user_id() -> Option<u32> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata("/proc/self").ok().map(|metadata| metadata.uid())
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// What tells one file from another that took its path (the inode on Unix); `None` where unknown.
pub(crate) fn file_identity(metadata: &std::fs::Metadata) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(metadata.ino())
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        None
    }
}

pub(crate) fn same_file(left: &std::fs::Metadata, right: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        left.dev() == right.dev() && left.ino() == right.ino()
    }
    #[cfg(not(unix))]
    {
        let _ = (left, right);
        false
    }
}

/// File change stamp, including metadata-only changes that can preserve mtime.
pub(crate) fn file_change(metadata: &std::fs::Metadata) -> Option<(i64, i64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some((metadata.ctime(), metadata.ctime_nsec()))
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        None
    }
}

/// The `index`th word of `/proc/<pid>/stat` after the process name (0 is the state, 1 the parent, 19 the start time).
/// The name sits in parentheses and may hold any text, so the line is cut after its last `)`.
fn stat_word<T: std::str::FromStr>(pid: u32, index: usize) -> Option<T> {
    #[cfg(target_os = "linux")]
    {
        let line = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let after_name = &line[line.rfind(')')? + 1..];
        after_name.split_whitespace().nth(index)?.parse().ok()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (pid, index);
        None
    }
}

// An opened directory pins each path component while looking up its child. Never follow links
// to a different store, and never block opening a FIFO masquerading as a transcript or registry row.
#[cfg(unix)]
mod owned {
    use std::ffi::{OsStr, OsString};
    use std::fs::File;
    use std::io;
    use std::os::unix::ffi::OsStrExt;
    use std::path::{Component, Path};

    use rustix::fs::{self, Dir, Mode, OFlags};

    pub(crate) struct OwnedDirectory(File);

    const DIRECTORY: OFlags = OFlags::RDONLY.union(OFlags::DIRECTORY).union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);

    impl OwnedDirectory {
        pub(crate) fn open(path: &Path) -> io::Result<Self> {
            let base = if path.is_absolute() { "/" } else { "." };
            let mut directory = fs::open(base, DIRECTORY, Mode::empty())?;
            for component in path.components() {
                match component {
                    Component::RootDir | Component::CurDir => {}
                    Component::Normal(name) => directory = fs::openat(&directory, name, DIRECTORY, Mode::empty())?,
                    _ => return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid provider path")),
                }
            }
            Ok(Self(File::from(directory)))
        }

        pub(crate) fn names(&self) -> io::Result<Vec<OsString>> {
            Dir::read_from(&self.0)?
                .filter_map(|entry| match entry {
                    Ok(entry) if matches!(entry.file_name().to_bytes(), b"." | b"..") => None,
                    Ok(entry) => Some(Ok(OsStr::from_bytes(entry.file_name().to_bytes()).to_os_string())),
                    Err(error) => Some(Err(error.into())),
                })
                .collect()
        }

        pub(crate) fn file(&self, name: &OsStr) -> io::Result<File> {
            let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
            let file = File::from(fs::openat(&self.0, name, flags, Mode::empty())?);
            if !file.metadata()?.is_file() {
                return Err(io::Error::other("provider source is not a regular file"));
            }
            Ok(file)
        }
    }
}

#[cfg(not(unix))]
mod owned {
    use std::ffi::{OsStr, OsString};
    use std::fs::File;
    use std::io;
    use std::path::Path;

    pub(crate) struct OwnedDirectory;

    impl OwnedDirectory {
        pub(crate) fn open(_path: &Path) -> io::Result<Self> {
            Err(unsupported())
        }

        pub(crate) fn names(&self) -> io::Result<Vec<OsString>> {
            Err(unsupported())
        }

        pub(crate) fn file(&self, _name: &OsStr) -> io::Result<File> {
            Err(unsupported())
        }
    }

    fn unsupported() -> io::Error {
        io::Error::new(io::ErrorKind::Unsupported, "confined provider reads are unavailable on this system")
    }
}

pub(crate) use owned::OwnedDirectory;

pub(crate) fn owned_file(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid provider file path"));
    };
    OwnedDirectory::open(parent)?.file(name)
}

// The direct list follows regular-file links for compatibility. A raced FIFO cannot
// block the open, and the caller checks the opened descriptor before reading it.
pub(crate) fn open_listing_file(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    #[cfg(unix)]
    {
        use rustix::fs::{Mode, OFlags};
        let fd = rustix::fs::open(path, OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC, Mode::empty())?;
        Ok(std::fs::File::from(fd))
    }
    #[cfg(not(unix))]
    {
        std::fs::File::open(path)
    }
}

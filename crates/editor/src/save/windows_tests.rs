//! The further tries of a save on Windows. The hook lets the file go between two tries, so nothing here waits for a time.

use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::os::windows::fs::OpenOptionsExt;

use super::hook::{self, Step};
use super::{Base, SaveMode, SaveReason, save};
use crate::file::{self, Opened};

// Breaks: a save that waits for a file another program holds replaces what that program writes meanwhile. A bug: a lost
// text.
#[test]
fn a_text_written_while_the_save_waits_is_not_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.txt");
    fs::write(&path, "old bytes").unwrap();
    let Ok(Opened::Text { seen, .. }) = file::open(&path) else { panic!("expected text") };
    // Shared for reading and writing, not for deleting: the replace is refused while it is open.
    let mut held = Some(OpenOptions::new().write(true).share_mode(0x1 | 0x2).open(&path).unwrap());
    let mut checks = 0;
    hook::set(Some(Box::new(move |step| {
        checks += usize::from(step == Step::Recheck);
        // The first check comes before the refused try, the second before the next one.
        if checks == 2
            && let Some(mut held) = held.take()
        {
            held.write_all(b"their own text")?;
        }
        Ok(())
    })));
    let saved = save(&path, b"new", Base::Seen(seen), SaveMode::Checked);
    hook::set(None);
    assert_eq!(saved.unwrap_err().reason, SaveReason::ChangedOnDisk);
    assert_eq!(fs::read(&path).unwrap(), b"their own text");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

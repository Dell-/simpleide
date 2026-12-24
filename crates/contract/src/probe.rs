//! Timing stamps for the performance figures: written only when `SIMPLE_IDE_PROBE` names a file. The frame installs the
//! probe once; a part stamps through `stamp`.

use std::cell::RefCell;
use std::fs::File;
use std::io::Write as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui_kit::{App, Global};

/// The probe's output, a global set once at start and never replaced; without a file every stamp is one check.
pub struct Probe {
    out: Option<RefCell<File>>,
    start: Instant,
}

impl Global for Probe {}

/// Sets the probe up and returns its origin. The stamp "start" is written at once if `path` names an output file.
pub fn install(path: Option<PathBuf>, cx: &mut App) -> Instant {
    // A file that cannot be created turns probing off: it is a measuring aid, not a feature.
    let out = path.and_then(|path| File::create(path).ok()).map(RefCell::new);
    let start = Instant::now();
    cx.set_global(Probe { out, start });
    stamp("start", cx);
    start
}

/// One line "name microseconds-since-start".
pub fn stamp(name: &str, cx: &App) {
    let probe = cx.global::<Probe>();
    let Some(out) = &probe.out else { return };
    // A failed write only loses a stamp.
    let _ = writeln!(out.borrow_mut(), "{name} {}", probe.start.elapsed().as_micros());
}

/// Records a separately measured interval, expressed in microseconds like the stamps.
pub fn record(name: &str, duration: Duration, cx: &App) {
    if let Some(out) = &cx.global::<Probe>().out {
        let _ = writeln!(out.borrow_mut(), "{name} {}", duration.as_micros());
    }
}

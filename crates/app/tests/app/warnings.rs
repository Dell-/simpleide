//! The one logger of the test process, for every test that reads what was warned of.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, Once};

static WARNINGS: LazyLock<Arc<Mutex<Vec<String>>>> = LazyLock::new(Default::default);
static EVERY_LINE: LazyLock<Arc<Mutex<Vec<String>>>> = LazyLock::new(Default::default);
static WANTS_EVERY_LINE: AtomicBool = AtomicBool::new(false);

struct Collect;

impl log::Log for Collect {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }

    fn log(&self, record: &log::Record) {
        if record.level() <= log::Level::Warn {
            WARNINGS.lock().unwrap().push(record.args().to_string());
        }
        if WANTS_EVERY_LINE.load(Ordering::Relaxed) {
            EVERY_LINE.lock().unwrap().push(record.args().to_string());
        }
    }

    fn flush(&self) {}
}

/// Every warning of this test binary from now on; a test filters by its own folder.
pub(crate) fn warnings() -> Arc<Mutex<Vec<String>>> {
    set_logger();
    WARNINGS.clone()
}

/// Every line of every level from now on, of every test that runs beside: a test looks for what only it could write.
pub(crate) fn every_line() -> Arc<Mutex<Vec<String>>> {
    set_logger();
    WANTS_EVERY_LINE.store(true, Ordering::Relaxed);
    EVERY_LINE.clone()
}

fn set_logger() {
    static SET: Once = Once::new();
    SET.call_once(|| {
        log::set_logger(&Collect).unwrap();
        log::set_max_level(log::LevelFilter::Trace);
    });
}

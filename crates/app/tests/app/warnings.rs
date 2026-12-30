//! The one logger of the test process, for every test that reads what was warned of.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, Once};

static WARNINGS: LazyLock<Arc<Mutex<Vec<String>>>> = LazyLock::new(Default::default);
static EVERY_LINE: LazyLock<Arc<Mutex<Vec<String>>>> = LazyLock::new(Default::default);
static WANTS_EVERY_LINE: AtomicBool = AtomicBool::new(false);
static PANIC_AT: Mutex<Option<String>> = Mutex::new(None);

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
        let due = PANIC_AT.lock().unwrap().take_if(|start| record.args().to_string().starts_with(&*start));
        assert!(due.is_none(), "the panic a test asked for");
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

/// The next line that starts with `start` panics where it is logged.
pub(crate) fn panic_at(start: String) {
    set_logger();
    PANIC_AT.lock().unwrap().replace(start);
}

/// Whether the line that `panic_at` waits for is still to come.
pub(crate) fn panic_waits() -> bool {
    PANIC_AT.lock().unwrap().is_some()
}

fn set_logger() {
    static SET: Once = Once::new();
    SET.call_once(|| {
        log::set_logger(&Collect).unwrap();
        log::set_max_level(log::LevelFilter::Trace);
    });
}

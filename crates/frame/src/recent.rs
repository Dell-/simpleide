//! The window's copy of the recent list and what the per-user places give a window.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::{AppContext as _, Context, EventEmitter, Task};
use jiff::Timestamp;
use jiff::tz::{Offset, TimeZone};
use workbench::places::Places;
use workbench::project_notices::{cannot_read_list, cannot_save_list};
use workbench::project_text::{CivilTime, Weekday};
use workbench::recent::{Op, RecentError, RecentList, list_file, load, set_aside, update};
use workbench::{FolderError, Notice};

pub mod checks;

/// How long a background change of the list waits for the lock of another window.
pub(crate) const LOCK_WAIT: Duration = Duration::from_secs(2);

/// What the notice about the unreadable list names as the kept file when the list could not be moved.
const LIST_NAME: &str = "recent-projects";

/// Who opened the folder: the app itself (a restart or an update) or the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    ByApp,
    ByUser,
}

/// The checker of a chosen project's folder; the real one is `check_folder`.
pub type CheckFolder = Arc<dyn Fn(&Path) -> Result<PathBuf, FolderError> + Send + Sync>;

/// The list as `recent::load` returned it in `run`: the entries and the error, if any.
pub type ListRead = (RecentList, Option<RecentError>);

/// Unix seconds, UTC, as the user's local civil time: the one place the window's time words get their values,
/// injected so a test fixes the zone and counts the calls.
pub trait LocalTime: Send + Sync {
    fn civil(&self, unix_seconds: u64) -> CivilTime;
}

/// The system's local time zone.
pub struct SystemLocalTime;

impl LocalTime for SystemLocalTime {
    fn civil(&self, unix_seconds: u64) -> CivilTime {
        civil_in(unix_seconds.try_into().unwrap_or(i64::MAX), &TimeZone::system())
    }
}

/// The one conversion over `jiff`: the civil date, weekday and time of `unix_seconds` (UTC) at
/// `offset_seconds` east of UTC; no `jiff` type leaves it.
// The window reads the system's zone through `SystemLocalTime`; only the tests fix an offset.
#[cfg_attr(not(feature = "test-support"), expect(dead_code, reason = "only the tests fix the offset"))]
pub fn civil_time(unix_seconds: i64, offset_seconds: i32) -> CivilTime {
    let offset = Offset::from_seconds(offset_seconds).unwrap_or(Offset::UTC);
    civil_in(unix_seconds, &TimeZone::fixed(offset))
}

fn civil_in(unix_seconds: i64, zone: &TimeZone) -> CivilTime {
    let moment = Timestamp::from_second(unix_seconds).unwrap_or(Timestamp::MAX).to_zoned_datetime(zone.clone());
    let weekday = match moment.weekday() {
        jiff::civil::Weekday::Monday => Weekday::Monday,
        jiff::civil::Weekday::Tuesday => Weekday::Tuesday,
        jiff::civil::Weekday::Wednesday => Weekday::Wednesday,
        jiff::civil::Weekday::Thursday => Weekday::Thursday,
        jiff::civil::Weekday::Friday => Weekday::Friday,
        jiff::civil::Weekday::Saturday => Weekday::Saturday,
        jiff::civil::Weekday::Sunday => Weekday::Sunday,
    };
    CivilTime {
        year: i32::from(moment.year()),
        month: moment.month().cast_unsigned(),
        day: moment.day().cast_unsigned(),
        weekday,
        hour: moment.hour().cast_unsigned(),
        minute: moment.minute().cast_unsigned(),
    }
}

/// The window's civil time as the contract's `Clock` gives it (the workbench's words and the contract each own the type).
pub fn contract_civil(time: CivilTime) -> contract::CivilTime {
    let weekday = match time.weekday {
        Weekday::Monday => contract::Weekday::Monday,
        Weekday::Tuesday => contract::Weekday::Tuesday,
        Weekday::Wednesday => contract::Weekday::Wednesday,
        Weekday::Thursday => contract::Weekday::Thursday,
        Weekday::Friday => contract::Weekday::Friday,
        Weekday::Saturday => contract::Weekday::Saturday,
        Weekday::Sunday => contract::Weekday::Sunday,
    };
    contract::CivilTime { year: time.year, month: time.month, day: time.day, weekday, hour: time.hour, minute: time.minute }
}

/// What reaches the window from the per-user places: only as a value given to its constructor.
pub struct ProjectsSetup {
    /// Where the state files live; none = nothing is read, nothing is recorded.
    pub places: Option<Places>,
    /// What the command-line folder counts as; the dialog and the list are always `ByUser`.
    pub origin: Origin,
    /// The list `run` read before the window opened (only when the window starts without a folder).
    pub list_read_in_run: Option<ListRead>,
    /// Unix seconds, UTC.
    pub clock: Arc<dyn Fn() -> u64 + Send + Sync>,
    /// Checks the folder of a chosen project.
    pub check: CheckFolder,
    /// Turns Unix seconds into the local civil time of a row's words.
    pub time: Arc<dyn LocalTime>,
}

impl ProjectsSetup {
    /// No place: the default of every test that does not want a list.
    pub fn none() -> Self {
        ProjectsSetup {
            places: None,
            origin: Origin::ByUser,
            list_read_in_run: None,
            clock: Arc::new(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(1, |elapsed| elapsed.as_secs().max(1))
            }),
            check: checks::real(),
            time: Arc::new(SystemLocalTime),
        }
    }
}

/// What the window's copy of the list tells the window.
pub enum RecentEvent {
    Changed,
    /// The list changed by our own removal: the rows left keep their checks.
    Removed,
    Notice(Notice),
}

/// The window's copy of the recent list: every read and every change of the list in a window goes
/// through it, the file work on the background executor.
pub struct Recent {
    places: Option<Places>,
    home: Option<PathBuf>,
    clock: Arc<dyn Fn() -> u64 + Send + Sync>,
    list: RecentList,
    /// The error `run` met reading the list; the first frame sets the file aside.
    unreadable: Option<RecentError>,
    changes: usize,
    read_notice_shown: bool,
    save_notice_shown: bool,
}

impl EventEmitter<RecentEvent> for Recent {}

/// What the background work of `opened` brings back.
struct Recorded {
    update: Result<Option<PathBuf>, RecentError>,
    /// The write was a removal: it ends as `Removed`, and a failed one leaves the list as it is, where a failed
    /// opening reads the file again.
    removal: bool,
    /// Why the list `update` set aside was unreadable.
    kept_error: Option<RecentError>,
    after: (RecentList, Option<RecentError>),
}

impl Recent {
    pub fn new(
        places: Option<Places>,
        read_in_run: Option<ListRead>,
        clock: Arc<dyn Fn() -> u64 + Send + Sync>,
        home: Option<PathBuf>,
    ) -> Self {
        let (list, unreadable) = read_in_run.unwrap_or_default();
        Recent { places, home, clock, list, unreadable, changes: 0, read_notice_shown: false, save_notice_shown: false }
    }

    pub fn list(&self) -> &RecentList {
        &self.list
    }

    /// The moment the window's rows count their time words from.
    pub fn now(&self) -> u64 {
        (self.clock)()
    }

    #[cfg(feature = "test-support")]
    pub fn rows(&self) -> usize {
        self.list.entries().len()
    }

    #[cfg(feature = "test-support")]
    pub fn changes(&self) -> usize {
        self.changes
    }

    /// The notice about the list `run` could not read, once the first frame is drawn.
    pub fn first_frame(&mut self, cx: &mut Context<Self>) {
        if let Some(error) = self.unreadable.take() {
            self.set_list_aside(error, cx);
        }
    }

    /// Reads the list again; an unreadable one is set aside as in `first_frame`. The task ends when the
    /// list is replaced; dropping it cancels the read.
    pub fn refresh(&mut self, cx: &mut Context<Self>) -> Task<()> {
        self.read(true, cx)
    }

    /// Records the opening of `path` (the caller checked it); a no-op without a place.
    pub fn opened(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let at = (self.clock)();
        self.record(Op::Opened(path, at), cx);
    }

    /// Takes `path` off the list (AR-20); the list changes when the write is done, and not at all when it fails.
    pub fn removed(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.record(Op::Removed(path), cx);
    }

    fn record(&mut self, op: Op, cx: &mut Context<Self>) {
        let Some(places) = self.places.clone() else { return };
        let removal = matches!(op, Op::Removed(_));
        cx.spawn(async move |this, cx| {
            let recorded = cx
                .background_spawn(async move {
                    let update = update(&places, op, Instant::now() + LOCK_WAIT);
                    let kept_error = match &update {
                        Ok(Some(kept)) => load(kept).1,
                        _ => None,
                    };
                    Recorded { update, removal, kept_error, after: load(&list_file(&places)) }
                })
                .await;
            let _ = this.update(cx, |this, cx| this.recorded(recorded, cx));
        })
        .detach();
    }

    fn recorded(&mut self, recorded: Recorded, cx: &mut Context<Self>) {
        let (list, read_error) = recorded.after;
        if recorded.update.is_ok() || !recorded.removal {
            self.replace(list, if recorded.removal { RecentEvent::Removed } else { RecentEvent::Changed }, cx);
        }
        match recorded.update {
            Ok(Some(kept)) => {
                if let Some(error) = recorded.kept_error {
                    self.show_cannot_read(&error, &file_name(&kept), cx);
                }
            }
            Ok(None) => {}
            Err(error) => {
                // The file is still there and still unreadable: it could not be moved.
                if let Some(error @ RecentError::Format { .. }) = read_error {
                    self.show_cannot_read(&error, LIST_NAME, cx);
                }
                self.show_cannot_save(&error, cx);
            }
        }
    }

    fn read(&mut self, set_aside_if_unreadable: bool, cx: &mut Context<Self>) -> Task<()> {
        let Some(places) = self.places.clone() else { return Task::ready(()) };
        cx.spawn(async move |this, cx| {
            let (list, error) = cx.background_spawn(async move { load(&list_file(&places)) }).await;
            let _ = this.update(cx, |this, cx| {
                this.replace(list, RecentEvent::Changed, cx);
                if let (true, Some(error)) = (set_aside_if_unreadable, error)
                    && !this.read_notice_shown
                {
                    this.set_list_aside(error, cx);
                }
            });
        })
    }

    /// Moves the unreadable list aside off the UI thread, then shows the notice with the kept name.
    fn set_list_aside(&mut self, error: RecentError, cx: &mut Context<Self>) {
        let Some(places) = self.places.clone() else { return };
        cx.spawn(async move |this, cx| {
            let moved = cx.background_spawn(async move { set_aside(&places, Instant::now() + LOCK_WAIT) }).await;
            let _ = this.update(cx, |this, cx| match moved {
                Ok(Some(kept)) => this.show_cannot_read(&error, &file_name(&kept), cx),
                // The file is gone or readable: no copy was made, so no notice.
                Ok(None) => this.read(false, cx).detach(),
                Err(_) => this.show_cannot_read(&error, LIST_NAME, cx),
            });
        })
        .detach();
    }

    fn replace(&mut self, list: RecentList, event: RecentEvent, cx: &mut Context<Self>) {
        let differs = list.entries() != self.list.entries();
        self.list = list;
        if differs {
            self.changes += 1;
            cx.emit(event);
        }
    }

    fn show_cannot_read(&mut self, error: &RecentError, kept: &str, cx: &mut Context<Self>) {
        let (Some(places), false) = (&self.places, self.read_notice_shown) else { return };
        self.read_notice_shown = true;
        let notice = cannot_read_list(&list_file(places), error, kept, self.home.as_deref());
        cx.emit(RecentEvent::Notice(notice));
    }

    fn show_cannot_save(&mut self, error: &RecentError, cx: &mut Context<Self>) {
        let (Some(places), false) = (&self.places, self.save_notice_shown) else { return };
        self.save_notice_shown = true;
        let notice = cannot_save_list(&list_file(places), error, self.home.as_deref());
        cx.emit(RecentEvent::Notice(notice));
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

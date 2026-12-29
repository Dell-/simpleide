//! The words of the project list (AR-6), and when a file was changed.

use std::io;

use crate::FolderErrorKind;
use crate::recent::RecentError;

/// The own project's row says this in the muted slot.
pub const THIS_WINDOW: &str = "This window";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weekday {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

/// A moment in the user's local civil time; `month` is 1..=12, `day` 1..=31, `hour` 0..=23, `minute` 0..=59.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CivilTime {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub weekday: Weekday,
    pub hour: u8,
    pub minute: u8,
}

/// A row's time: "Today, 09:05", "Yesterday, 18:02", a weekday's full name for 2 to 6 civil days back,
/// else "{d} {Mon}" and " {year}" when it is not `now`'s year. Only the difference in civil days counts; a later
/// civil day shows its date.
pub fn opened_when(now: CivilTime, then: CivilTime) -> String {
    let days_back = days_from_civil(now) - days_from_civil(then);
    match days_back {
        0 => format!("Today, {:02}:{:02}", then.hour, then.minute),
        1 => format!("Yesterday, {:02}:{:02}", then.hour, then.minute),
        2..=6 => then.weekday.name().to_owned(),
        _ => date(now, then),
    }
}

/// "{d} {Mon}", with " {year}" when it is not `now`'s year.
fn date(now: CivilTime, then: CivilTime) -> String {
    let month = MONTHS[usize::from(then.month) - 1];
    if then.year == now.year {
        format!("{} {month}", then.day)
    } else {
        format!("{} {month} {}", then.day, then.year)
    }
}

/// When a file was changed, for the Compare view.
pub fn changed_when(now: CivilTime, then: CivilTime) -> String {
    let time = format!("{:02}:{:02}", then.hour, then.minute);
    match days_from_civil(now) - days_from_civil(then) {
        0 => time,
        1 => format!("Yesterday, {time}"),
        2..=6 => format!("{}, {time}", then.weekday.name()),
        _ => format!("{}, {time}", date(now, then)),
    }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

impl Weekday {
    fn name(self) -> &'static str {
        match self {
            Weekday::Monday => "Monday",
            Weekday::Tuesday => "Tuesday",
            Weekday::Wednesday => "Wednesday",
            Weekday::Thursday => "Thursday",
            Weekday::Friday => "Friday",
            Weekday::Saturday => "Saturday",
            Weekday::Sunday => "Sunday",
        }
    }
}

/// The civil day as a running number (proleptic Gregorian), so that differences count civil days.
fn days_from_civil(time: CivilTime) -> i64 {
    let month = i64::from(time.month);
    let year = i64::from(time.year) - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + i64::from(time.day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era
}

/// The muted slot of a row whose folder cannot be reached.
pub fn reason(kind: FolderErrorKind) -> &'static str {
    match kind {
        FolderErrorKind::NotAFolder => "Not a folder",
        FolderErrorKind::Io(io::ErrorKind::PermissionDenied) => "No permission",
        FolderErrorKind::NotFound | FolderErrorKind::Io(_) => "Folder not found",
    }
}

/// The line when the filter matches nothing.
pub fn no_match(text: &str) -> String {
    format!("No recent project matches \"{text}\".")
}

pub(crate) const LOCKED_REASON: &str = "it stayed locked for 2 s";

/// `{reason}` in the notices about the list, for the list's errors.
pub fn list_reason(error: &RecentError) -> String {
    match error {
        RecentError::Lock => LOCKED_REASON.into(),
        RecentError::Format { line, .. } => format!("line {line} is not valid"),
        RecentError::Read { kind, .. } | RecentError::Write { kind, .. } => kind.to_string().to_lowercase(),
    }
}

#[cfg(test)]
mod tests;

//! Tests of `project_text`: the time words, the reasons, the fixed lines.
//! Weekdays in the fixtures are hand-checked: 10 Dec 2026 is a Thursday, 1 Jan 2027 a Friday, 1 Mar 2024 a Friday.

use std::io::ErrorKind;
use std::path::PathBuf;

use super::*;

fn at(year: i32, month: u8, day: u8, weekday: Weekday, hour: u8, minute: u8) -> CivilTime {
    CivilTime { year, month, day, weekday, hour, minute }
}

/// Thursday 10 Dec 2026, 14:30.
fn now() -> CivilTime {
    at(2026, 12, 10, Weekday::Thursday, 14, 30)
}

// Breaks: a bug when the hour or minute is not padded to two digits ("9:5"), or the same day gives a weekday.
#[test]
fn the_same_civil_day_is_today_with_two_digits_also_for_a_later_time() {
    assert_eq!(opened_when(now(), at(2026, 12, 10, Weekday::Thursday, 9, 5)), "Today, 09:05");
    assert_eq!(opened_when(now(), at(2026, 12, 10, Weekday::Thursday, 0, 0)), "Today, 00:00");
    // later on the same civil day (a clock set back): still Today, never a negative age
    assert_eq!(opened_when(now(), at(2026, 12, 10, Weekday::Thursday, 23, 59)), "Today, 23:59");
}

// Breaks: a bug when 24 hours instead of civil days are counted (23:59 the day before at 00:00 would be "Today").
#[test]
fn only_the_difference_in_civil_days_counts_at_midnight() {
    let midnight = at(2026, 12, 10, Weekday::Thursday, 0, 0);
    assert_eq!(opened_when(midnight, at(2026, 12, 9, Weekday::Wednesday, 23, 59)), "Yesterday, 23:59");
    assert_eq!(opened_when(now(), at(2026, 12, 9, Weekday::Wednesday, 18, 2)), "Yesterday, 18:02");
    let late = at(2026, 12, 10, Weekday::Thursday, 23, 59);
    assert_eq!(opened_when(late, at(2026, 12, 10, Weekday::Thursday, 0, 0)), "Today, 00:00");
}

// Breaks: a bug when the 7-day window is read as 8 days (7 days back would repeat today's weekday name "Thursday").
#[test]
fn two_to_six_days_back_is_the_weekday_and_seven_back_is_the_date() {
    assert_eq!(opened_when(now(), at(2026, 12, 8, Weekday::Tuesday, 9, 0)), "Tuesday");
    assert_eq!(opened_when(now(), at(2026, 12, 4, Weekday::Friday, 9, 0)), "Friday");
    assert_eq!(opened_when(now(), at(2026, 12, 3, Weekday::Thursday, 9, 0)), "3 Dec");
    assert_eq!(opened_when(now(), at(2026, 12, 2, Weekday::Wednesday, 9, 0)), "2 Dec");
}

// Breaks: a bug when a month name is wrong or off by one, the day gets a leading zero or another year is not shown.
#[test]
fn dates_have_no_leading_zero_and_the_year_only_when_it_is_not_this_year() {
    let names = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov"];
    for (i, name) in names.iter().enumerate() {
        let then = at(2026, i as u8 + 1, 5, Weekday::Monday, 8, 0);
        assert_eq!(opened_when(now(), then), format!("5 {name}"));
    }
    assert_eq!(opened_when(now(), at(2025, 12, 2, Weekday::Tuesday, 8, 0)), "2 Dec 2025");
    assert_eq!(opened_when(now(), at(2026, 12, 25, Weekday::Friday, 8, 0)), "25 Dec");
}

// Breaks: a bug when a later civil day is shown as a negative number of days, or as "Yesterday" / a weekday.
#[test]
fn a_later_civil_day_shows_its_date() {
    assert_eq!(opened_when(now(), at(2026, 12, 11, Weekday::Friday, 8, 0)), "11 Dec");
    assert_eq!(opened_when(now(), at(2027, 1, 2, Weekday::Saturday, 8, 0)), "2 Jan 2027");
}

// Breaks: a bug when the difference is worked out from the day number alone (31 Dec vs 1 Jan reads as -30 days).
#[test]
fn a_years_turn_counts_civil_days() {
    let new_year = at(2027, 1, 1, Weekday::Friday, 9, 0);
    assert_eq!(opened_when(new_year, at(2026, 12, 31, Weekday::Thursday, 22, 0)), "Yesterday, 22:00");
    assert_eq!(opened_when(new_year, at(2026, 12, 26, Weekday::Saturday, 22, 0)), "Saturday");
    assert_eq!(opened_when(new_year, at(2026, 12, 25, Weekday::Friday, 22, 0)), "25 Dec 2026");
}

// Breaks: a bug when every month has 30 days or February has 28 (2024 is a leap year; 2026 is not).
#[test]
fn month_lengths_and_leap_days_are_right() {
    let first_of_march = at(2024, 3, 1, Weekday::Friday, 9, 0);
    assert_eq!(opened_when(first_of_march, at(2024, 2, 29, Weekday::Thursday, 9, 0)), "Yesterday, 09:00");
    assert_eq!(opened_when(first_of_march, at(2024, 2, 28, Weekday::Wednesday, 9, 0)), "Wednesday");
    let plain = at(2026, 3, 1, Weekday::Sunday, 9, 0);
    assert_eq!(opened_when(plain, at(2026, 2, 28, Weekday::Saturday, 9, 0)), "Yesterday, 09:00");
}

// Breaks: a bug when the weekday names are abbreviated or mixed up (the full English name is the word).
#[test]
fn every_weekday_has_its_full_name() {
    // now = Sunday 13 Dec 2026; 2 to 6 days back are Friday 11 .. Monday 7
    let sunday = at(2026, 12, 13, Weekday::Sunday, 12, 0);
    let cases = [
        (11, Weekday::Friday, "Friday"),
        (10, Weekday::Thursday, "Thursday"),
        (9, Weekday::Wednesday, "Wednesday"),
        (8, Weekday::Tuesday, "Tuesday"),
        (7, Weekday::Monday, "Monday"),
    ];
    for (day, weekday, word) in cases {
        assert_eq!(opened_when(sunday, at(2026, 12, day, weekday, 8, 0)), word);
    }
    assert_eq!(opened_when(sunday, at(2026, 12, 12, Weekday::Saturday, 8, 0)), "Yesterday, 08:00");
    assert_eq!(
        opened_when(at(2026, 12, 14, Weekday::Monday, 8, 0), at(2026, 12, 12, Weekday::Saturday, 8, 0)),
        "Saturday"
    );
    assert_eq!(
        opened_when(at(2026, 12, 14, Weekday::Monday, 8, 0), at(2026, 12, 13, Weekday::Sunday, 8, 0)),
        "Yesterday, 08:00"
    );
    assert_eq!(
        opened_when(at(2026, 12, 15, Weekday::Tuesday, 8, 0), at(2026, 12, 13, Weekday::Sunday, 8, 0)),
        "Sunday"
    );
}

// Breaks: a bug when a raw `ErrorKind` text ("timed out") reaches the muted slot, or a fourth reason text appears.
#[test]
fn a_muted_row_has_three_reasons_and_no_fourth() {
    assert_eq!(reason(FolderErrorKind::NotFound), "Folder not found");
    assert_eq!(reason(FolderErrorKind::NotAFolder), "Not a folder");
    assert_eq!(reason(FolderErrorKind::Io(ErrorKind::PermissionDenied)), "No permission");
    assert_eq!(reason(FolderErrorKind::Io(ErrorKind::TimedOut)), "Folder not found");
    assert_eq!(reason(FolderErrorKind::Io(ErrorKind::Other)), "Folder not found");
}

// Breaks: a bug when the line number of the error is not used, or a raw error text replaces the expected words.
#[test]
fn the_list_errors_have_their_reasons() {
    let path = PathBuf::from("/s/recent-projects");
    assert_eq!(list_reason(&RecentError::Format { path: path.clone(), line: 3 }), "line 3 is not valid");
    assert_eq!(list_reason(&RecentError::Format { path: path.clone(), line: 12 }), "line 12 is not valid");
    assert_eq!(list_reason(&RecentError::Lock), "it stayed locked for 2 s");
    let denied = ErrorKind::PermissionDenied;
    assert_eq!(list_reason(&RecentError::Read { path: path.clone(), kind: denied }), "permission denied");
    assert_eq!(list_reason(&RecentError::Write { path, kind: ErrorKind::NotFound }), "entity not found");
}

// Breaks: "Today" or a weekday without its time, a 24-hour span read as a day, or a later time shown as an age.
#[test]
fn the_time_a_file_changed_always_says_the_time_of_day() {
    let cases = [
        (at(2026, 12, 10, Weekday::Thursday, 9, 41), "09:41"),
        (at(2026, 12, 9, Weekday::Wednesday, 18, 2), "Yesterday, 18:02"),
        (at(2026, 12, 8, Weekday::Tuesday, 18, 2), "Tuesday, 18:02"),
        (at(2026, 12, 4, Weekday::Friday, 18, 2), "Friday, 18:02"),
        (at(2026, 12, 3, Weekday::Thursday, 18, 2), "3 Dec, 18:02"),
        (at(2025, 12, 2, Weekday::Tuesday, 18, 2), "2 Dec 2025, 18:02"),
        (at(2026, 12, 10, Weekday::Thursday, 23, 59), "23:59"),
        (at(2026, 12, 11, Weekday::Friday, 0, 0), "11 Dec, 00:00"),
    ];
    for (then, said) in cases {
        assert_eq!(changed_when(now(), then), said, "{then:?}");
    }
    let midnight = at(2026, 12, 10, Weekday::Thursday, 0, 0);
    assert_eq!(changed_when(midnight, at(2026, 12, 9, Weekday::Wednesday, 23, 59)), "Yesterday, 23:59");
}

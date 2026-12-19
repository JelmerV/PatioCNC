//! The journal's calendar and its rotation rule: one file per day, at most [`MAX_BYTES`] and [`MAX_DAYS`] in all. Pure
//! functions of dates and sizes; the GUI lists the folder, asks [`to_delete`] and deletes.

use serde::{Deserialize, Serialize};

/// The most bytes the journal keeps.
pub const MAX_BYTES: u64 = 50 * 1024 * 1024;
/// The most days the journal keeps: a day file this many days old or older goes.
pub const MAX_DAYS: i32 = 90;
/// The extension of a day file.
pub const EXTENSION: &str = "jsonl";

/// 9999-12-31, the last day a journal file name can hold: a later clock reads as this day.
const LAST_DAY: Day = Day(2_932_896);

/// A calendar day (UTC), counted in days since 1970-01-01. Written as the integer `YYYYMMDD`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Day(pub i32);

impl Day {
    /// The day of a time given in seconds since 1970-01-01 UTC.
    pub fn from_unix_secs(secs: u64) -> Day {
        Day((secs / 86_400).min(LAST_DAY.0 as u64) as i32)
    }

    /// The day of a civil date; `None` for a date that does not exist.
    pub fn from_ymd(y: i32, m: u32, d: u32) -> Option<Day> {
        if !(0..=9999).contains(&y) || !(1..=12).contains(&m) || d == 0 || d > days_in_month(y, m) {
            return None;
        }
        // Howard Hinnant's days_from_civil
        let y = if m <= 2 { y - 1 } else { y };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let mp = (m as i32 + 9) % 12;
        let doy = (153 * mp + 2) / 5 + d as i32 - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        Some(Day(era * 146_097 + doe - 719_468))
    }

    /// The civil date of the day: year, month (1–12), day (1–31).
    pub fn ymd(self) -> (i32, u32, u32) {
        // Howard Hinnant's civil_from_days, on a day between year 0 and 9999
        let z = self.0.clamp(-719_528, LAST_DAY.0) + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let y = yoe + era * 400 + i32::from(m <= 2);
        (y, m, d)
    }

    /// `YYYYMMDD` as an integer.
    pub fn compact(self) -> u32 {
        let (y, m, d) = self.ymd();
        (y as u32) * 10_000 + m * 100 + d
    }

    pub fn from_compact(n: u32) -> Option<Day> {
        Day::from_ymd((n / 10_000) as i32, (n / 100) % 100, n % 100)
    }

    /// The day file's name, `YYYY-MM-DD.jsonl` (format it with `to_string`).
    pub fn file_name(self) -> impl std::fmt::Display {
        struct Name(Day);
        impl std::fmt::Display for Name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "{}.{EXTENSION}", self.0)
            }
        }
        Name(self)
    }

    /// The day a day file's name stands for; `None` for any other name (which the journal leaves alone).
    pub fn parse_file_name(name: &str) -> Option<Day> {
        let stem = name.strip_suffix(EXTENSION)?.strip_suffix('.')?;
        let b = stem.as_bytes();
        if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
            return None;
        }
        let num = |s: &str| -> Option<u32> {
            s.bytes()
                .all(|c| c.is_ascii_digit())
                .then(|| s.parse().ok())
                .flatten()
        };
        Day::from_ymd(
            num(&stem[0..4])? as i32,
            num(&stem[5..7])?,
            num(&stem[8..10])?,
        )
    }
}

impl std::fmt::Display for Day {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (y, m, d) = self.ymd();
        write!(f, "{y:04}-{m:02}-{d:02}")
    }
}

impl Serialize for Day {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_u32(self.compact())
    }
}

impl<'de> Deserialize<'de> for Day {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let n = u32::deserialize(d)?;
        Day::from_compact(n).ok_or_else(|| serde::de::Error::custom("not a date"))
    }
}

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The day files to delete, oldest first, given every day file with its size and today's date. A file [`MAX_DAYS`] days
/// old or older goes; then, oldest first, files go until the rest fit in [`MAX_BYTES`]. Today's file is never in the list
/// (it is being written; the writer stops appending once today alone reaches the limit, [`room_today`]). A file dated in
/// the future (a clock that was wrong) counts as today's age: it is kept while the rest fits.
pub fn to_delete(files: &[(Day, u64)], today: Day) -> Vec<Day> {
    to_delete_with(files, today, MAX_DAYS, MAX_BYTES)
}

/// [`to_delete`] with other limits (for tests and the reader).
pub fn to_delete_with(files: &[(Day, u64)], today: Day, max_days: i32, max_bytes: u64) -> Vec<Day> {
    let mut sorted: Vec<(Day, u64)> = files.to_vec();
    sorted.sort_by_key(|(d, _)| *d);
    let mut gone = Vec::new();
    let mut total: u64 = sorted.iter().map(|(_, s)| *s).sum();
    for (day, size) in &sorted {
        if *day == today {
            continue;
        }
        let too_old = today.0.saturating_sub(day.0) >= max_days;
        if too_old || total > max_bytes {
            gone.push(*day);
            total = total.saturating_sub(*size);
        }
    }
    gone
}

/// Whether more may be appended to today's file of `today_bytes`: today alone may never pass [`MAX_BYTES`].
pub fn room_today(today_bytes: u64) -> bool {
    today_bytes < MAX_BYTES
}

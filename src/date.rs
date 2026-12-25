//! Zero-dependency proleptic Gregorian calendar date (`YYYY-MM-DD`), based on Howard Hinnant's
//! deterministic civil calendar algorithm.

use std::fmt;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::{Error, Result};

/// Timezone-naive Gregorian calendar date (ISO 8601 `YYYY-MM-DD`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NaiveDate {
    year: i32,
    month: u8,
    day: u8,
}

impl NaiveDate {
    /// Construct and validate a Gregorian calendar date.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`] if `month` is outside `1..=12` or `day` exceeds the number
    /// of days in that month.
    pub fn from_ymd(year: i32, month: u8, day: u8) -> Result<Self> {
        if !(1..=12).contains(&month) {
            return Err(Error::InvalidInput(format!(
                "invalid month {month} in date {year:04}-{month:02}-{day:02}"
            )));
        }
        let max_day = days_in_month(year, month);
        if day < 1 || day > max_day {
            return Err(Error::InvalidInput(format!(
                "invalid day {day} for {year:04}-{month:02} (expected 1..={max_day})"
            )));
        }
        Ok(Self { year, month, day })
    }

    /// Return the current UTC date.
    #[must_use]
    pub fn today_utc() -> Self {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
        Self::from_unix_timestamp(secs)
    }

    /// Convert a Unix timestamp in seconds (UTC) to a calendar date.
    #[must_use]
    pub fn from_unix_timestamp(secs: i64) -> Self {
        let days = secs.div_euclid(86_400);
        Self::from_unix_days(days)
    }

    /// Convert signed days since `1970-01-01` to a calendar date.
    #[must_use]
    pub fn from_unix_days(z: i64) -> Self {
        // Howard Hinnant's civil_from_days algorithm: pure integer, exact across all Gregorian years
        let z = z + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097; // [0, 146096]
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365; // [0, 399]
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
        let mp = (5 * doy + 2) / 153; // [0, 11]
        let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
        let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
        let year = y + i64::from(m <= 2);
        Self {
            year: i32::try_from(year).unwrap_or(1970),
            month: m as u8,
            day: d as u8,
        }
    }

    /// Convert to signed days since `1970-01-01`.
    #[must_use]
    pub const fn to_unix_days(self) -> i64 {
        let y = self.year as i64 - if self.month <= 2 { 1 } else { 0 };
        let era = y.div_euclid(400);
        let yoe = y - era * 400; // [0, 399]
        let m = self.month as i64;
        let d = self.day as i64;
        let mp = if m > 2 { m - 3 } else { m + 9 };
        let doy = (153 * mp + 2) / 5 + d - 1; // [0, 365]
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy; // [0, 146096]
        era * 146_097 + doe - 719_468
    }

    /// Offset by the given number of days (positive forward, negative backward).
    #[must_use]
    pub fn add_days(self, delta: i64) -> Self {
        Self::from_unix_days(self.to_unix_days() + delta)
    }

    /// Return the signed day difference (`self - other`).
    #[must_use]
    pub const fn days_since(self, other: Self) -> i64 {
        self.to_unix_days() - other.to_unix_days()
    }

    /// Parse a date from the leading prefix of an ISO 8601 date or timestamp (e.g., `2026-12-26`
    /// or `2026-12-26T08:00:00Z`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`] if the first 10 bytes do not form a valid `YYYY-MM-DD` date.
    pub fn parse_iso_prefix(input: &str) -> Result<Self> {
        let trimmed = input.trim();
        let date_part = trimmed.get(..10).ok_or_else(|| {
            Error::InvalidInput(format!(
                "date string too short (expected YYYY-MM-DD): {trimmed}"
            ))
        })?;
        date_part.parse()
    }

    /// Format as a year-month X-axis label (`YYYY-MM`).
    #[must_use]
    pub fn format_ym(self) -> String {
        format!("{:04}-{:02}", self.year, self.month)
    }

    /// Return the year.
    #[must_use]
    pub const fn year(self) -> i32 {
        self.year
    }

    /// Return the month (`1..=12`).
    #[must_use]
    pub const fn month(self) -> u8 {
        self.month
    }

    /// Return the day of month (`1..=31`).
    #[must_use]
    pub const fn day(self) -> u8 {
        self.day
    }
}

/// Return whether `year` is a leap year in the Gregorian calendar.
#[must_use]
const fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

/// Return the number of days in the given year and month.
#[must_use]
const fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

impl fmt::Display for NaiveDate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl FromStr for NaiveDate {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        let bytes = s.as_bytes();
        if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
            return Err(Error::InvalidInput(format!(
                "expected YYYY-MM-DD date, got '{s}'"
            )));
        }
        let year: i32 = s[0..4]
            .parse()
            .map_err(|_| Error::InvalidInput(format!("invalid year in date '{s}'")))?;
        let month: u8 = s[5..7]
            .parse()
            .map_err(|_| Error::InvalidInput(format!("invalid month in date '{s}'")))?;
        let day: u8 = s[8..10]
            .parse()
            .map_err(|_| Error::InvalidInput(format!("invalid day in date '{s}'")))?;
        Self::from_ymd(year, month, day)
    }
}

impl Serialize for NaiveDate {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for NaiveDate {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        raw.parse().map_err(serde::de::Error::custom)
    }
}

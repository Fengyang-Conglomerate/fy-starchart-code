//! Zero-dependency Gregorian calendar date engine (`YYYY-MM-DD`, supporting `0000-01-01` through `9999-12-31`), based on Howard Hinnant's deterministic civil date algorithm.
//!
//! # Examples
//!
//! ```
//! use fy_starchart::date::NaiveDate;
//!
//! let d = NaiveDate::parse_iso_prefix("2026-12-26T08:00:00Z").unwrap();
//! assert_eq!(d.format_ym(), "2026-12");
//! assert_eq!(d.format_md(), "12-26");
//! assert_eq!(d.add_days(6).to_string(), "2027-01-01");
//! ```

use std::fmt;
use std::str::FromStr;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::{Error, Result};

/// Minimum supported Gregorian year (lossless round-trip with 4-digit ISO 8601 years).
pub const MIN_YEAR: i32 = 0;
/// Maximum supported Gregorian year (lossless round-trip with 4-digit ISO 8601 years).
pub const MAX_YEAR: i32 = 9999;

/// Signed days since `1970-01-01` corresponding to `0000-01-01`.
const MIN_UNIX_DAYS: i64 = -719_528;
/// Signed days since `1970-01-01` corresponding to `9999-12-31`.
const MAX_UNIX_DAYS: i64 = 2_932_896;

/// Timezone-naive Gregorian calendar date (ISO 8601 `YYYY-MM-DD`, year range `0..=9999`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NaiveDate {
    year: i32,
    month: u8,
    day: u8,
}

impl NaiveDate {
    /// Constructs and validates a Gregorian calendar date (year restricted to `0..=9999`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`] if `year` is outside `0..=9999`, `month` is outside `1..=12`, or `day` exceeds the number of days in that month.
    pub fn from_ymd(year: i32, month: u8, day: u8) -> Result<Self> {
        if !(MIN_YEAR..=MAX_YEAR).contains(&year) {
            return Err(Error::InvalidInput(format!(
                "year {year} out of supported range {MIN_YEAR}..={MAX_YEAR}"
            )));
        }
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

    /// Returns the current UTC date.
    #[must_use]
    pub fn today_utc() -> Self {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
        Self::from_unix_timestamp(secs)
    }

    /// Converts a Unix timestamp in seconds (UTC) to a calendar date (saturates to `0000-01-01..=9999-12-31` without overflowing).
    #[must_use]
    pub fn from_unix_timestamp(secs: i64) -> Self {
        let days = secs.div_euclid(86_400);
        Self::from_unix_days(days)
    }

    /// Converts signed days since `1970-01-01` to a calendar date (clamped to `0000-01-01..=9999-12-31`).
    #[must_use]
    pub fn from_unix_days(z: i64) -> Self {
        // Clamp to the day range of 0000-01-01..=9999-12-31 so subsequent integer civil-date arithmetic never overflows
        let clamped = z.clamp(MIN_UNIX_DAYS, MAX_UNIX_DAYS);
        // Howard Hinnant's civil_from_days algorithm: pure integer, exact
        let z = clamped + 719_468;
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

    /// Converts this date to signed days since `1970-01-01`.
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

    /// Shifts this date by `delta` days (positive moves forward, negative moves backward; saturates to avoid overflow).
    #[must_use]
    pub fn add_days(self, delta: i64) -> Self {
        Self::from_unix_days(self.to_unix_days().saturating_add(delta))
    }

    /// Returns the signed day difference (`self - other`).
    #[must_use]
    pub const fn days_since(self, other: Self) -> i64 {
        self.to_unix_days().saturating_sub(other.to_unix_days())
    }

    /// Extracts a date from an ISO 8601 date or timestamp prefix (e.g. `2026-12-26` or `2026-12-26T08:00:00Z`).
    ///
    /// If a time suffix follows the date, byte 11 must be `T`, `t`, or space `' '`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidInput`] if the first 10 bytes are not a valid `YYYY-MM-DD` date or the trailing separator is invalid.
    pub fn parse_iso_prefix(input: &str) -> Result<Self> {
        let trimmed = input.trim();
        let date_part = trimmed.get(..10).ok_or_else(|| {
            Error::InvalidInput(format!(
                "date string too short (expected YYYY-MM-DD): {trimmed}"
            ))
        })?;
        if let Some(&sep) = trimmed.as_bytes().get(10)
            && !matches!(sep, b'T' | b't' | b' ')
        {
            return Err(Error::InvalidInput(format!(
                "invalid ISO timestamp separator after date in '{trimmed}'"
            )));
        }
        date_part.parse()
    }

    /// Formats this date as an X-axis year-month label (`YYYY-MM`).
    #[must_use]
    pub fn format_ym(self) -> String {
        format!("{:04}-{:02}", self.year, self.month)
    }

    /// Formats this date as a short-span X-axis month-day label (`MM-DD`).
    #[must_use]
    pub fn format_md(self) -> String {
        format!("{:02}-{:02}", self.month, self.day)
    }

    /// Returns the calendar year (`0..=9999`).
    #[must_use]
    pub const fn year(self) -> i32 {
        self.year
    }

    /// Returns the month (`1..=12`).
    #[must_use]
    pub const fn month(self) -> u8 {
        self.month
    }

    /// Returns the day of month (`1..=31`).
    #[must_use]
    pub const fn day(self) -> u8 {
        self.day
    }
}

/// Returns `true` if `year` is a Gregorian leap year.
#[must_use]
const fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

/// Returns the number of days in the given Gregorian year and month.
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
        if bytes.len() != 10
            || bytes[4] != b'-'
            || bytes[7] != b'-'
            || !bytes[0..4].iter().all(u8::is_ascii_digit)
            || !bytes[5..7].iter().all(u8::is_ascii_digit)
            || !bytes[8..10].iter().all(u8::is_ascii_digit)
        {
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

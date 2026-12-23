use std::fmt;

/// A point in time as the document writes it: RFC 3339 in UTC with `Z`, such as
/// `2026-12-23T09:30:00Z`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Timestamp(String);

/// The text is not an RFC 3339 UTC time in the form the document uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidTimestamp;

impl fmt::Display for InvalidTimestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not an RFC 3339 UTC time such as 2026-12-23T09:30:00Z")
    }
}

impl std::error::Error for InvalidTimestamp {}

impl Timestamp {
    /// Reads a time in seconds. Fractions and offsets are refused, and so are numbers outside the
    /// calendar and the clock, such as February 30 or 24:00.
    ///
    /// This checks the form, not whether the moment existed: the leap second 23:59:60 is taken on
    /// any date.
    pub fn parse(text: &str) -> Result<Self, InvalidTimestamp> {
        if whole_seconds(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(InvalidTimestamp)
        }
    }

    /// Like [`Self::parse`], and also takes a fraction of a second.
    pub(crate) fn parse_with_fraction(text: &str) -> Result<Self, InvalidTimestamp> {
        let Some((whole, fraction)) = text.split_once('.') else {
            return Self::parse(text);
        };
        let digits = fraction.strip_suffix('Z').ok_or(InvalidTimestamp)?;
        let valid = !digits.is_empty()
            && digits.bytes().all(|b| b.is_ascii_digit())
            && whole_seconds(&format!("{whole}Z"));
        if valid {
            Ok(Self(text.to_owned()))
        } else {
            Err(InvalidTimestamp)
        }
    }

    /// The time this many seconds after 1970-01-01T00:00:00Z. Refuses years after 9999.
    pub fn from_unix_seconds(seconds: u64) -> Result<Self, InvalidTimestamp> {
        const DAY: u64 = 86_400;
        // 9999-12-31T23:59:59Z
        if seconds > 253_402_300_799 {
            return Err(InvalidTimestamp);
        }
        let (mut days, rest) = (seconds / DAY, seconds % DAY);
        let mut year = 1970;
        while days >= days_in_year(year) {
            days -= days_in_year(year);
            year += 1;
        }
        let mut month = 1;
        while days >= days_in_month(year, month) {
            days -= days_in_month(year, month);
            month += 1;
        }
        Ok(Self(format!(
            "{year:04}-{month:02}-{:02}T{:02}:{:02}:{:02}Z",
            days + 1,
            rest / 3600,
            rest / 60 % 60,
            rest % 60
        )))
    }

    /// The text written in a document.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn leap(year: u64) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

fn days_in_year(year: u64) -> u64 {
    if leap(year) { 366 } else { 365 }
}

fn days_in_month(year: u64, month: u64) -> u64 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if leap(year) => 29,
        2 => 28,
        _ => 31,
    }
}

fn whole_seconds(text: &str) -> bool {
    const SHAPE: &[u8] = b"0000-00-00T00:00:00Z";
    let shaped = text.len() == SHAPE.len()
        && text.bytes().zip(SHAPE).all(|(b, s)| match s {
            b'0' => b.is_ascii_digit(),
            _ => b == *s,
        });
    if !shaped {
        return false;
    }
    let mut numbers = text
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse::<u64>().ok());
    let mut next = || numbers.next().unwrap_or(u64::MAX);
    let (year, month, day, hour, minute, second) = (next(), next(), next(), next(), next(), next());
    (1..=12).contains(&month)
        && (1..=days_in_month(year, month)).contains(&day)
        && hour < 24
        && minute < 60
        // A leap second. Which days had one is not checked.
        && (second < 60 || (second == 60 && hour == 23 && minute == 59))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_utc_in_seconds() {
        for ok in [
            "2026-12-23T09:30:00Z",
            "2024-02-29T23:59:59Z",
            "2016-12-31T23:59:60Z",
            "2026-12-23T23:59:60Z",
        ] {
            assert_eq!(Timestamp::parse(ok).unwrap().as_str(), ok);
        }
        for bad in [
            "",
            "2026-12-23",
            "2026-12-23T09:30:00",
            "2026-12-23t09:30:00z",
            "2026-12-23T09:30:00+00:00",
            "2026-12-23T09:30:00.5Z",
            "2026-02-29T00:00:00Z",
            "2026-13-01T00:00:00Z",
            "2026-00-01T00:00:00Z",
            "2026-01-01T24:00:00Z",
            "2026-01-01T00:60:00Z",
            "2026-01-01T00:00:60Z",
        ] {
            assert_eq!(Timestamp::parse(bad), Err(InvalidTimestamp), "{bad}");
        }
    }

    #[test]
    fn a_fraction_is_taken_only_where_allowed() {
        assert!(Timestamp::parse_with_fraction("2026-12-23T09:30:00.125Z").is_ok());
        assert!(Timestamp::parse_with_fraction("2026-12-23T09:30:00Z").is_ok());
        for bad in [
            "2026-12-23T09:30:00.Z",
            "2026-12-23T09:30:00.1",
            "2026-12-23T09:30:00.xZ",
        ] {
            assert!(Timestamp::parse_with_fraction(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn converts_unix_seconds() {
        for (seconds, text) in [
            (0, "1970-01-01T00:00:00Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (1_798_018_200, "2026-12-23T09:30:00Z"),
            (253_402_300_799, "9999-12-31T23:59:59Z"),
        ] {
            let time = Timestamp::from_unix_seconds(seconds).unwrap();
            assert_eq!(time.as_str(), text);
            assert!(Timestamp::parse(text).is_ok());
        }
        assert!(Timestamp::from_unix_seconds(253_402_300_800).is_err());
    }
}

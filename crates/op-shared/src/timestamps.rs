//! RFC 3339 timestamp representation matching the SDK's wire format.
//!
//! The core emits timestamps with nanosecond precision and the Python SDK
//! truncates them to microseconds when parsing (`parse_rfc3339`). We preserve the
//! original string and expose the truncated form for round-trip equality.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// An RFC 3339 timestamp as emitted by the SDK core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateTime {
    raw: String,
    micros: Option<Micros>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Micros {
    year: i32,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
    nanos: u32,
}

impl DateTime {
    /// Parse an RFC 3339 timestamp, truncating fractional seconds to microseconds.
    ///
    /// # Errors
    ///
    /// Returns an error message when the input does not match the accepted shapes
    /// `%Y-%m-%dT%H:%M:%SZ` or `%Y-%m-%dT%H:%M:%S.%fZ`.
    pub fn parse(value: &str) -> Result<Self, String> {
        let micros = truncate(value).and_then(parse_parts);
        if micros.is_none() {
            return Err(format!("Invalid RFC 3339 date format: {value}"));
        }
        Ok(Self {
            raw: value.to_string(),
            micros,
        })
    }

    /// The original string as received from the core.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.raw
    }

    /// Truncated microsecond components `(year, month, day, hour, minute, second, nanos)`.
    #[must_use]
    pub fn micros(&self) -> Option<(i32, u8, u8, u8, u8, u8, u32)> {
        self.micros
            .map(|m| (m.year, m.month, m.day, m.hour, m.minute, m.second, m.nanos))
    }
}

fn truncate(value: &str) -> Option<String> {
    let (whole, dot, fraction) = split_fraction(value)?;
    if !dot {
        return Some(value.to_string());
    }
    let digits = &fraction[..fraction.len().checked_sub(1)?];
    if digits.len() > 6 && digits.bytes().all(|b| b.is_ascii_digit()) {
        Some(format!("{whole}.{}Z", &digits[..6]))
    } else {
        Some(value.to_string())
    }
}

fn split_fraction(value: &str) -> Option<(&str, bool, &str)> {
    if let Some((whole, fraction)) = value.split_once('.') {
        if !fraction.ends_with('Z') {
            return None;
        }
        return Some((whole, true, fraction));
    }
    Some((value, false, ""))
}

fn parse_parts(value: String) -> Option<Micros> {
    // Accepted: YYYY-MM-DDTHH:MM:SS[.ffffff]Z
    let body = value.strip_suffix('Z')?;
    let (date, time) = body.split_once('T')?;
    let mut date_parts = date.split('-');
    let year: i32 = date_parts.next()?.parse().ok()?;
    let month: u8 = date_parts.next()?.parse().ok()?;
    let day: u8 = date_parts.next()?.parse().ok()?;
    if date_parts.next().is_some() {
        return None;
    }
    let (hms, frac) = match time.split_once('.') {
        Some((hms, frac)) => (hms, Some(frac)),
        None => (time, None),
    };
    let mut time_parts = hms.split(':');
    let hour: u8 = time_parts.next()?.parse().ok()?;
    let minute: u8 = time_parts.next()?.parse().ok()?;
    let second: u8 = time_parts.next()?.parse().ok()?;
    if time_parts.next().is_some() {
        return None;
    }
    let nanos = match frac {
        None => 0,
        Some(frac) => {
            let mut padded = frac.to_string();
            if frac.is_empty() || padded.len() > 6 {
                return None;
            }
            while padded.len() < 6 {
                padded.push('0');
            }
            padded.parse::<u32>().ok()? * 1000
        }
    };
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    Some(Micros {
        year,
        month,
        day,
        hour,
        minute,
        second,
        nanos,
    })
}

impl Serialize for DateTime {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.raw)
    }
}

impl<'de> Deserialize<'de> for DateTime {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        DateTime::parse(&raw).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncates_to_microseconds() {
        let dt = DateTime::parse("2026-12-01T16:15:12.312063177Z").unwrap();
        assert_eq!(dt.micros(), Some((2026, 12, 1, 16, 15, 12, 312_063_000)));
    }

    #[test]
    fn keeps_original_string() {
        let raw = "2026-11-20T23:35:19.0753278Z";
        let dt = DateTime::parse(raw).unwrap();
        assert_eq!(dt.as_str(), raw);
        assert_eq!(dt.micros(), Some((2026, 11, 20, 23, 35, 19, 75_327_000)));
    }

    #[test]
    fn rejects_bad_input() {
        assert!(DateTime::parse("2026-13-20T22:12:03.791765794Z").is_err());
    }
}

//! Minimal ISO-8601 datetime parsing/formatting mirroring Python's `datetime.fromisoformat`,
//! `datetime.now(timezone.utc)` and `strftime("%Y-%m-%dT%H:%M:%SZ")`.

use std::time::{SystemTime, UNIX_EPOCH};

/// An aware instant: UTC epoch seconds plus the fixed-offset timezone of the source value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParsedNow {
    /// UTC seconds since 1970-01-01T00:00:00Z (may carry a fractional part).
    pub epoch: f64,
    /// Fixed offset east of UTC in seconds (0 for UTC / a naive input treated as UTC).
    pub offset_secs: i32,
}

fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(y) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

pub fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

/// Days since 1970-01-01 for a proleptic Gregorian civil date (Howard Hinnant's algorithm).
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Inverse of `days_from_civil`.
pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

fn parse_digits(bytes: &[u8], start: usize, count: usize) -> Option<i64> {
    if start + count > bytes.len() {
        return None;
    }
    let mut value: i64 = 0;
    for &b in &bytes[start..start + count] {
        if !b.is_ascii_digit() {
            return None;
        }
        value = value * 10 + (b - b'0') as i64;
    }
    Some(value)
}

/// Parsed civil components: (year, month, day, hour, minute, second, microseconds, offset seconds).
struct CivilTime {
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
    micros: f64,
    offset: i32,
}

/// Error returned for input that Python's `datetime.fromisoformat` would reject with `ValueError`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IsoError;

fn parse_iso(text: &str) -> Result<CivilTime, IsoError> {
    // Python: datetime.fromisoformat(text.replace("Z", "+00:00"))
    let replaced = text.replace('Z', "+00:00");
    let bytes = replaced.as_bytes();
    if bytes.len() < 8 {
        return Err(IsoError);
    }
    let mut pos: usize;
    // date: YYYY-MM-DD or YYYYMMDD
    let (year, month, day);
    if bytes.len() >= 10 && bytes[4] == b'-' && bytes[7] == b'-' {
        year = parse_digits(bytes, 0, 4).ok_or(IsoError)?;
        month = parse_digits(bytes, 5, 2).ok_or(IsoError)?;
        day = parse_digits(bytes, 8, 2).ok_or(IsoError)?;
        pos = 10;
    } else if bytes.len() >= 8 && bytes[..8].iter().all(|b| b.is_ascii_digit()) {
        year = parse_digits(bytes, 0, 4).ok_or(IsoError)?;
        month = parse_digits(bytes, 4, 2).ok_or(IsoError)?;
        day = parse_digits(bytes, 6, 2).ok_or(IsoError)?;
        pos = 8;
    } else {
        return Err(IsoError);
    }
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) {
        return Err(IsoError);
    }
    if day < 1 || day > days_in_month(year, month) {
        return Err(IsoError);
    }
    let mut hour = 0i64;
    let mut minute = 0i64;
    let mut second = 0i64;
    let mut micros = 0f64;
    let mut offset = 0i32;
    if pos < bytes.len() {
        if bytes[pos].is_ascii_digit() {
            // basic time HH[MM[SS[.f]]] right after the date
            hour = parse_digits(bytes, pos, 2).ok_or(IsoError)?;
            pos += 2;
            if pos + 2 <= bytes.len() && bytes[pos].is_ascii_digit() {
                minute = parse_digits(bytes, pos, 2).ok_or(IsoError)?;
                pos += 2;
            }
            if pos + 2 <= bytes.len() && bytes[pos].is_ascii_digit() {
                second = parse_digits(bytes, pos, 2).ok_or(IsoError)?;
                pos += 2;
            }
        } else {
            // one separator character (T, space, etc.), then extended time
            pos += 1;
            if pos >= bytes.len() || !bytes[pos].is_ascii_digit() {
                return Err(IsoError);
            }
            hour = parse_digits(bytes, pos, 2).ok_or(IsoError)?;
            pos += 2;
            if pos < bytes.len() && bytes[pos] == b':' {
                minute = parse_digits(bytes, pos + 1, 2).ok_or(IsoError)?;
                pos += 3;
                if pos < bytes.len() && bytes[pos] == b':' {
                    second = parse_digits(bytes, pos + 1, 2).ok_or(IsoError)?;
                    pos += 3;
                }
            } else if pos + 2 <= bytes.len() && bytes[pos].is_ascii_digit() {
                minute = parse_digits(bytes, pos, 2).ok_or(IsoError)?;
                pos += 2;
                if pos + 2 <= bytes.len() && bytes[pos].is_ascii_digit() {
                    second = parse_digits(bytes, pos, 2).ok_or(IsoError)?;
                    pos += 2;
                }
            }
        }
        // fractional seconds
        if pos < bytes.len() && (bytes[pos] == b'.' || bytes[pos] == b',') {
            pos += 1;
            let start = pos;
            while pos < bytes.len() && bytes[pos].is_ascii_digit() {
                pos += 1;
            }
            if pos == start {
                return Err(IsoError);
            }
            let frac = &replaced[start..pos];
            let mut scale = 0.1f64;
            for ch in frac.chars().take(6) {
                micros += (ch as u8 - b'0') as f64 * scale;
                scale /= 10.0;
            }
        }
        // timezone suffix
        if pos < bytes.len() {
            let sign_byte = bytes[pos];
            if sign_byte != b'+' && sign_byte != b'-' {
                return Err(IsoError);
            }
            let sign: i32 = if sign_byte == b'+' { 1 } else { -1 };
            pos += 1;
            let oh = parse_digits(bytes, pos, 2).ok_or(IsoError)? as i32;
            pos += 2;
            let mut om = 0i32;
            let mut os = 0i32;
            if pos < bytes.len() {
                if bytes[pos] == b':' {
                    om = parse_digits(bytes, pos + 1, 2).ok_or(IsoError)? as i32;
                    pos += 3;
                    if pos < bytes.len() && bytes[pos] == b':' {
                        os = parse_digits(bytes, pos + 1, 2).ok_or(IsoError)? as i32;
                        pos += 3;
                    }
                } else if pos + 2 <= bytes.len() && bytes[pos].is_ascii_digit() {
                    om = parse_digits(bytes, pos, 2).ok_or(IsoError)? as i32;
                    pos += 2;
                }
            }
            // optional fractional seconds on the offset
            if pos < bytes.len() && bytes[pos] == b'.' {
                pos += 1;
                while pos < bytes.len() && bytes[pos].is_ascii_digit() {
                    pos += 1;
                }
            }
            if pos != bytes.len() {
                return Err(IsoError);
            }
            if oh > 24 || om > 59 || os > 59 || (oh == 24 && (om > 0 || os > 0)) {
                return Err(IsoError);
            }
            offset = sign * (oh * 3600 + om * 60 + os);
        }
    }
    if hour > 23 || minute > 59 || second > 59 {
        return Err(IsoError);
    }
    Ok(CivilTime {
        year,
        month,
        day,
        hour,
        minute,
        second,
        micros,
        offset,
    })
}

/// Parse an ISO-8601 datetime like Python's `datetime.fromisoformat(text.replace("Z", "+00:00"))`,
/// treating a naive value as UTC (as `_parse_now` does).
pub fn parse_iso_datetime(text: &str) -> Result<ParsedNow, IsoError> {
    let civil = parse_iso(text)?;
    let days = days_from_civil(civil.year, civil.month, civil.day);
    let local_secs = days * 86400 + civil.hour * 3600 + civil.minute * 60 + civil.second;
    let epoch = (local_secs - civil.offset as i64) as f64 + civil.micros;
    Ok(ParsedNow {
        epoch,
        offset_secs: civil.offset,
    })
}

/// Current time as an aware UTC instant (`datetime.now(timezone.utc)`).
pub fn now_utc() -> ParsedNow {
    let epoch = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs() as f64 + d.subsec_nanos() as f64 / 1e9,
        Err(e) => -(e.duration().as_secs() as f64 + e.duration().subsec_nanos() as f64 / 1e9),
    };
    ParsedNow {
        epoch,
        offset_secs: 0,
    }
}

fn format_offset(offset_secs: i32) -> String {
    let sign = if offset_secs < 0 { '-' } else { '+' };
    let abs = offset_secs.unsigned_abs();
    let h = abs / 3600;
    let m = (abs % 3600) / 60;
    let s = abs % 60;
    if s != 0 {
        format!("{}{:02}:{:02}:{:02}", sign, h, m, s)
    } else {
        format!("{}{:02}:{:02}", sign, h, m)
    }
}

impl ParsedNow {
    /// Python `dt.isoformat(timespec="seconds")` for an aware datetime with a fixed offset.
    pub fn isoformat_seconds(&self) -> String {
        let local = (self.epoch + self.offset_secs as f64).floor() as i64;
        let days = local.div_euclid(86400);
        let sod = local.rem_euclid(86400);
        let (y, m, d) = civil_from_days(days);
        let hh = sod / 3600;
        let mm = (sod % 3600) / 60;
        let ss = sod % 60;
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{}",
            y,
            m,
            d,
            hh,
            mm,
            ss,
            format_offset(self.offset_secs)
        )
    }
}

/// Python `datetime.fromtimestamp(epoch, tz=timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")`.
pub fn iso_utc_z(epoch: f64) -> String {
    let secs = epoch.floor() as i64;
    let days = secs.div_euclid(86400);
    let sod = secs.rem_euclid(86400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        y,
        m,
        d,
        sod / 3600,
        (sod % 3600) / 60,
        sod % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_offset_and_utc_forms() {
        let p = parse_iso_datetime("2026-12-30T04:00:00+09:00").unwrap();
        assert_eq!(p.offset_secs, 9 * 3600);
        assert_eq!(p.epoch, 1798570800.0);
        assert_eq!(p.isoformat_seconds(), "2026-12-30T04:00:00+09:00");

        let p = parse_iso_datetime("2026-12-29T19:00:00Z").unwrap();
        assert_eq!(p.offset_secs, 0);
        assert_eq!(p.epoch, 1798570800.0);
        assert_eq!(p.isoformat_seconds(), "2026-12-29T19:00:00+00:00");

        let p = parse_iso_datetime("2026-12-30T04:00:00").unwrap();
        assert_eq!(p.offset_secs, 0);
        assert_eq!(p.isoformat_seconds(), "2026-12-30T04:00:00+00:00");

        let p = parse_iso_datetime("2026-12-30 04:00").unwrap();
        assert_eq!(p.epoch, 1798603200.0);

        let p = parse_iso_datetime("20261230T040000+0900").unwrap();
        assert_eq!(p.epoch, 1798570800.0);
        assert_eq!(p.offset_secs, 9 * 3600);

        let p = parse_iso_datetime("2026-12-30").unwrap();
        assert_eq!(p.epoch, days_from_civil(2026, 12, 30) as f64 * 86400.0);
    }

    #[test]
    fn parses_fractional_seconds_and_negative_offsets() {
        let p = parse_iso_datetime("2026-12-30T04:00:00.500-05:30").unwrap();
        assert_eq!(p.offset_secs, -(5 * 3600 + 30 * 60));
        assert_eq!(p.isoformat_seconds(), "2026-12-30T04:00:00-05:30");
        assert_eq!(p.epoch, 1798623000.5);
    }

    #[test]
    fn rejects_invalid_values() {
        for bad in [
            "not-a-date",
            "2026-13-01",
            "2026-02-30T00:00:00",
            "2025-02-29T00:00:00",
            "2026-12-30T25:00:00",
            "2026-12-30T04:60:00",
            "2026-12-30T04:00:00+25:00",
            "2026-12-30T04:00:00Zextra",
            "",
        ] {
            assert!(parse_iso_datetime(bad).is_err(), "{bad}");
        }
        assert!(parse_iso_datetime("2024-02-29T00:00:00").is_ok());
    }

    #[test]
    fn iso_utc_z_formatting() {
        assert_eq!(iso_utc_z(1798570800.0), "2026-12-29T19:00:00Z");
        assert_eq!(iso_utc_z(0.0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_utc_z(1798598400.75), "2026-12-30T02:40:00Z");
    }

    #[test]
    fn days_roundtrip() {
        for (y, m, d) in [
            (1970, 1, 1),
            (2000, 2, 29),
            (2026, 12, 30),
            (1969, 12, 31),
            (2100, 3, 1),
        ] {
            let z = days_from_civil(y, m, d);
            assert_eq!(civil_from_days(z), (y, m, d));
        }
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert!(is_leap(2024) && !is_leap(2026) && !is_leap(2100) && is_leap(2000));
    }

    #[test]
    fn now_utc_is_aware_with_zero_offset() {
        let n = now_utc();
        assert_eq!(n.offset_secs, 0);
        assert!(n.epoch > 1_700_000_000.0);
        assert!(n.isoformat_seconds().ends_with("+00:00"));
    }
}

//! UTC timestamps in RFC 3339 form, without a date library.

use std::time::{SystemTime, UNIX_EPOCH};

/// `2026-11-07T14:05:09.123Z` for `millis` since the Unix epoch.
pub fn iso(millis: i64) -> String {
    let (days, rest) = (millis.div_euclid(86_400_000), millis.rem_euclid(86_400_000));
    let (year, month, day) = civil(days);
    let (hour, minute, second, milli) = (rest / 3_600_000, rest / 60_000 % 60, rest / 1000 % 60, rest % 1000);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{milli:03}Z")
}

static FIXED_NOW: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// Pins [`now_millis`] for tests whose output depends on the time (relative dates); `None` lets
/// the clock run again.
pub fn set_fixed_now(millis: Option<i64>) {
    FIXED_NOW.store(millis.unwrap_or(0), std::sync::atomic::Ordering::Relaxed);
}

pub fn now_millis() -> i64 {
    match FIXED_NOW.load(std::sync::atomic::Ordering::Relaxed) {
        0 => SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0),
        fixed => fixed,
    }
}
pub fn now_iso() -> String {
    iso(now_millis())
}

/// Milliseconds since the epoch for `YYYY-MM-DDTHH:MM:SS(.fff)Z`; `None` for anything else.
pub fn parse_iso(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() < 20 || !text.ends_with('Z') || bytes[4] != b'-' || bytes[7] != b'-' || bytes[10] != b'T' || bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let fraction = &text[19..text.len() - 1];
    let millis = if fraction.is_empty() {
        0
    } else {
        let digits = fraction.strip_prefix('.')?;
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        format!("{:0<3}", &digits[..digits.len().min(3)]).parse::<i64>().ok()?
    };
    Some(days_from_civil(year, month, day) * 86_400_000 + hour * 3_600_000 + minute * 60_000 + second * 1000 + millis)
}

/// Milliseconds since the epoch of a strict ISO date as Git prints it (`%aI`): `Z` or a
/// `±HH:MM` offset.
pub fn parse_git_date(text: &str) -> Option<i64> {
    if text.ends_with('Z') {
        return parse_iso(text);
    }
    let split = text.len().checked_sub(6)?;
    let (base, offset) = text.split_at(split);
    let sign = match offset.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    if offset.as_bytes().get(3) != Some(&b':') {
        return None;
    }
    let hours: i64 = offset.get(1..3)?.parse().ok()?;
    let minutes: i64 = offset.get(4..6)?.parse().ok()?;
    Some(parse_iso(&format!("{base}Z"))? - sign * (hours * 3_600_000 + minutes * 60_000))
}

// Howard Hinnant's civil-from-days and days-from-civil algorithms.
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year.rem_euclid(400);
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_dates_with_offsets() {
        assert_eq!(parse_git_date("2026-11-08T07:00:00+07:00"), parse_iso("2026-11-08T00:00:00Z"));
        assert_eq!(parse_git_date("2026-11-07T19:30:00-04:30"), parse_iso("2026-11-08T00:00:00Z"));
        assert_eq!(parse_git_date("2026-11-08T00:00:00Z"), parse_iso("2026-11-08T00:00:00Z"));
        assert_eq!(parse_git_date("2026-11-08"), None);
    }
    #[test]
    fn round_trips_dates() {
        assert_eq!(iso(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso(1_794_061_509_123), "2026-11-07T14:25:09.123Z");
        assert_eq!(parse_iso("2026-11-07T14:25:09.123Z"), Some(1_794_061_509_123));
        assert_eq!(parse_iso("2024-02-29T00:00:00Z").map(iso).as_deref(), Some("2024-02-29T00:00:00.000Z"));
        assert_eq!(parse_iso("yesterday"), None);
    }
}

//! Dates in queries: absolute (`2026-12-01`, `"2026-12-01 14:30"`), relative to now (`-7d`, `2w`)
//! and functions (`startOfWeek(-1)`). All in UTC; weeks start on Monday.

use chrono::{DateTime, Datelike, Duration, Months, NaiveDate, NaiveDateTime, TimeZone, Utc};

/// A point in time, or a whole day when only a date was written (`due = 2026-12-01` means
/// that day, not its midnight).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    At(DateTime<Utc>),
    Day(DateTime<Utc>),
}

impl When {
    pub fn start(self) -> DateTime<Utc> {
        match self {
            When::At(t) | When::Day(t) => t,
        }
    }

    /// The first instant after the value: the next day for a day, the instant itself otherwise.
    pub fn end(self) -> DateTime<Utc> {
        match self {
            When::At(t) => t,
            When::Day(t) => t + Duration::days(1),
        }
    }
}

/// `-7d`, `+2w`, `3h`: an amount and a unit (y, M, w, d, h, m).
fn relative(s: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let (n, unit) = offset(s, None)?;
    shift(now, n, unit)
}

fn offset(s: &str, default_unit: Option<char>) -> Option<(i64, char)> {
    let s = s.trim();
    let (sign, rest) = match s.strip_prefix('-') {
        Some(r) => (-1, r),
        None => (1, s.strip_prefix('+').unwrap_or(s)),
    };
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() || digits.len() > 6 {
        return None;
    }
    let unit_part = &rest[digits.len()..];
    let unit = match (unit_part, default_unit) {
        ("", Some(u)) => u,
        (u, _) if u.chars().count() == 1 => u.chars().next().unwrap(),
        _ => return None,
    };
    if !matches!(unit, 'y' | 'M' | 'w' | 'd' | 'h' | 'm') {
        return None;
    }
    Some((sign * digits.parse::<i64>().ok()?, unit))
}

fn shift(t: DateTime<Utc>, n: i64, unit: char) -> Option<DateTime<Utc>> {
    let months = |m: i64| {
        let abs = Months::new(u32::try_from(m.unsigned_abs()).ok()?);
        if m >= 0 {
            t.checked_add_months(abs)
        } else {
            t.checked_sub_months(abs)
        }
    };
    match unit {
        'y' => months(n.checked_mul(12)?),
        'M' => months(n),
        'w' => t.checked_add_signed(Duration::try_weeks(n)?),
        'd' => t.checked_add_signed(Duration::try_days(n)?),
        'h' => t.checked_add_signed(Duration::try_hours(n)?),
        'm' => t.checked_add_signed(Duration::try_minutes(n)?),
        _ => None,
    }
}

/// A date or time written in a query.
pub fn literal(s: &str, now: DateTime<Utc>) -> Option<When> {
    let s = s.trim();
    if let Some(t) = relative(s, now) {
        return Some(When::At(t));
    }
    for f in ["%Y-%m-%d", "%Y/%m/%d", "%d.%m.%Y"] {
        if let Ok(d) = NaiveDate::parse_from_str(s, f) {
            return Some(When::Day(Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0)?)));
        }
    }
    for f in [
        "%Y-%m-%d %H:%M",
        "%Y/%m/%d %H:%M",
        "%Y-%m-%dT%H:%M",
        "%d.%m.%Y %H:%M",
    ] {
        if let Ok(d) = NaiveDateTime::parse_from_str(s, f) {
            return Some(When::At(Utc.from_utc_datetime(&d)));
        }
    }
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| When::At(d.with_timezone(&Utc)))
}

/// A date function such as `startOfWeek(-1)`. `Ok(None)`: not a date function.
pub fn function(
    name: &str,
    arg: Option<&str>,
    now: DateTime<Utc>,
) -> Result<Option<DateTime<Utc>>, String> {
    let lower = name.to_ascii_lowercase();
    let (start, unit) = match lower.as_str() {
        "now" => {
            if arg.is_some() {
                return Err("now() takes no argument".into());
            }
            return Ok(Some(now));
        }
        "startofday" => (true, 'd'),
        "endofday" => (false, 'd'),
        "startofweek" => (true, 'w'),
        "endofweek" => (false, 'w'),
        "startofmonth" => (true, 'M'),
        "endofmonth" => (false, 'M'),
        "startofyear" => (true, 'y'),
        "endofyear" => (false, 'y'),
        _ => return Ok(None),
    };
    let base = match arg {
        None => now,
        Some(a) => {
            let (n, u) = offset(a, Some(unit))
                .ok_or_else(|| format!("{name}() expects an offset such as -1 or +2{unit}"))?;
            shift(now, n, u).ok_or_else(|| format!("{name}(): offset out of range"))?
        }
    };
    let day = |d: DateTime<Utc>| {
        Utc.with_ymd_and_hms(d.year(), d.month(), d.day(), 0, 0, 0)
            .unwrap()
    };
    let first = match unit {
        'd' => day(base),
        'w' => day(base) - Duration::days(base.weekday().num_days_from_monday() as i64),
        'M' => Utc
            .with_ymd_and_hms(base.year(), base.month(), 1, 0, 0, 0)
            .unwrap(),
        _ => Utc.with_ymd_and_hms(base.year(), 1, 1, 0, 0, 0).unwrap(),
    };
    if start {
        return Ok(Some(first));
    }
    let next = match unit {
        'd' => first + Duration::days(1),
        'w' => first + Duration::days(7),
        'M' => first + Months::new(1),
        _ => first + Months::new(12),
    };
    Ok(Some(next - Duration::milliseconds(1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> DateTime<Utc> {
        // A Wednesday.
        Utc.with_ymd_and_hms(2026, 12, 9, 15, 30, 0).unwrap()
    }

    fn ts(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    #[test]
    fn literals() {
        assert_eq!(
            literal("2026-12-01", now()),
            Some(When::Day(ts("2026-12-01T00:00:00Z")))
        );
        assert_eq!(
            literal("01.12.2026", now()),
            Some(When::Day(ts("2026-12-01T00:00:00Z")))
        );
        assert_eq!(
            literal("2026-12-01 14:30", now()),
            Some(When::At(ts("2026-12-01T14:30:00Z")))
        );
        assert_eq!(
            literal("-7d", now()),
            Some(When::At(ts("2026-12-02T15:30:00Z")))
        );
        assert_eq!(
            literal("2w", now()),
            Some(When::At(ts("2026-12-23T15:30:00Z")))
        );
        assert_eq!(
            literal("-1M", now()),
            Some(When::At(ts("2026-11-09T15:30:00Z")))
        );
        assert_eq!(
            literal("-90m", now()),
            Some(When::At(ts("2026-12-09T14:00:00Z")))
        );
        assert_eq!(literal("Done", now()), None);
        assert_eq!(literal("7", now()), None);
        assert_eq!(literal("-9999999999d", now()), None);
    }

    #[test]
    fn functions() {
        let f = |n: &str, a: Option<&str>| function(n, a, now()).unwrap().unwrap();
        assert_eq!(f("startOfDay", None), ts("2026-12-09T00:00:00Z"));
        assert_eq!(f("endOfDay", None), ts("2026-12-09T23:59:59.999Z"));
        assert_eq!(f("startOfDay", Some("-1")), ts("2026-12-08T00:00:00Z"));
        assert_eq!(f("startOfWeek", None), ts("2026-12-07T00:00:00Z"));
        assert_eq!(f("endOfWeek", Some("-1")), ts("2026-12-06T23:59:59.999Z"));
        assert_eq!(f("startOfMonth", Some("+1")), ts("2027-01-01T00:00:00Z"));
        assert_eq!(f("endOfMonth", None), ts("2026-12-31T23:59:59.999Z"));
        assert_eq!(f("startOfYear", Some("-1y")), ts("2025-01-01T00:00:00Z"));
        assert_eq!(f("startOfWeek", Some("-3d")), ts("2026-11-30T00:00:00Z"));
        assert!(function("startOfDay", Some("x"), now()).is_err());
        assert!(function("now", Some("1"), now()).is_err());
        assert_eq!(function("currentUser", None, now()), Ok(None));
    }
}

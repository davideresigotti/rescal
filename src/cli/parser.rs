//! Lenient natural-language parsing of dates, times, durations and whole
//! event descriptions such as `Dinner with friends tomorrow at 8pm`.

use crate::error::ParseError;
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, Weekday};

/// Start time used when an event description contains no time.
pub const DEFAULT_START: (u32, u32) = (9, 0);

#[derive(Debug, PartialEq, Eq)]
pub struct ParsedEventInput {
    pub summary: String,
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
}

/// Parses `30m`, `1h`, `1h30m`, `1h30`, `90min`, `2hours`, or a bare number of minutes.
pub fn parse_duration(input: &str) -> Result<Duration, ParseError> {
    let err = || ParseError::InvalidDuration(input.to_string());
    let s = input.trim().to_lowercase();
    if s.is_empty() {
        return Err(err());
    }
    if let Ok(minutes) = s.parse::<i64>() {
        return Ok(Duration::minutes(minutes));
    }
    let mut total = Duration::zero();
    let mut rest = s.as_str();
    let mut last_unit_hours = false;
    while !rest.is_empty() {
        let digits = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        if digits == 0 {
            return Err(err());
        }
        let n: i64 = rest[..digits].parse().map_err(|_| err())?;
        rest = &rest[digits..];
        let unit_len = rest
            .find(|c: char| c.is_ascii_digit())
            .unwrap_or(rest.len());
        let unit = &rest[..unit_len];
        rest = &rest[unit_len..];
        match unit {
            "h" | "hr" | "hrs" | "hour" | "hours" => {
                total += Duration::hours(n);
                last_unit_hours = true;
            }
            "m" | "min" | "mins" | "minute" | "minutes" => {
                total += Duration::minutes(n);
                last_unit_hours = false;
            }
            // `1h30` — trailing minutes without a unit.
            "" if last_unit_hours => {
                total += Duration::minutes(n);
                last_unit_hours = false;
            }
            _ => return Err(err()),
        }
    }
    Ok(total)
}

fn weekday(token: &str) -> Option<Weekday> {
    let clean = token
        .trim()
        .trim_matches(|c: char| !c.is_alphabetic())
        .to_lowercase();
    Some(match clean.as_str() {
        "monday" | "mon" => Weekday::Mon,
        "tuesday" | "tue" | "tues" => Weekday::Tue,
        "wednesday" | "wed" => Weekday::Wed,
        "thursday" | "thu" | "thur" | "thurs" => Weekday::Thu,
        "friday" | "fri" => Weekday::Fri,
        "saturday" | "sat" => Weekday::Sat,
        "sunday" | "sun" => Weekday::Sun,
        _ => return None,
    })
}

/// Most recent `target` strictly before `base`.
fn previous(base: NaiveDate, target: Weekday) -> NaiveDate {
    let back =
        (base.weekday().num_days_from_monday() + 7 - target.num_days_from_monday() - 1) % 7 + 1;
    base - Duration::days(back.into())
}

/// Next `target` strictly after `base`.
fn upcoming(base: NaiveDate, target: Weekday) -> NaiveDate {
    let ahead =
        (target.num_days_from_monday() + 7 - base.weekday().num_days_from_monday() - 1) % 7 + 1;
    base + Duration::days(ahead.into())
}

/// `target` in the remainder of this week, starting today.
fn this_week(base: NaiveDate, target: Weekday) -> NaiveDate {
    let ahead = (target.num_days_from_monday() + 7 - base.weekday().num_days_from_monday()) % 7;
    base + Duration::days(ahead.into())
}

/// Tries to read a date expression at `tokens[i..]`. Returns the date and the
/// number of tokens consumed. Accepts `today`, `tomorrow`, `yesterday`,
/// ISO dates, bare weekdays (next occurrence), and `last`/`next`/`this`
/// weekday (also written as one token: `next-mon`).
fn date_at(tokens: &[&str], i: usize, base: NaiveDate) -> Option<(NaiveDate, usize)> {
    let token = tokens.get(i)?.to_lowercase();
    match token.as_str() {
        "today" => return Some((base, 1)),
        "tomorrow" => return Some((base + Duration::days(1), 1)),
        "yesterday" => return Some((base - Duration::days(1), 1)),
        _ => {}
    }
    if let Ok(d) = NaiveDate::parse_from_str(&token, "%Y-%m-%d") {
        return Some((d, 1));
    }
    for (prefix, resolve) in [
        ("last", previous as fn(NaiveDate, Weekday) -> NaiveDate),
        ("next", upcoming),
        ("this", this_week),
    ] {
        if token == prefix {
            let w = weekday(tokens.get(i + 1)?)?;
            return Some((resolve(base, w), 2));
        }
        if let Some(rest) = token.strip_prefix(prefix)
            && let Some(w) = weekday(rest.trim_start_matches('-'))
        {
            return Some((resolve(base, w), 1));
        }
    }
    weekday(&token).map(|w| (upcoming(base, w), 1))
}

/// Parses a date expression such as `2026-09-15`, `tomorrow` or `next mon`.
pub fn parse_date(input: &str, base: NaiveDate) -> Result<NaiveDate, ParseError> {
    let tokens: Vec<&str> = input.split_whitespace().collect();
    match date_at(&tokens, 0, base) {
        Some((d, used)) if used == tokens.len() => Ok(d),
        _ => Err(ParseError::InvalidDate(input.to_string())),
    }
}

/// Strict time parsing: `14:00`, `9:30`, `8pm`, `5:30pm`, `17pm`, `1730`, `930`.
/// Bare 1–2 digit hours are *not* accepted here (see [`parse_time_lenient`]).
pub fn parse_time(input: &str) -> Result<NaiveTime, ParseError> {
    let err = || ParseError::InvalidTime(input.to_string());
    let s = input.trim().to_lowercase();
    let (body, meridiem) = if let Some(b) = s.strip_suffix("am") {
        (b, Some(false))
    } else if let Some(b) = s.strip_suffix("pm") {
        (b, Some(true))
    } else {
        (s.as_str(), None)
    };
    if body.is_empty() {
        return Err(err());
    }

    let (hour, minute) = if let Some((h, m)) = body.split_once(':') {
        let m = m.split(':').next().unwrap_or(m);
        (
            h.parse::<u32>().map_err(|_| err())?,
            m.parse::<u32>().map_err(|_| err())?,
        )
    } else if body.bytes().all(|b| b.is_ascii_digit()) {
        let n: u32 = body.parse().map_err(|_| err())?;
        match (body.len(), meridiem) {
            (3 | 4, _) => (n / 100, n % 100),
            (1 | 2, Some(_)) => (n, 0),
            _ => return Err(err()),
        }
    } else {
        return Err(err());
    };

    let hour = match meridiem {
        // `17pm` keeps 24h hours as-is.
        Some(true) if hour < 12 => hour + 12,
        Some(false) if hour == 12 => 0,
        _ => hour,
    };
    NaiveTime::from_hms_opt(hour, minute, 0).ok_or_else(err)
}

/// Like [`parse_time`], but also accepts bare hours: `17` → 17:00, `9` → 09:00.
pub fn parse_time_lenient(input: &str) -> Result<NaiveTime, ParseError> {
    parse_time(input).or_else(|e| {
        let s = input.trim();
        match s.parse::<u32>() {
            Ok(h) if s.len() <= 2 => NaiveTime::from_hms_opt(h, 0, 0).ok_or(e),
            _ => Err(e),
        }
    })
}

/// Parses a range written as one token: `2030-0120`, `20:30-01:20`, `8pm-2am`.
pub fn parse_time_range(input: &str) -> Option<(NaiveTime, NaiveTime)> {
    let (a, b) = input.trim().split_once('-')?;
    if b.contains('-') || a.trim().is_empty() || b.trim().is_empty() {
        return None;
    }
    Some((parse_time_lenient(a).ok()?, parse_time_lenient(b).ok()?))
}

/// True for tokens that can only be a time (`17:30`, `5pm`, `1730`), as
/// opposed to plain numbers that might belong to the title.
fn is_clearly_time(token: &str) -> bool {
    let s = token.trim().to_lowercase();
    s.contains(':') || s.ends_with("am") || s.ends_with("pm") || {
        (s.len() == 3 || s.len() == 4) && parse_time(&s).is_ok()
    }
}

fn is_range_word(token: &str) -> bool {
    matches!(token.to_lowercase().as_str(), "to" | "until" | "till" | "-")
}

/// Combines a date with start/end times; an end at or before the start
/// rolls over to the next day (e.g. `20:30-01:20`).
pub fn combine(
    date: NaiveDate,
    start: NaiveTime,
    end: NaiveTime,
) -> (NaiveDateTime, NaiveDateTime) {
    let s = date.and_time(start);
    let mut e = date.and_time(end);
    if e <= s {
        e += Duration::days(1);
    }
    (s, e)
}

/// Parses a free-form event description. Recognized date, time, range and
/// duration expressions are removed; the remaining words form the title.
///
/// ```
/// # use rescal::cli::parser::parse_natural_event;
/// # use chrono::NaiveDate;
/// let base = NaiveDate::from_ymd_opt(2026, 9, 7).unwrap();
/// let ev = parse_natural_event("Dinner with friends tomorrow at 8pm for 2h", base).unwrap();
/// assert_eq!(ev.summary, "Dinner with friends");
/// assert_eq!(ev.start.to_string(), "2026-09-08 20:00:00");
/// assert_eq!(ev.end.to_string(), "2026-09-08 22:00:00");
/// ```
pub fn parse_natural_event(text: &str, base: NaiveDate) -> Result<ParsedEventInput, ParseError> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.is_empty() {
        return Err(ParseError::EmptyInput);
    }

    let mut date = base;
    let mut start =
        NaiveTime::from_hms_opt(DEFAULT_START.0, DEFAULT_START.1, 0).unwrap_or(NaiveTime::MIN);
    let mut end: Option<NaiveTime> = None;
    let mut duration = Duration::hours(1);
    let mut title: Vec<&str> = Vec::new();
    // Bare numbers right after a date are times (`today 17`); otherwise they
    // stay in the title (`test 2`).
    let mut after_date = false;
    let mut after_time = false;

    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i];
        let lower = tok.to_lowercase();

        if lower == "on" && date_at(&tokens, i + 1, base).is_some() {
            i += 1;
            continue;
        }
        if let Some((d, used)) = date_at(&tokens, i, base) {
            date = d;
            i += used;
            (after_date, after_time) = (true, false);
            continue;
        }
        // `from 2030 to 0120`
        if lower == "from"
            && let (Some(a), Some(sep), Some(b)) =
                (tokens.get(i + 1), tokens.get(i + 2), tokens.get(i + 3))
            && is_range_word(sep)
            && let (Ok(t1), Ok(t2)) = (parse_time_lenient(a), parse_time_lenient(b))
        {
            (start, end) = (t1, Some(t2));
            i += 4;
            (after_date, after_time) = (false, true);
            continue;
        }
        // `20:30 to 01:20`
        if let (Some(sep), Some(b)) = (tokens.get(i + 1), tokens.get(i + 2))
            && is_range_word(sep)
            && (is_clearly_time(tok) || is_clearly_time(b) || after_date)
            && let (Ok(t1), Ok(t2)) = (parse_time_lenient(tok), parse_time_lenient(b))
        {
            (start, end) = (t1, Some(t2));
            i += 3;
            (after_date, after_time) = (false, true);
            continue;
        }
        // `at 17`, `at 8pm-2am`
        if lower == "at"
            && let Some(next) = tokens.get(i + 1)
        {
            if let Some((t1, t2)) = parse_time_range(next) {
                (start, end) = (t1, Some(t2));
                i += 2;
                (after_date, after_time) = (false, true);
                continue;
            }
            if let Ok(t) = parse_time_lenient(next) {
                start = t;
                i += 2;
                (after_date, after_time) = (false, true);
                continue;
            }
        }
        // `2030-0120`
        if let Some((t1, t2)) = parse_time_range(&lower)
            && (after_date
                || lower
                    .split_once('-')
                    .is_some_and(|(a, b)| is_clearly_time(a) || is_clearly_time(b)))
        {
            (start, end) = (t1, Some(t2));
            i += 1;
            (after_date, after_time) = (false, true);
            continue;
        }
        let time = if after_date {
            parse_time_lenient(&lower)
        } else {
            parse_time(&lower)
        };
        if let Ok(t) = time {
            start = t;
            i += 1;
            (after_date, after_time) = (false, true);
            continue;
        }
        // `for 2h`, `for 2 hours`, `during 45m`
        if matches!(lower.as_str(), "for" | "during")
            && let Some(next) = tokens.get(i + 1)
        {
            // `for 2 hours` before `for 2` (a bare number means minutes).
            if let Some(unit) = tokens.get(i + 2)
                && next.bytes().all(|b| b.is_ascii_digit())
                && let Ok(d) = parse_duration(&format!("{}{}", next, unit))
            {
                duration = d;
                i += 3;
                (after_date, after_time) = (false, false);
                continue;
            }
            if let Ok(d) = parse_duration(next) {
                duration = d;
                i += 2;
                (after_date, after_time) = (false, false);
                continue;
            }
        }
        // `14:30 45m` — a duration with a unit right after a time.
        if after_time
            && lower.chars().any(|c| c.is_alphabetic())
            && let Ok(d) = parse_duration(&lower)
        {
            duration = d;
            i += 1;
            (after_date, after_time) = (false, false);
            continue;
        }

        title.push(tok);
        (after_date, after_time) = (false, false);
        i += 1;
    }

    let summary = title.join(" ");
    let summary = summary.trim().trim_matches(['"', '\'']).trim();
    let (start_dt, end_dt) = match end {
        Some(e) => combine(date, start, e),
        None => {
            let s = date.and_time(start);
            (s, s + duration)
        }
    };
    Ok(ParsedEventInput {
        summary: if summary.is_empty() {
            "New Event".to_string()
        } else {
            summary.to_string()
        },
        start: start_dt,
        end: end_dt,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 9, 7).unwrap() // Monday
    }

    fn t(h: u32, m: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(h, m, 0).unwrap()
    }

    #[test]
    fn weekday_resolution() {
        let mon = base();
        assert_eq!(
            previous(mon, Weekday::Sat),
            NaiveDate::from_ymd_opt(2026, 9, 5).unwrap()
        );
        assert_eq!(
            previous(mon, Weekday::Mon),
            NaiveDate::from_ymd_opt(2026, 8, 31).unwrap()
        );
        assert_eq!(
            upcoming(mon, Weekday::Mon),
            NaiveDate::from_ymd_opt(2026, 9, 14).unwrap()
        );
        assert_eq!(
            upcoming(mon, Weekday::Tue),
            NaiveDate::from_ymd_opt(2026, 9, 8).unwrap()
        );
        assert_eq!(this_week(mon, Weekday::Mon), mon);
        assert_eq!(
            this_week(mon, Weekday::Fri),
            NaiveDate::from_ymd_opt(2026, 9, 11).unwrap()
        );
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("1h30"), Ok(Duration::minutes(90)));
        assert_eq!(parse_duration("90min"), Ok(Duration::minutes(90)));
        assert_eq!(parse_duration("2hours"), Ok(Duration::hours(2)));
        assert_eq!(parse_duration("45"), Ok(Duration::minutes(45)));
        assert!(parse_duration("abc").is_err());
        assert!(parse_duration("h").is_err());
    }

    #[test]
    fn times() {
        assert_eq!(parse_time("5:30pm"), Ok(t(17, 30)));
        assert_eq!(parse_time("0930"), Ok(t(9, 30)));
        assert_eq!(parse_time("14:00:00"), Ok(t(14, 0)));
        assert!(parse_time("17").is_err());
        assert!(parse_time("2561").is_err());
        assert_eq!(parse_time_lenient("0"), Ok(t(0, 0)));
        assert!(parse_time_lenient("24").is_err());
        assert_eq!(parse_time_range("8pm-2am"), Some((t(20, 0), t(2, 0))));
        assert_eq!(parse_time_range("a-b"), None);
    }

    #[test]
    fn dates() {
        assert_eq!(
            parse_date("next mon", base()),
            Ok(NaiveDate::from_ymd_opt(2026, 9, 14).unwrap())
        );
        assert_eq!(
            parse_date("this fri", base()),
            Ok(NaiveDate::from_ymd_opt(2026, 9, 11).unwrap())
        );
        assert_eq!(
            parse_date("2026-12-24", base()),
            Ok(NaiveDate::from_ymd_opt(2026, 12, 24).unwrap())
        );
        assert!(parse_date("next", base()).is_err());
        assert!(parse_date("tomorrow at", base()).is_err());
    }

    #[test]
    fn duration_after_time_and_spelled_out() {
        let ev = parse_natural_event("Doctor appointment next mon 14:30 45m", base()).unwrap();
        assert_eq!(ev.summary, "Doctor appointment");
        assert_eq!((ev.start.time(), ev.end.time()), (t(14, 30), t(15, 15)));

        let ev = parse_natural_event("Workshop tomorrow at 9 for 2 hours", base()).unwrap();
        assert_eq!(ev.summary, "Workshop");
        assert_eq!(ev.end.time(), t(11, 0));
    }

    #[test]
    fn plain_words_stay_in_title() {
        let ev = parse_natural_event("Meet at the cafe", base()).unwrap();
        assert_eq!(ev.summary, "Meet at the cafe");
        assert_eq!(ev.start, base().and_hms_opt(9, 0, 0).unwrap());
        assert_eq!(
            parse_natural_event("   ", base()),
            Err(ParseError::EmptyInput)
        );
        assert_eq!(
            parse_natural_event("tomorrow 10", base()).unwrap().summary,
            "New Event"
        );
    }

    #[test]
    fn hyphenated_and_spaced_ranges() {
        let ev = parse_natural_event("Party next-sat 20:30 - 01:20", base()).unwrap();
        assert_eq!(ev.summary, "Party");
        assert_eq!(
            ev.start,
            NaiveDate::from_ymd_opt(2026, 9, 12)
                .unwrap()
                .and_hms_opt(20, 30, 0)
                .unwrap()
        );
        assert_eq!(
            ev.end,
            NaiveDate::from_ymd_opt(2026, 9, 13)
                .unwrap()
                .and_hms_opt(1, 20, 0)
                .unwrap()
        );
    }
}

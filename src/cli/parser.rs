use anyhow::{anyhow, Result};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime};

#[derive(Debug, PartialEq, Eq)]
pub struct ParsedEventInput {
    pub summary: String,
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
}

pub fn parse_duration(s: &str) -> Result<Duration> {
    let s = s.trim().to_lowercase();
    if s.is_empty() || s.starts_with('-') {
        return Err(anyhow!("Invalid duration format: '{}'", s));
    }

    // Normalize common English duration units to compact h/m form.
    let normalized = s
        .replace("hours", "h")
        .replace("hour", "h")
        .replace("hrs", "h")
        .replace("hr", "h")
        .replace("minutes", "m")
        .replace("minute", "m")
        .replace("mins", "m")
        .replace("min", "m")
        .replace(' ', "");

    let dur = if normalized.contains('h') && normalized.contains('m') {
        let Some((h_str, rest)) = normalized.split_once('h') else {
            return Err(anyhow!("Invalid duration format: '{}'", s));
        };
        let hours: i64 = h_str.parse()?;
        let m_str = rest
            .strip_suffix('m')
            .ok_or_else(|| anyhow!("Invalid duration format: '{}'", s))?;
        let mins: i64 = if m_str.is_empty() { 0 } else { m_str.parse()? };
        if hours < 0 || mins < 0 {
            return Err(anyhow!("Duration must be positive: '{}'", s));
        }
        Duration::hours(hours) + Duration::minutes(mins)
    } else if let Some(h_str) = normalized.strip_suffix('h') {
        let hours: i64 = h_str.parse()?;
        if hours < 0 {
            return Err(anyhow!("Duration must be positive: '{}'", s));
        }
        Duration::hours(hours)
    } else if let Some(m_str) = normalized.strip_suffix('m') {
        let mins: i64 = m_str.parse()?;
        if mins < 0 {
            return Err(anyhow!("Duration must be positive: '{}'", s));
        }
        Duration::minutes(mins)
    } else if let Ok(m) = normalized.parse::<i64>() {
        Duration::minutes(m)
    } else {
        return Err(anyhow!("Invalid duration format: '{}'", s));
    };

    if dur.num_seconds() <= 0 {
        return Err(anyhow!("Duration must be positive: '{}'", s));
    }
    Ok(dur)
}

pub fn parse_date(s: &str, base_date: NaiveDate) -> Result<NaiveDate> {
    let s_clean = s.trim().to_lowercase();
    if s_clean == "today" {
        return Ok(base_date);
    }
    if s_clean == "tomorrow" {
        return Ok(base_date + Duration::days(1));
    }
    if s_clean == "yesterday" {
        return Ok(base_date - Duration::days(1));
    }
    if let Ok(d) = NaiveDate::parse_from_str(&s_clean, "%Y-%m-%d") {
        return Ok(d);
    }
    if let Some(rest) = s_clean.strip_prefix("last ")
        && let Some(weekday) = parse_weekday(rest)
    {
        let mut d = base_date - Duration::days(1);
        while d.weekday() != weekday {
            d -= Duration::days(1);
        }
        return Ok(d);
    }
    if let Some(rest) = s_clean.strip_prefix("next ")
        && let Some(weekday) = parse_weekday(rest)
    {
        let mut d = base_date + Duration::days(1);
        while d.weekday() != weekday {
            d += Duration::days(1);
        }
        return Ok(d);
    }
    if let Some(weekday) = parse_weekday(&s_clean) {
        let mut d = base_date + Duration::days(1);
        while d.weekday() != weekday {
            d += Duration::days(1);
        }
        return Ok(d);
    }
    Err(anyhow!("Cannot parse date from '{}'", s))
}

pub fn parse_time(s: &str) -> Result<NaiveTime> {
    let s = s.trim().to_lowercase();
    if s.is_empty() {
        return Err(anyhow!("Empty time string"));
    }

    // Check 12h formats: 8pm, 8:30pm, 10am, 17pm, 5pm, 17:30pm, 0530pm
    if s.ends_with("am") || s.ends_with("pm") {
        let is_pm = s.ends_with("pm");
        let raw = s.trim_end_matches("am").trim_end_matches("pm");
        let (hour, min) = if raw.contains(':') {
            let mut parts = raw.split(':');
            let h: u32 = parts
                .next()
                .ok_or_else(|| anyhow!("Invalid time"))?
                .parse()?;
            let m: u32 = parts
                .next()
                .ok_or_else(|| anyhow!("Invalid time"))?
                .parse()?;
            if parts.next().is_some() {
                return Err(anyhow!("Invalid time format: '{}'", s));
            }
            (h, m)
        } else if let Ok(num) = raw.parse::<u32>() {
            if raw.len() == 3 || raw.len() == 4 {
                (num / 100, num % 100)
            } else {
                (num, 0)
            }
        } else {
            return Err(anyhow!("Invalid time format: '{}'", s));
        };

        let final_hour = if is_pm {
            if (12..=23).contains(&hour) {
                // If hour is already in 24h format (e.g. 17pm -> 17)
                hour
            } else if hour == 12 {
                12
            } else if hour < 12 {
                hour + 12
            } else {
                hour
            }
        } else if hour == 12 {
            0
        } else {
            hour
        };

        return NaiveTime::from_hms_opt(final_hour, min, 0)
            .ok_or_else(|| anyhow!("Invalid time: '{}'", s));
    }

    // Check 24h formats: 14:00 or 14:00:00
    if let Ok(t) = NaiveTime::parse_from_str(&s, "%H:%M") {
        return Ok(t);
    }
    if let Ok(t) = NaiveTime::parse_from_str(&s, "%H:%M:%S") {
        return Ok(t);
    }

    // Check H:MM (e.g. "9:30", "9:00")
    if s.contains(':') {
        let mut parts = s.split(':');
        if let (Some(h_str), Some(m_str)) = (parts.next(), parts.next())
            && let (Ok(h), Ok(m)) = (h_str.parse::<u32>(), m_str.parse::<u32>())
            && let Some(t) = NaiveTime::from_hms_opt(h, m, 0)
        {
            return Ok(t);
        }
    }

    // Check 3 or 4 digit pure numbers: 1730, 0930, 930
    if let Ok(num) = s.parse::<u32>()
        && (s.len() == 3 || s.len() == 4)
    {
        let h = num / 100;
        let m = num % 100;
        if h <= 23 && m < 60 {
            return NaiveTime::from_hms_opt(h, m, 0)
                .ok_or_else(|| anyhow!("Invalid time: '{}'", s));
        }
    }

    Err(anyhow!("Invalid time format: '{}'", s))
}

/// Lenient time parser for modal and interactive input fields.
/// Supports standard formats as well as shorthand inputs:
/// - "17" or "9" (hours -> 17:00, 09:00)
/// - "1730" or "930" (digits without colon -> 17:30, 09:30)
pub fn parse_time_lenient(s: &str) -> Result<NaiveTime> {
    let s = s.trim().to_lowercase();
    if s.is_empty() {
        return Err(anyhow!("Empty time string"));
    }

    if let Ok(t) = parse_time(&s) {
        return Ok(t);
    }

    // Pure numeric single or double digit hour (e.g. "17" -> 17:00, "9" -> 09:00, "0" -> 00:00)
    if let Ok(num) = s.parse::<u32>()
        && num <= 23
        && s.len() <= 2
    {
        return NaiveTime::from_hms_opt(num, 0, 0)
            .ok_or_else(|| anyhow!("Invalid time: '{}'", s));
    }

    Err(anyhow!("Invalid time format: '{}'", s))
}

/// Parses a natural language expression into a title, start datetime, and end datetime.
/// Example: "Dinner with friends tomorrow at 8pm"
/// Example: "Standup at 10:00"
/// Example: "test 2 today at 17"
pub fn parse_natural_event(text: &str, base_date: NaiveDate) -> Result<ParsedEventInput> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.is_empty() {
        return Err(anyhow!("Empty event text"));
    }

    let mut event_date = base_date;
    let mut event_time = NaiveTime::from_hms_opt(9, 0, 0).unwrap_or_default();
    let mut duration = Duration::hours(1);
    let mut explicit_end_time: Option<NaiveTime> = None;
    let mut title_words: Vec<String> = Vec::new();
    let mut just_saw_date = false;

    let mut i = 0;
    while i < tokens.len() {
        let token = tokens[i];
        let token_lower = token.to_lowercase();

        if token_lower == "on" && i + 1 < tokens.len() {
            let next_lower = tokens[i + 1].to_lowercase();
            if next_lower == "today"
                || next_lower == "tomorrow"
                || next_lower == "yesterday"
                || next_lower == "next"
                || next_lower == "last"
                || next_lower == "this"
                || parse_weekday(&next_lower).is_some()
                || NaiveDate::parse_from_str(tokens[i + 1], "%Y-%m-%d").is_ok()
            {
                i += 1;
                continue;
            }
        }

        if token_lower == "today" {
            event_date = base_date;
            just_saw_date = true;
            i += 1;
            continue;
        } else if token_lower == "tomorrow" {
            event_date = base_date + Duration::days(1);
            just_saw_date = true;
            i += 1;
            continue;
        } else if token_lower == "yesterday" {
            event_date = base_date - Duration::days(1);
            just_saw_date = true;
            i += 1;
            continue;
        } else if let Ok(date) = NaiveDate::parse_from_str(token, "%Y-%m-%d") {
            event_date = date;
            just_saw_date = true;
            i += 1;
            continue;
        } else if token_lower == "last" && i + 1 < tokens.len() {
            if let Some(weekday) = parse_weekday(&tokens[i + 1].to_lowercase()) {
                let mut d = base_date - Duration::days(1);
                while d.weekday() != weekday {
                    d -= Duration::days(1);
                }
                event_date = d;
                just_saw_date = true;
                i += 2;
                continue;
            }
        } else if token_lower.starts_with("last") && token_lower.len() > 4 {
            let rest = token_lower.trim_start_matches("last").trim_start_matches('-');
            if let Some(weekday) = parse_weekday(rest) {
                let mut d = base_date - Duration::days(1);
                while d.weekday() != weekday {
                    d -= Duration::days(1);
                }
                event_date = d;
                just_saw_date = true;
                i += 1;
                continue;
            }
        } else if token_lower == "next" && i + 1 < tokens.len() {
            if let Some(weekday) = parse_weekday(&tokens[i + 1].to_lowercase()) {
                let mut d = base_date + Duration::days(1);
                while d.weekday() != weekday {
                    d += Duration::days(1);
                }
                event_date = d;
                just_saw_date = true;
                i += 2;
                continue;
            }
        } else if token_lower.starts_with("next") && token_lower.len() > 4 {
            let rest = token_lower.trim_start_matches("next").trim_start_matches('-');
            if let Some(weekday) = parse_weekday(rest) {
                let mut d = base_date + Duration::days(1);
                while d.weekday() != weekday {
                    d += Duration::days(1);
                }
                event_date = d;
                just_saw_date = true;
                i += 1;
                continue;
            }
        } else if token_lower == "this" && i + 1 < tokens.len() {
            if let Some(weekday) = parse_weekday(&tokens[i + 1].to_lowercase()) {
                let mut d = base_date;
                while d.weekday() != weekday {
                    d += Duration::days(1);
                }
                event_date = d;
                just_saw_date = true;
                i += 2;
                continue;
            }
        } else if token_lower.starts_with("this") && token_lower.len() > 4 {
            let rest = token_lower.trim_start_matches("this").trim_start_matches('-');
            if let Some(weekday) = parse_weekday(rest) {
                let mut d = base_date;
                while d.weekday() != weekday {
                    d += Duration::days(1);
                }
                event_date = d;
                just_saw_date = true;
                i += 1;
                continue;
            }
        } else if let Some(weekday) = parse_weekday(&token_lower) {
            let mut d = base_date + Duration::days(1);
            while d.weekday() != weekday {
                d += Duration::days(1);
            }
            event_date = d;
            just_saw_date = true;
            i += 1;
            continue;
        } else if token_lower == "from" && i + 3 < tokens.len() {
            let to_lower = tokens[i + 2].to_lowercase();
            if (to_lower == "to" || to_lower == "until" || to_lower == "-")
                && let Ok(t1) = parse_time_lenient(tokens[i + 1])
                && let Ok(t2) = parse_time_lenient(tokens[i + 3])
            {
                event_time = t1;
                explicit_end_time = Some(t2);
                i += 4;
                just_saw_date = false;
                continue;
            }
        }

        if i + 2 < tokens.len() {
            let mid_lower = tokens[i + 1].to_lowercase();
            if (mid_lower == "to" || mid_lower == "until" || mid_lower == "-")
                && let Ok(t1) = parse_time_lenient(&token_lower)
                && let Ok(t2) = parse_time_lenient(tokens[i + 2])
                && (is_clearly_time(&token_lower) || is_clearly_time(tokens[i + 2]) || just_saw_date)
            {
                event_time = t1;
                explicit_end_time = Some(t2);
                i += 3;
                just_saw_date = false;
                continue;
            }
        }

        if token_lower == "at" && i + 1 < tokens.len() {
            if let Some((t1, t2)) = parse_time_range(tokens[i + 1]) {
                event_time = t1;
                explicit_end_time = Some(t2);
                i += 2;
                just_saw_date = false;
                continue;
            } else if let Ok(t) = parse_time_lenient(tokens[i + 1]) {
                event_time = t;
                i += 2;
                just_saw_date = false;
                continue;
            }
        } else if let Some((t1, t2)) = parse_time_range(&token_lower) {
            if is_clearly_time_range(&token_lower) || just_saw_date {
                event_time = t1;
                explicit_end_time = Some(t2);
                i += 1;
                just_saw_date = false;
                continue;
            }
        } else if just_saw_date
            && let Ok(t) = parse_time_lenient(&token_lower)
        {
            event_time = t;
            i += 1;
            just_saw_date = false;
            continue;
        } else if let Ok(t) = parse_time(&token_lower) {
            event_time = t;
            i += 1;
            just_saw_date = false;
            continue;
        } else if (token_lower == "for" || token_lower == "during") && i + 1 < tokens.len() {
            // Prefer "<num> <unit>" (e.g. "for 2 hours", "for 30 mins") over bare "<num>" (minutes).
            if i + 2 < tokens.len() && is_duration_unit(tokens[i + 2]) {
                let combined = format!("{}{}", tokens[i + 1], tokens[i + 2]);
                if let Ok(dur) = parse_duration(&combined) {
                    duration = dur;
                    i += 3;
                    just_saw_date = false;
                    continue;
                }
            }
            if let Ok(dur) = parse_duration(tokens[i + 1]) {
                duration = dur;
                i += 2;
                just_saw_date = false;
                continue;
            }
        }

        title_words.push(token.to_string());
        just_saw_date = false;
        i += 1;
    }

    let summary = if title_words.is_empty() {
        "New Event".to_string()
    } else {
        let raw = title_words.join(" ");
        let trimmed = raw.trim().trim_matches('"').trim_matches('\'').trim();
        if trimmed.is_empty() {
            "New Event".to_string()
        } else {
            trimmed.to_string()
        }
    };

    let start = NaiveDateTime::new(event_date, event_time);
    let end = if let Some(end_t) = explicit_end_time {
        let mut end_dt = NaiveDateTime::new(event_date, end_t);
        if end_dt <= start {
            end_dt += Duration::days(1);
        }
        end_dt
    } else {
        start + duration
    };

    Ok(ParsedEventInput {
        summary,
        start,
        end,
    })
}

fn parse_weekday(s: &str) -> Option<chrono::Weekday> {
    let clean = s.trim().trim_matches(|c: char| !c.is_alphabetic());
    match clean {
        "monday" | "mon" => Some(chrono::Weekday::Mon),
        "tuesday" | "tue" | "tues" => Some(chrono::Weekday::Tue),
        "wednesday" | "wed" => Some(chrono::Weekday::Wed),
        "thursday" | "thu" | "thur" | "thurs" => Some(chrono::Weekday::Thu),
        "friday" | "fri" => Some(chrono::Weekday::Fri),
        "saturday" | "sat" => Some(chrono::Weekday::Sat),
        "sunday" | "sun" => Some(chrono::Weekday::Sun),
        _ => None,
    }
}

/// Parses a time range string like "2030-0120", "20:30-01:20", "14:00-15:30", "8pm-2am".
pub fn parse_time_range(s: &str) -> Option<(NaiveTime, NaiveTime)> {
    let s = s.trim();
    if s.chars().filter(|&c| c == '-').count() != 1 {
        return None;
    }
    let (start_str, end_str) = s.split_once('-')?;
    let start_str = start_str.trim();
    let end_str = end_str.trim();

    if start_str.is_empty() || end_str.is_empty() {
        return None;
    }

    let t1 = parse_time_lenient(start_str).ok()?;
    let t2 = parse_time_lenient(end_str).ok()?;
    Some((t1, t2))
}

fn is_clearly_time(s: &str) -> bool {
    let s = s.trim().to_lowercase();
    if s.contains(':') || s.ends_with("am") || s.ends_with("pm") {
        return true;
    }
    if let Ok(num) = s.parse::<u32>()
        && (s.len() == 3 || s.len() == 4)
    {
        let h = num / 100;
        let m = num % 100;
        return h <= 23 && m < 60;
    }
    false
}

fn is_duration_unit(s: &str) -> bool {
    matches!(
        s.trim().to_ascii_lowercase().as_str(),
        "h" | "hr" | "hrs" | "hour" | "hours" | "m" | "min" | "mins" | "minute" | "minutes"
    )
}

fn is_clearly_time_range(s: &str) -> bool {
    if let Some((start, end)) = s.split_once('-') {
        is_clearly_time(start) || is_clearly_time(end)
    } else {
        false
    }
}


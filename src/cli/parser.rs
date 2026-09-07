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
    if s.contains('h') && s.contains('m') {
        let parts: Vec<&str> = s.split('h').collect();
        if parts.len() == 2 {
            let hours: i64 = parts[0].parse()?;
            let m_str = parts[1].trim_end_matches('m');
            let mins: i64 = if m_str.is_empty() { 0 } else { m_str.parse()? };
            return Ok(Duration::hours(hours) + Duration::minutes(mins));
        }
    }
    if let Some(h_str) = s.strip_suffix('h') {
        let hours: i64 = h_str.parse()?;
        return Ok(Duration::hours(hours));
    }
    if let Some(m_str) = s.strip_suffix('m') {
        let mins: i64 = m_str.parse()?;
        return Ok(Duration::minutes(mins));
    }
    // Default fallback to minutes if numeric
    if let Ok(m) = s.parse::<i64>() {
        return Ok(Duration::minutes(m));
    }
    Err(anyhow!("Invalid duration format: '{}'", s))
}

pub fn parse_time(s: &str) -> Result<NaiveTime> {
    let s = s.trim().to_lowercase();
    // Check 12h formats: 8pm, 8:30pm, 10am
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
            (h, m)
        } else {
            let h: u32 = raw.parse()?;
            (h, 0)
        };
        let final_hour = if is_pm {
            if hour == 12 {
                12
            } else {
                hour + 12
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

    Err(anyhow!("Invalid time format: '{}'", s))
}

/// Lenient time parser for modal and interactive input fields.
/// Supports standard formats as well as shorthand inputs:
/// - "14" or "9" (hours -> 14:00, 09:00)
/// - "1430" or "930" (digits without colon -> 14:30, 09:30)
pub fn parse_time_lenient(s: &str) -> Result<NaiveTime> {
    let s = s.trim().to_lowercase();
    if s.is_empty() {
        return Err(anyhow!("Empty time string"));
    }

    if let Ok(t) = parse_time(&s) {
        return Ok(t);
    }

    // Pure numeric formats
    if let Ok(num) = s.parse::<u32>() {
        // Single or double digit hour: 0..=23
        if num <= 23 && s.len() <= 2 {
            return NaiveTime::from_hms_opt(num, 0, 0)
                .ok_or_else(|| anyhow!("Invalid time: '{}'", s));
        }
        // 3 digits: e.g. 930 -> 09:30
        if s.len() == 3 {
            let h = num / 100;
            let m = num % 100;
            if h <= 23 && m < 60 {
                return NaiveTime::from_hms_opt(h, m, 0)
                    .ok_or_else(|| anyhow!("Invalid time: '{}'", s));
            }
        }
        // 4 digits: e.g. 1430 -> 14:30
        if s.len() == 4 {
            let h = num / 100;
            let m = num % 100;
            if h <= 23 && m < 60 {
                return NaiveTime::from_hms_opt(h, m, 0)
                    .ok_or_else(|| anyhow!("Invalid time: '{}'", s));
            }
        }
    }

    Err(anyhow!("Invalid time format: '{}'", s))
}

/// Parses a natural language expression into a title, start datetime, and end datetime.
/// Example: "Dinner with friends tomorrow at 8pm"
/// Example: "Standup at 10:00"
pub fn parse_natural_event(text: &str, base_date: NaiveDate) -> Result<ParsedEventInput> {
    let tokens: Vec<&str> = text.split_whitespace().collect();
    if tokens.is_empty() {
        return Err(anyhow!("Empty event text"));
    }

    let mut event_date = base_date;
    let mut event_time = NaiveTime::from_hms_opt(9, 0, 0).unwrap_or_default();
    let mut duration = Duration::hours(1);
    let mut title_words: Vec<String> = Vec::new();

    let mut i = 0;
    while i < tokens.len() {
        let token = tokens[i];
        let token_lower = token.to_lowercase();

        if token_lower == "today" {
            event_date = base_date;
            i += 1;
            continue;
        } else if token_lower == "tomorrow" {
            event_date = base_date + Duration::days(1);
            i += 1;
            continue;
        } else if token_lower == "yesterday" {
            event_date = base_date - Duration::days(1);
            i += 1;
            continue;
        } else if token_lower == "at" && i + 1 < tokens.len() {
            if let Ok(t) = parse_time(tokens[i + 1]) {
                event_time = t;
                i += 2;
                continue;
            }
        } else if let Ok(t) = parse_time(&token_lower) {
            event_time = t;
            i += 1;
            continue;
        } else if (token_lower == "for" || token_lower == "during") && i + 1 < tokens.len() {
            // Check if next token is duration like "1h" or "2" "hours"
            if let Ok(dur) = parse_duration(tokens[i + 1]) {
                duration = dur;
                i += 2;
                continue;
            } else if i + 2 < tokens.len() {
                let combined = format!("{}{}", tokens[i + 1], tokens[i + 2]);
                if let Ok(dur) = parse_duration(&combined) {
                    duration = dur;
                    i += 3;
                    continue;
                }
            }
        } else if let Ok(date) = NaiveDate::parse_from_str(token, "%Y-%m-%d") {
            event_date = date;
            i += 1;
            continue;
        } else if let Some(weekday) = parse_weekday(&token_lower) {
            let mut d = base_date + Duration::days(1);
            while d.weekday() != weekday {
                d += Duration::days(1);
            }
            event_date = d;
            i += 1;
            continue;
        }

        title_words.push(token.to_string());
        i += 1;
    }

    let summary = if title_words.is_empty() {
        "New Event".to_string()
    } else {
        title_words.join(" ")
    };

    let start = NaiveDateTime::new(event_date, event_time);
    let end = start + duration;

    Ok(ParsedEventInput {
        summary,
        start,
        end,
    })
}

fn parse_weekday(s: &str) -> Option<chrono::Weekday> {
    match s.trim_start_matches("next").trim() {
        "monday" | "mon" => Some(chrono::Weekday::Mon),
        "tuesday" | "tue" => Some(chrono::Weekday::Tue),
        "wednesday" | "wed" => Some(chrono::Weekday::Wed),
        "thursday" | "thu" => Some(chrono::Weekday::Thu),
        "friday" | "fri" => Some(chrono::Weekday::Fri),
        "saturday" | "sat" => Some(chrono::Weekday::Sat),
        "sunday" | "sun" => Some(chrono::Weekday::Sun),
        _ => None,
    }
}

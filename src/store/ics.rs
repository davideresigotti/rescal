use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use std::borrow::Cow;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub uid: String,
    pub calendar_id: String,
    pub summary: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
    pub all_day: bool,
    pub rrule: Option<String>,
    pub last_modified: Option<DateTime<Utc>>,
    pub created: Option<DateTime<Utc>>,
}

impl Event {
    pub fn new(
        uid: String,
        calendar_id: String,
        summary: String,
        start: NaiveDateTime,
        end: NaiveDateTime,
    ) -> Self {
        let now = Utc::now();
        Self {
            uid,
            calendar_id,
            summary,
            description: None,
            location: None,
            start,
            end,
            all_day: false,
            rrule: None,
            last_modified: Some(now),
            created: Some(now),
        }
    }

    pub fn touch(&mut self) {
        self.last_modified = Some(Utc::now());
    }

    pub fn duration_minutes(&self) -> i64 {
        (self.end - self.start).num_minutes()
    }

    /// Modify duration by delta_minutes (e.g. +15 or -15).
    /// Enforces minimum 15 minute duration.
    /// Returns true if changed, false if rejected due to minimum duration.
    pub fn resize_duration(&mut self, delta_minutes: i64) -> bool {
        let new_end = self.end + Duration::minutes(delta_minutes);
        if (new_end - self.start).num_minutes() >= 15 {
            self.end = new_end;
            self.last_modified = Some(Utc::now());
            true
        } else {
            false
        }
    }

    /// Shift event earlier or later by delta_minutes (e.g. +15 or -15),
    /// preserving the duration.
    pub fn shift_time(&mut self, delta_minutes: i64) {
        let dur = self.end - self.start;
        self.start += Duration::minutes(delta_minutes);
        self.end = self.start + dur;
        self.last_modified = Some(Utc::now());
    }

    /// Shift event to previous or next day by delta_days (e.g. -1 or +1),
    /// preserving the time of day and duration.
    pub fn shift_days(&mut self, delta_days: i64) {
        let dur = self.end - self.start;
        self.start += Duration::days(delta_days);
        self.end = self.start + dur;
        self.last_modified = Some(Utc::now());
    }

    /// Checks if this event's base (non-recurring) date span covers `target_date`.
    #[inline]
    pub fn occurs_on_base_span(&self, target_date: NaiveDate) -> bool {
        let start_date = self.start.date();
        let end_date = self.end.date();
        if self.start == self.end {
            start_date == target_date
        } else if end_date > start_date
            && self.end.time() == NaiveTime::from_hms_opt(0, 0, 0).unwrap_or_default()
        {
            (start_date..end_date).contains(&target_date)
        } else {
            start_date <= target_date && target_date <= end_date
        }
    }

    /// Checks if this event (or its recurrence rule) occurs on `target_date`.
    pub fn occurs_on(&self, target_date: NaiveDate) -> bool {
        if let Some(rrule_str) = &self.rrule
            && let Some(rule) = crate::store::recurrence::RecurrenceRule::parse(rrule_str)
            && rule.occurs_on(self.start, target_date)
        {
            return true;
        }
        self.occurs_on_base_span(target_date)
    }

    /// Returns summary formatted as a single line with whitespace normalized.
    pub fn clean_summary(&self) -> String {
        Self::sanitize_single_line_spaces(&self.summary)
    }

    /// Returns location formatted as a single line, joining multiline address parts with commas.
    pub fn clean_location(&self) -> Option<String> {
        self.location.as_ref().and_then(|l| {
            let s = Self::sanitize_location(l);
            if s.is_empty() {
                None
            } else {
                Some(s)
            }
        })
    }

    /// Normalizes any multiline string into a single line separated by single spaces.
    pub fn sanitize_single_line_spaces(s: &str) -> String {
        s.lines()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Normalizes a location (which may contain multiline address parts) into a clean comma-separated single line.
    pub fn sanitize_location(s: &str) -> String {
        let mut parts = Vec::new();
        for line in s.lines() {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                parts.push(trimmed.trim_end_matches(',').trim());
            }
        }
        parts.join(", ")
    }
}

pub struct IcsParser;

impl IcsParser {
    pub fn parse_file(path: &Path, calendar_id: &str) -> Result<Event> {
        let content = fs::read_to_string(path)
            .with_context(|| format!("Failed to read .ics file at {:?}", path))?;
        Self::parse_str(&content, calendar_id)
    }

    pub fn parse_str(content: &str, calendar_id: &str) -> Result<Event> {
        // Unfold lines as per RFC 5545: lines starting with space or tab continue previous line
        let unfolded = unfold_lines(content);

        let mut uid = None;
        let mut summary = String::new();
        let mut description = None;
        let mut location = None;
        let mut start = None;
        let mut end = None;
        let mut ics_duration: Option<Duration> = None;
        let mut all_day = false;
        let mut rrule = None;
        let mut last_modified = None;
        let mut created = None;
        let mut dtstamp = None;

        let mut in_vevent = false;
        let mut nested_depth: usize = 0;

        for line in unfolded.lines() {
            let line = line.trim();
            if line.len() >= 6 && line[..6].eq_ignore_ascii_case("BEGIN:") {
                if !in_vevent && line[6..].eq_ignore_ascii_case("VEVENT") {
                    in_vevent = true;
                } else if in_vevent {
                    nested_depth += 1;
                }
                continue;
            }
            if line.len() >= 4 && line[..4].eq_ignore_ascii_case("END:") {
                if in_vevent {
                    if nested_depth > 0 {
                        nested_depth -= 1;
                    } else if line[4..].eq_ignore_ascii_case("VEVENT") {
                        break;
                    }
                }
                continue;
            }

            if in_vevent
                && nested_depth == 0
                && let Some((key, val)) = split_prop(line)
            {
                let prop_name = key.split(';').next().unwrap_or(key);
                if prop_name.eq_ignore_ascii_case("UID") {
                    uid = Some(val.to_string());
                } else if prop_name.eq_ignore_ascii_case("SUMMARY") {
                    summary = unescape_ics_text(val);
                } else if prop_name.eq_ignore_ascii_case("DESCRIPTION") {
                    description = Some(unescape_ics_text(val));
                } else if prop_name.eq_ignore_ascii_case("LOCATION") {
                    location = Some(unescape_ics_text(val));
                } else if prop_name.eq_ignore_ascii_case("RRULE") {
                    rrule = Some(val.to_string());
                } else if prop_name.eq_ignore_ascii_case("DURATION") {
                    ics_duration = parse_ics_duration(val);
                } else if prop_name.eq_ignore_ascii_case("LAST-MODIFIED") {
                    last_modified = parse_ics_utc_datetime(val);
                } else if prop_name.eq_ignore_ascii_case("CREATED") {
                    created = parse_ics_utc_datetime(val);
                } else if prop_name.eq_ignore_ascii_case("DTSTAMP") {
                    dtstamp = parse_ics_utc_datetime(val);
                } else if prop_name.eq_ignore_ascii_case("DTSTART") {
                    let (dt, is_all_day) = parse_ics_datetime(val, key)?;
                    start = Some(dt);
                    all_day = is_all_day;
                } else if prop_name.eq_ignore_ascii_case("DTEND") {
                    let (dt, _) = parse_ics_datetime(val, key)?;
                    end = Some(dt);
                }
            }
        }

        let uid = uid.ok_or_else(|| anyhow!("VEVENT missing UID"))?;
        let start = start.ok_or_else(|| anyhow!("VEVENT missing DTSTART"))?;
        let end = end
            .or_else(|| ics_duration.map(|d| start + d))
            .unwrap_or_else(|| {
                if all_day {
                    start + Duration::days(1)
                } else {
                    start + Duration::hours(1)
                }
            });

        let last_modified = last_modified.or(dtstamp).or(created);

        Ok(Event {
            uid,
            calendar_id: calendar_id.to_string(),
            summary: if summary.is_empty() {
                "Untitled Event".to_string()
            } else {
                summary
            },
            description,
            location,
            start,
            end,
            all_day,
            rrule,
            last_modified,
            created,
        })
    }

    pub fn serialize_to_ics(event: &Event) -> String {
        let now_utc = Utc::now();
        let dtstamp = event.last_modified.unwrap_or(now_utc).format("%Y%m%dT%H%M%SZ").to_string();
        let last_mod_line = if let Some(lm) = event.last_modified {
            format!("LAST-MODIFIED:{}\r\n", lm.format("%Y%m%dT%H%M%SZ"))
        } else {
            format!("LAST-MODIFIED:{}\r\n", dtstamp)
        };
        let created_line = if let Some(c) = event.created {
            format!("CREATED:{}\r\n", c.format("%Y%m%dT%H%M%SZ"))
        } else {
            format!("CREATED:{}\r\n", dtstamp)
        };

        let dtstart = if event.all_day {
            format!("DTSTART;VALUE=DATE:{}", event.start.format("%Y%m%d"))
        } else {
            format!("DTSTART:{}", event.start.format("%Y%m%dT%H%M%S"))
        };

        let dtend = if event.all_day {
            format!("DTEND;VALUE=DATE:{}", event.end.format("%Y%m%d"))
        } else {
            format!("DTEND:{}", event.end.format("%Y%m%dT%H%M%S"))
        };

        let summary_escaped = escape_ics_text(&event.summary);
        let desc_line = event
            .description
            .as_ref()
            .map(|d| format!("DESCRIPTION:{}\r\n", escape_ics_text(d)))
            .unwrap_or_default();
        let loc_line = event
            .location
            .as_ref()
            .map(|l| format!("LOCATION:{}\r\n", escape_ics_text(l)))
            .unwrap_or_default();
        let rrule_line = event
            .rrule
            .as_ref()
            .map(|r| format!("RRULE:{}\r\n", r))
            .unwrap_or_default();

        format!(
            "BEGIN:VCALENDAR\r\n\
             VERSION:2.0\r\n\
             PRODID:-//rescal//rescal terminal calendar//EN\r\n\
             BEGIN:VEVENT\r\n\
             UID:{}\r\n\
             DTSTAMP:{}\r\n\
             {}{}\
             {}\r\n\
             {}\r\n\
             SUMMARY:{}\r\n\
             {}{}{}\
             STATUS:CONFIRMED\r\n\
             END:VEVENT\r\n\
             END:VCALENDAR\r\n",
            event.uid, dtstamp, created_line, last_mod_line, dtstart, dtend, summary_escaped, desc_line, loc_line, rrule_line
        )
    }

    /// Serializes an event for CalDAV uploads, converting local wall-clock times to UTC `Z`
    /// so remote servers store an unambiguous instant.
    pub fn serialize_to_ics_utc(event: &Event) -> String {
        let now_utc = Utc::now();
        let dtstamp = event.last_modified.unwrap_or(now_utc).format("%Y%m%dT%H%M%SZ").to_string();
        let last_mod_line = if let Some(lm) = event.last_modified {
            format!("LAST-MODIFIED:{}\r\n", lm.format("%Y%m%dT%H%M%SZ"))
        } else {
            format!("LAST-MODIFIED:{}\r\n", dtstamp)
        };
        let created_line = if let Some(c) = event.created {
            format!("CREATED:{}\r\n", c.format("%Y%m%dT%H%M%SZ"))
        } else {
            format!("CREATED:{}\r\n", dtstamp)
        };

        let dtstart = if event.all_day {
            format!("DTSTART;VALUE=DATE:{}", event.start.format("%Y%m%d"))
        } else {
            format!("DTSTART:{}", local_naive_to_utc(event.start).format("%Y%m%dT%H%M%SZ"))
        };

        let dtend = if event.all_day {
            format!("DTEND;VALUE=DATE:{}", event.end.format("%Y%m%d"))
        } else {
            format!("DTEND:{}", local_naive_to_utc(event.end).format("%Y%m%dT%H%M%SZ"))
        };

        let summary_escaped = escape_ics_text(&event.summary);
        let desc_line = event
            .description
            .as_ref()
            .filter(|d| !d.is_empty())
            .map(|d| format!("DESCRIPTION:{}\r\n", escape_ics_text(d)))
            .unwrap_or_default();
        let loc_line = event
            .location
            .as_ref()
            .filter(|l| !l.is_empty())
            .map(|l| format!("LOCATION:{}\r\n", escape_ics_text(l)))
            .unwrap_or_default();
        let rrule_line = event
            .rrule
            .as_ref()
            .map(|r| format!("RRULE:{}\r\n", r))
            .unwrap_or_default();

        format!(
            "BEGIN:VCALENDAR\r\n\
             VERSION:2.0\r\n\
             PRODID:-//rescal//rescal terminal calendar//EN\r\n\
             BEGIN:VEVENT\r\n\
             UID:{}\r\n\
             DTSTAMP:{}\r\n\
             {}{}\
             {}\r\n\
             {}\r\n\
             SUMMARY:{}\r\n\
             {}{}{}\
             STATUS:CONFIRMED\r\n\
             END:VEVENT\r\n\
             END:VCALENDAR\r\n",
            event.uid, dtstamp, created_line, last_mod_line, dtstart, dtend, summary_escaped, desc_line, loc_line, rrule_line
        )
    }

    /// Merges local event fields into an existing remote VCALENDAR payload, preserving
    /// unmanaged properties (ATTENDEE, VALARM, X-* and any other extension fields).
    pub fn merge_remote_ics(remote_raw: &str, event: &Event) -> String {
        let unfolded = unfold_lines(remote_raw);
        let mut out: Vec<String> = Vec::new();
        let mut in_vevent = false;
        let mut nested_depth: usize = 0;
        let mut found_vevent = false;
        let now_utc = Utc::now();
        let dtstamp = event.last_modified.unwrap_or(now_utc).format("%Y%m%dT%H%M%SZ").to_string();
        let last_mod = event.last_modified.unwrap_or(now_utc).format("%Y%m%dT%H%M%SZ").to_string();

        for line in unfolded.lines() {
            let trimmed = line.trim();
            if trimmed.len() >= 6 && trimmed[..6].eq_ignore_ascii_case("BEGIN:") {
                if !in_vevent && trimmed[6..].eq_ignore_ascii_case("VEVENT") {
                    in_vevent = true;
                    found_vevent = true;
                    out.push("BEGIN:VEVENT".to_string());
                    continue;
                }
                if in_vevent {
                    nested_depth += 1;
                }
                out.push(line.to_string());
                continue;
            }
            if trimmed.len() >= 4 && trimmed[..4].eq_ignore_ascii_case("END:") && in_vevent {
                if nested_depth > 0 {
                    nested_depth -= 1;
                    out.push(line.to_string());
                    continue;
                }
                if trimmed[4..].eq_ignore_ascii_case("VEVENT") {
                    // Insert managed properties before END:VEVENT
                    out.push(format!("UID:{}", event.uid));
                    out.push(format!("DTSTAMP:{}", dtstamp));
                    out.push(format!("LAST-MODIFIED:{}", last_mod));
                    if event.all_day {
                        out.push(format!("DTSTART;VALUE=DATE:{}", event.start.format("%Y%m%d")));
                        out.push(format!("DTEND;VALUE=DATE:{}", event.end.format("%Y%m%d")));
                    } else {
                        out.push(format!("DTSTART:{}", local_naive_to_utc(event.start).format("%Y%m%dT%H%M%SZ")));
                        out.push(format!("DTEND:{}", local_naive_to_utc(event.end).format("%Y%m%dT%H%M%SZ")));
                    }
                    out.push(format!("SUMMARY:{}", escape_ics_text(&event.summary)));
                    if let Some(d) = event.description.as_ref().filter(|d| !d.is_empty()) {
                        out.push(format!("DESCRIPTION:{}", escape_ics_text(d)));
                    }
                    if let Some(l) = event.location.as_ref().filter(|l| !l.is_empty()) {
                        out.push(format!("LOCATION:{}", escape_ics_text(l)));
                    }
                    if let Some(r) = event.rrule.as_ref() {
                        out.push(format!("RRULE:{}", r));
                    }
                    out.push("END:VEVENT".to_string());
                    in_vevent = false;
                    continue;
                }
            }
            if in_vevent && nested_depth == 0 {
                let prop = trimmed.split([':', ';']).next().unwrap_or("");
                let managed = prop.eq_ignore_ascii_case("UID")
                    || prop.eq_ignore_ascii_case("DTSTAMP")
                    || prop.eq_ignore_ascii_case("LAST-MODIFIED")
                    || prop.eq_ignore_ascii_case("DTSTART")
                    || prop.eq_ignore_ascii_case("DTEND")
                    || prop.eq_ignore_ascii_case("DURATION")
                    || prop.eq_ignore_ascii_case("SUMMARY")
                    || prop.eq_ignore_ascii_case("DESCRIPTION")
                    || prop.eq_ignore_ascii_case("LOCATION")
                    || prop.eq_ignore_ascii_case("RRULE");
                if managed {
                    continue;
                }
            }
            out.push(line.to_string());
        }

        if !found_vevent {
            return Self::serialize_to_ics_utc(event);
        }
        let mut result = out.join("\r\n");
        result.push_str("\r\n");
        result
    }

    pub fn has_recurrence_id(content: &str) -> bool {
        unfold_lines(content).lines().any(|line| {
            line.trim()
                .split([':', ';'])
                .next()
                .map(|p| p.eq_ignore_ascii_case("RECURRENCE-ID"))
                .unwrap_or(false)
        })
    }

    pub fn file_name_for_uid(uid: &str) -> String {
        let sanitized: String = uid
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '@') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let trimmed = sanitized.trim_matches('.');
        if trimmed.is_empty() {
            "event".to_string()
        } else {
            trimmed.to_string()
        }
    }

    pub fn write_to_file(event: &Event, calendar_dir: &Path) -> Result<()> {
        fs::create_dir_all(calendar_dir)
            .with_context(|| format!("Failed to create calendar dir {:?}", calendar_dir))?;
        let safe_uid = Self::file_name_for_uid(&event.uid);
        let filename = format!("{}.ics", safe_uid);
        let file_path = calendar_dir.join(&filename);
        let tmp_filename = format!(".tmp_{}.ics", safe_uid);
        let tmp_path = calendar_dir.join(&tmp_filename);
        let ics_data = Self::serialize_to_ics(event);
        fs::write(&tmp_path, ics_data)
            .with_context(|| format!("Failed to write temporary event ics file {:?}", tmp_path))?;
        fs::rename(&tmp_path, &file_path)
            .with_context(|| format!("Failed to atomically rename {:?} to {:?}", tmp_path, file_path))?;
        Ok(())
    }

    pub fn delete_file(uid: &str, calendar_dir: &Path) -> Result<()> {
        let safe_uid = Self::file_name_for_uid(uid);
        let filename = format!("{}.ics", safe_uid);
        let file_path = calendar_dir.join(filename);
        if file_path.exists() {
            fs::remove_file(&file_path)
                .with_context(|| format!("Failed to delete event ics file {:?}", file_path))?;
        }
        Ok(())
    }
}

fn local_naive_to_utc(naive: NaiveDateTime) -> DateTime<Utc> {
    match Local.from_local_datetime(&naive) {
        chrono::LocalResult::Single(dt) => dt.with_timezone(&Utc),
        chrono::LocalResult::Ambiguous(earliest, _) => earliest.with_timezone(&Utc),
        chrono::LocalResult::None => naive.and_utc(),
    }
}

fn unfold_lines(content: &str) -> Cow<'_, str> {
    if !content.contains("\n ") && !content.contains("\n\t") {
        return Cow::Borrowed(content);
    }
    let mut unfolded = String::with_capacity(content.len());
    for line in content.lines() {
        if (line.starts_with(' ') || line.starts_with('\t')) && !unfolded.is_empty() {
            unfolded.push_str(&line[1..]);
        } else {
            if !unfolded.is_empty() {
                unfolded.push('\n');
            }
            unfolded.push_str(line);
        }
    }
    Cow::Owned(unfolded)
}

/// Split an ICS content line into `(property_and_params, value)`, ignoring `:` inside double quotes.
fn split_prop(line: &str) -> Option<(&str, &str)> {
    let mut in_quotes = false;
    for (idx, b) in line.bytes().enumerate() {
        match b {
            b'"' => in_quotes = !in_quotes,
            b':' if !in_quotes => return Some((&line[..idx], &line[idx + 1..])),
            _ => {}
        }
    }
    None
}

#[inline]
fn parse_u32_digits(bytes: &[u8]) -> Option<u32> {
    let mut val = 0u32;
    for &b in bytes {
        if !b.is_ascii_digit() {
            return None;
        }
        val = val * 10 + (b - b'0') as u32;
    }
    Some(val)
}

#[inline]
fn parse_ascii_date(bytes: &[u8]) -> Option<NaiveDate> {
    if bytes.len() != 8 {
        return None;
    }
    let y = parse_u32_digits(&bytes[0..4])? as i32;
    let m = parse_u32_digits(&bytes[4..6])?;
    let d = parse_u32_digits(&bytes[6..8])?;
    NaiveDate::from_ymd_opt(y, m, d)
}

#[inline]
fn parse_ascii_datetime(bytes: &[u8]) -> Option<NaiveDateTime> {
    if bytes.len() == 15 && bytes[8] == b'T' {
        let date = parse_ascii_date(&bytes[0..8])?;
        let h = parse_u32_digits(&bytes[9..11])?;
        let m = parse_u32_digits(&bytes[11..13])?;
        let s = parse_u32_digits(&bytes[13..15])?;
        let time = NaiveTime::from_hms_opt(h, m, s)?;
        Some(NaiveDateTime::new(date, time))
    } else if bytes.len() == 13 && bytes[8] == b'T' {
        let date = parse_ascii_date(&bytes[0..8])?;
        let h = parse_u32_digits(&bytes[9..11])?;
        let m = parse_u32_digits(&bytes[11..13])?;
        let time = NaiveTime::from_hms_opt(h, m, 0)?;
        Some(NaiveDateTime::new(date, time))
    } else {
        None
    }
}

fn header_has_value_date(prop_header: &str) -> bool {
    let bytes = prop_header.as_bytes();
    const NEEDLE: &[u8] = b"VALUE=DATE";
    bytes
        .windows(NEEDLE.len())
        .any(|w| w.eq_ignore_ascii_case(NEEDLE))
}

/// Parses an RFC 5545 ISO-8601 duration such as `PT1H30M`, `P1D`, `P2W`, or `P1DT2H`.
fn parse_ics_duration(val: &str) -> Option<Duration> {
    let mut s = val.trim();
    if s.is_empty() {
        return None;
    }
    let negative = if let Some(rest) = s.strip_prefix('-') {
        s = rest;
        true
    } else if let Some(rest) = s.strip_prefix('+') {
        s = rest;
        false
    } else {
        false
    };
    let s = s.strip_prefix('P').or_else(|| s.strip_prefix('p'))?;
    if s.is_empty() {
        return None;
    }

    let mut total_secs = 0i64;
    let mut in_time = false;
    let mut num = 0i64;
    let mut has_digit = false;
    let mut saw_unit = false;

    for b in s.bytes() {
        if b.is_ascii_digit() {
            num = num.checked_mul(10)?.checked_add((b - b'0') as i64)?;
            has_digit = true;
            continue;
        }
        match b.to_ascii_uppercase() {
            b'T' if !in_time && !has_digit => {
                in_time = true;
            }
            b'W' if !in_time && has_digit => {
                total_secs = total_secs.checked_add(num.checked_mul(7 * 86_400)?)?;
                num = 0;
                has_digit = false;
                saw_unit = true;
            }
            b'D' if !in_time && has_digit => {
                total_secs = total_secs.checked_add(num.checked_mul(86_400)?)?;
                num = 0;
                has_digit = false;
                saw_unit = true;
            }
            b'H' if in_time && has_digit => {
                total_secs = total_secs.checked_add(num.checked_mul(3_600)?)?;
                num = 0;
                has_digit = false;
                saw_unit = true;
            }
            b'M' if in_time && has_digit => {
                total_secs = total_secs.checked_add(num.checked_mul(60)?)?;
                num = 0;
                has_digit = false;
                saw_unit = true;
            }
            b'S' if in_time && has_digit => {
                total_secs = total_secs.checked_add(num)?;
                num = 0;
                has_digit = false;
                saw_unit = true;
            }
            _ => return None,
        }
    }

    if !saw_unit || has_digit {
        return None;
    }
    if negative {
        total_secs = -total_secs;
    }
    Some(Duration::seconds(total_secs))
}

fn parse_ics_datetime(val: &str, prop_header: &str) -> Result<(NaiveDateTime, bool)> {
    let val = val.trim();
    if header_has_value_date(prop_header) || val.len() == 8 {
        // YYYYMMDD
        let date = parse_ascii_date(val.as_bytes())
            .or_else(|| NaiveDate::parse_from_str(val, "%Y%m%d").ok())
            .with_context(|| format!("Failed to parse date '{}'", val))?;
        let time = NaiveTime::from_hms_opt(0, 0, 0).ok_or_else(|| anyhow!("Invalid time"))?;
        return Ok((NaiveDateTime::new(date, time), true));
    }

    // Check if ends with 'Z' (UTC): convert to the machine's local wall-clock time.
    if let Some(trimmed) = val.strip_suffix('Z') {
        if let Some(dt) = parse_ascii_datetime(trimmed.as_bytes()) {
            let utc_dt: DateTime<Utc> = DateTime::from_naive_utc_and_offset(dt, Utc);
            return Ok((utc_dt.with_timezone(&Local).naive_local(), false));
        }
        if let Ok(dt) = DateTime::parse_from_rfc3339(val) {
            return Ok((dt.with_timezone(&Local).naive_local(), false));
        }
    }

    // Local YYYYMMDDTHHMMSS or YYYYMMDDTHHMM
    if let Some(dt) = parse_ascii_datetime(val.as_bytes()) {
        return Ok((dt, false));
    }

    Err(anyhow!("Unsupported ICS datetime format: '{}'", val))
}

pub fn parse_ics_utc_datetime(val: &str) -> Option<DateTime<Utc>> {
    let clean = val.trim();
    let s = clean.strip_suffix('Z').unwrap_or(clean);
    if let Some(dt) = parse_ascii_datetime(s.as_bytes()) {
        return Some(DateTime::from_naive_utc_and_offset(dt, Utc));
    }
    if let Some(d) = parse_ascii_date(s.as_bytes()) {
        let dt = d.and_hms_opt(0, 0, 0)?;
        return Some(DateTime::from_naive_utc_and_offset(dt, Utc));
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(clean) {
        return Some(dt.with_timezone(&Utc));
    }
    None
}

/// Zero-allocation case-insensitive substring check for ASCII inputs,
/// falling back to Unicode lowercase comparison otherwise.
#[inline]
pub fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle.is_ascii() {
        let h = haystack.as_bytes();
        let n = needle.as_bytes();
        if n.len() > h.len() {
            return false;
        }
        h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
    } else {
        haystack.to_lowercase().contains(&needle.to_lowercase())
    }
}

fn escape_ics_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str(r"\\"),
            ';' => out.push_str(r"\;"),
            ',' => out.push_str(r"\,"),
            '\n' => out.push_str(r"\n"),
            '\r' => {}
            _ => out.push(c),
        }
    }
    out
}

fn unescape_ics_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(&next) = chars.peek() {
                match next {
                    'n' | 'N' => {
                        chars.next();
                        out.push('\n');
                    }
                    '\\' => {
                        chars.next();
                        out.push('\\');
                    }
                    ';' => {
                        chars.next();
                        out.push(';');
                    }
                    ',' => {
                        chars.next();
                        out.push(',');
                    }
                    _ => {
                        out.push(c);
                    }
                }
            } else {
                out.push(c);
            }
        } else {
            out.push(c);
        }
    }
    out
}

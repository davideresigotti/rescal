use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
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

    /// Checks if this event (or its recurrence rule) occurs on `target_date`.
    pub fn occurs_on(&self, target_date: NaiveDate) -> bool {
        let start_date = self.start.date();
        let end_date = self.end.date();
        if let Some(rrule_str) = &self.rrule
            && let Some(rule) = crate::store::recurrence::RecurrenceRule::parse(rrule_str)
            && rule.occurs_on(self.start, target_date)
        {
            return true;
        }

        if self.start == self.end {
            start_date == target_date
        } else if end_date > start_date && self.end.time() == NaiveTime::from_hms_opt(0, 0, 0).unwrap_or_default() {
            (start_date..end_date).contains(&target_date)
        } else {
            start_date <= target_date && target_date <= end_date
        }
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
        let mut all_day = false;
        let mut rrule = None;
        let mut last_modified = None;
        let mut created = None;
        let mut dtstamp = None;

        let mut in_vevent = false;

        for line in unfolded.lines() {
            let line = line.trim();
            if line.eq_ignore_ascii_case("BEGIN:VEVENT") {
                in_vevent = true;
                continue;
            }
            if line.eq_ignore_ascii_case("END:VEVENT") {
                break;
            }

            if in_vevent
                && let Some((key, val)) = split_prop(line)
            {
                let key_upper = key.to_ascii_uppercase();
                if key_upper == "UID" {
                    uid = Some(val.to_string());
                } else if key_upper == "SUMMARY" {
                    summary = unescape_ics_text(val);
                } else if key_upper == "DESCRIPTION" {
                    description = Some(unescape_ics_text(val));
                } else if key_upper == "LOCATION" {
                    location = Some(unescape_ics_text(val));
                } else if key_upper == "RRULE" {
                    rrule = Some(val.to_string());
                } else if key_upper.starts_with("LAST-MODIFIED") {
                    last_modified = parse_ics_utc_datetime(val);
                } else if key_upper.starts_with("CREATED") {
                    created = parse_ics_utc_datetime(val);
                } else if key_upper.starts_with("DTSTAMP") {
                    dtstamp = parse_ics_utc_datetime(val);
                } else if key_upper.starts_with("DTSTART") {
                    let (dt, is_all_day) = parse_ics_datetime(val, key)?;
                    start = Some(dt);
                    all_day = is_all_day;
                } else if key_upper.starts_with("DTEND") {
                    let (dt, _) = parse_ics_datetime(val, key)?;
                    end = Some(dt);
                }
            }
        }

        let uid = uid.ok_or_else(|| anyhow!("VEVENT missing UID"))?;
        let start = start.ok_or_else(|| anyhow!("VEVENT missing DTSTART"))?;
        let end = end.unwrap_or_else(|| {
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
        let mut found_vevent = false;
        let now_utc = Utc::now();
        let dtstamp = event.last_modified.unwrap_or(now_utc).format("%Y%m%dT%H%M%SZ").to_string();
        let last_mod = event.last_modified.unwrap_or(now_utc).format("%Y%m%dT%H%M%SZ").to_string();

        for line in unfolded.lines() {
            let trimmed = line.trim();
            if trimmed.eq_ignore_ascii_case("BEGIN:VEVENT") {
                in_vevent = true;
                found_vevent = true;
                out.push("BEGIN:VEVENT".to_string());
                continue;
            }
            if trimmed.eq_ignore_ascii_case("END:VEVENT") {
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
            if in_vevent {
                let prop = trimmed.split([':', ';']).next().unwrap_or("").to_ascii_uppercase();
                let managed = matches!(
                    prop.as_str(),
                    "UID" | "DTSTAMP" | "LAST-MODIFIED" | "DTSTART" | "DTEND" | "DURATION"
                        | "SUMMARY" | "DESCRIPTION" | "LOCATION" | "RRULE"
                );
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

fn unfold_lines(content: &str) -> String {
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
    unfolded
}

fn split_prop(line: &str) -> Option<(&str, &str)> {
    let colon_idx = line.find(':')?;
    let key_part = &line[..colon_idx];
    let val_part = &line[colon_idx + 1..];
    Some((key_part, val_part))
}

fn parse_ics_datetime(val: &str, prop_header: &str) -> Result<(NaiveDateTime, bool)> {
    let val = val.trim();
    if prop_header.to_ascii_uppercase().contains("VALUE=DATE") || val.len() == 8 {
        // YYYYMMDD
        let date = NaiveDate::parse_from_str(val, "%Y%m%d")
            .with_context(|| format!("Failed to parse date '{}'", val))?;
        let time = NaiveTime::from_hms_opt(0, 0, 0).ok_or_else(|| anyhow!("Invalid time"))?;
        return Ok((NaiveDateTime::new(date, time), true));
    }

    // Check if ends with 'Z' (UTC): convert to the machine's local wall-clock time.
    if let Some(trimmed) = val.strip_suffix('Z') {
        if let Ok(dt) = NaiveDateTime::parse_from_str(trimmed, "%Y%m%dT%H%M%S") {
            let utc_dt: DateTime<Utc> = DateTime::from_naive_utc_and_offset(dt, Utc);
            return Ok((utc_dt.with_timezone(&Local).naive_local(), false));
        }
        if let Ok(dt) = DateTime::parse_from_rfc3339(val) {
            return Ok((dt.with_timezone(&Local).naive_local(), false));
        }
    }

    // Local YYYYMMDDTHHMMSS
    if let Ok(dt) = NaiveDateTime::parse_from_str(val, "%Y%m%dT%H%M%S") {
        return Ok((dt, false));
    }

    // Try without seconds YYYYMMDDTHHMM
    if let Ok(dt) = NaiveDateTime::parse_from_str(val, "%Y%m%dT%H%M") {
        return Ok((dt, false));
    }

    Err(anyhow!("Unsupported ICS datetime format: '{}'", val))
}

pub fn parse_ics_utc_datetime(val: &str) -> Option<DateTime<Utc>> {
    let clean = val.trim();
    if let Ok(dt) = DateTime::parse_from_rfc3339(clean) {
        return Some(dt.with_timezone(&Utc));
    }
    let s = clean.trim_end_matches('Z');
    if let Ok(dt) = NaiveDateTime::parse_from_str(s, "%Y%m%dT%H%M%S") {
        Some(DateTime::from_naive_utc_and_offset(dt, Utc))
    } else if let Ok(d) = NaiveDate::parse_from_str(s, "%Y%m%d") {
        let dt = d.and_hms_opt(0, 0, 0)?;
        Some(DateTime::from_naive_utc_and_offset(dt, Utc))
    } else {
        None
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

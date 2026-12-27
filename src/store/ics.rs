//! RFC 5545 iCalendar codec.
//!
//! Parsing is lossless for anything rescal does not interpret: unknown VEVENT
//! properties and sub-components (VALARM, ATTENDEE, ...) and calendar-level
//! components (VTIMEZONE, X-WR-*) are kept verbatim and written back, so
//! editing an event created by another client never strips its data.
//!
//! Time zones: UTC (`Z`) and `TZID` values are converted to the system's local
//! time on read. On write, an event keeps its original `TZID` when it had one;
//! otherwise recurring series are written as floating local time (so they keep
//! their wall-clock time across DST) and single events as UTC.

use super::event::{CalendarObject, Event, file_name_for_uid};
use anyhow::{Result, anyhow, bail};
use chrono::{
    DateTime, Duration, Local, LocalResult, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc,
};
use std::borrow::Cow;
use std::collections::BTreeMap;

const PRODID: &str = "-//rescal//rescal terminal calendar//EN";

/// A content line `NAME;PARAM=VALUE:value`, borrowed from the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ContentLine<'a> {
    name: &'a str,
    /// Raw parameter section (`;TZID=Europe/Rome;VALUE=DATE`), parsed on demand.
    params: &'a str,
    value: &'a str,
}

impl<'a> ContentLine<'a> {
    fn parse(line: &'a str) -> Option<Self> {
        let mut in_quotes = false;
        let colon = line.char_indices().find_map(|(i, c)| match c {
            '"' => {
                in_quotes = !in_quotes;
                None
            }
            ':' if !in_quotes => Some(i),
            _ => None,
        })?;
        let head = &line[..colon];
        let (name, params) = head.split_at(head.find(';').unwrap_or(head.len()));
        let name = name.trim();
        (!name.is_empty()).then_some(Self {
            name,
            params,
            value: &line[colon + 1..],
        })
    }

    /// Upper-cased property name (borrowed when already upper case).
    fn upper_name(&self) -> Cow<'a, str> {
        if self.name.bytes().any(|b| b.is_ascii_lowercase()) {
            Cow::Owned(self.name.to_ascii_uppercase())
        } else {
            Cow::Borrowed(self.name)
        }
    }

    fn param(&self, key: &str) -> Option<&'a str> {
        split_unquoted(self.params, ';').into_iter().find_map(|p| {
            let (k, v) = p.split_once('=')?;
            k.trim()
                .eq_ignore_ascii_case(key)
                .then(|| v.trim().trim_matches('"'))
        })
    }
}

fn split_unquoted(s: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut in_quotes = false;
    let mut start = 0;
    for (i, c) in s.char_indices() {
        if c == '"' {
            in_quotes = !in_quotes;
        } else if c == sep && !in_quotes {
            out.push(&s[start..i]);
            start = i + c.len_utf8();
        }
    }
    out.push(&s[start..]);
    out
}

/// Joins folded lines (RFC 5545 §3.1) and drops blank lines. Lines are only
/// copied when they actually were folded.
fn unfold(text: &str) -> Vec<Cow<'_, str>> {
    let mut lines: Vec<Cow<str>> = Vec::new();
    for raw in text.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(rest) = raw.strip_prefix([' ', '\t'])
            && let Some(last) = lines.last_mut()
        {
            last.to_mut().push_str(rest);
            continue;
        }
        if !raw.trim().is_empty() {
            lines.push(Cow::Borrowed(raw));
        }
    }
    lines
}

/// `Some(name)` if `line` is `BEGIN:<name>` (case-insensitive).
fn begin_of(line: &str) -> Option<&str> {
    let line = line.trim();
    line.get(..6)
        .filter(|p| p.eq_ignore_ascii_case("BEGIN:"))
        .map(|_| line[6..].trim())
}

/// `Some(name)` if `line` is `END:<name>` (case-insensitive).
fn end_of(line: &str) -> Option<&str> {
    let line = line.trim();
    line.get(..4)
        .filter(|p| p.eq_ignore_ascii_case("END:"))
        .map(|_| line[4..].trim())
}

/// Parses an iCalendar document into calendar objects grouped by UID.
///
/// `file_name` is used for the object when the document holds a single UID;
/// documents bundling several UIDs get one object (and file name) per UID.
pub fn parse_objects(
    text: &str,
    calendar_id: &str,
    file_name: Option<&str>,
) -> Result<Vec<CalendarObject>> {
    let lines = unfold(text);
    let mut preamble: Vec<String> = Vec::new();
    let mut vevents: Vec<&[Cow<str>]> = Vec::new();
    let mut i = 0;
    let mut saw_calendar = false;

    while i < lines.len() {
        let line = &lines[i];
        if let Some(component) = begin_of(line) {
            if component.eq_ignore_ascii_case("VCALENDAR") {
                saw_calendar = true;
                i += 1;
                continue;
            }
            let end = find_component_end(&lines, i, component)?;
            if component.eq_ignore_ascii_case("VEVENT") {
                vevents.push(&lines[i + 1..end]);
            } else {
                preamble.extend(lines[i..=end].iter().map(|l| l.to_string()));
            }
            i = end + 1;
            continue;
        }
        if end_of(line).is_some() {
            i += 1;
            continue;
        }
        let keep = ContentLine::parse(line).is_some_and(|cl| {
            !(cl.name.eq_ignore_ascii_case("VERSION") || cl.name.eq_ignore_ascii_case("PRODID"))
        });
        if keep {
            preamble.push(line.to_string());
        }
        i += 1;
    }
    if !saw_calendar {
        bail!("not an iCalendar document (missing BEGIN:VCALENDAR)");
    }

    let mut by_uid: BTreeMap<String, Vec<Event>> = BTreeMap::new();
    let mut order = Vec::new();
    for body in vevents {
        let event = parse_vevent(body, calendar_id)?;
        if !by_uid.contains_key(&event.uid) {
            order.push(event.uid.clone());
        }
        by_uid.entry(event.uid.clone()).or_default().push(event);
    }

    let single = order.len() == 1;
    Ok(order
        .into_iter()
        .filter_map(|uid| {
            let mut events = by_uid.remove(&uid)?;
            events.sort_by_key(|e| e.recurrence_id);
            Some(CalendarObject {
                calendar_id: calendar_id.to_string(),
                file_name: match file_name {
                    Some(name) if single => name.to_string(),
                    _ => file_name_for_uid(&uid),
                },
                uid,
                events,
                preamble: preamble.clone(),
            })
        })
        .collect())
}

/// Parses a document that must contain exactly one calendar object.
pub fn parse_object(
    text: &str,
    calendar_id: &str,
    file_name: Option<&str>,
) -> Result<CalendarObject> {
    let mut objects = parse_objects(text, calendar_id, file_name)?;
    match objects.len() {
        1 => Ok(objects.remove(0)),
        0 => bail!("iCalendar document contains no VEVENT"),
        n => bail!("iCalendar document contains {} different UIDs", n),
    }
}

fn find_component_end(lines: &[Cow<str>], begin: usize, component: &str) -> Result<usize> {
    let mut depth = 0usize;
    for (j, line) in lines.iter().enumerate().skip(begin) {
        if begin_of(line).is_some() {
            depth += 1;
        } else if let Some(name) = end_of(line) {
            depth -= 1;
            if depth == 0 {
                if !name.eq_ignore_ascii_case(component) {
                    bail!("mismatched END for BEGIN:{}", component);
                }
                return Ok(j);
            }
        }
    }
    bail!("unterminated BEGIN:{}", component)
}

fn parse_vevent(body: &[Cow<str>], calendar_id: &str) -> Result<Event> {
    let mut uid = None;
    let mut summary = String::new();
    let mut description = None;
    let mut location = None;
    let mut start = None;
    let mut end = None;
    let mut duration = None;
    let mut all_day = false;
    let mut tzid = None;
    let mut rrule = None;
    let mut exdates = Vec::new();
    let mut recurrence_id = None;
    let mut status = None;
    let mut last_modified = None;
    let mut created = None;
    let mut dtstamp = None;
    let mut extra = Vec::new();

    let mut i = 0;
    while i < body.len() {
        let line: &str = &body[i];
        if let Some(component) = begin_of(line) {
            let end_idx = find_component_end(body, i, component)?;
            extra.extend(body[i..=end_idx].iter().map(|l| l.to_string()));
            i = end_idx + 1;
            continue;
        }
        i += 1;
        let Some(cl) = ContentLine::parse(line) else {
            continue;
        };
        match &*cl.upper_name() {
            "UID" => uid = Some(cl.value.trim().to_string()),
            "SUMMARY" => summary = unescape_text(cl.value),
            "DESCRIPTION" => description = Some(unescape_text(cl.value)),
            "LOCATION" => location = Some(unescape_text(cl.value)),
            "STATUS" => status = Some(cl.value.trim().to_ascii_uppercase()),
            "RRULE" => rrule = Some(cl.value.trim().to_string()),
            "DTSTART" => {
                let (dt, is_date) = parse_date_time(&cl, cl.value)?;
                start = Some(dt);
                all_day = is_date;
                tzid = cl
                    .param("TZID")
                    .filter(|z| resolve_tz(z).is_some())
                    .map(str::to_string);
            }
            "DTEND" => end = Some(parse_date_time(&cl, cl.value)?.0),
            "DURATION" => duration = parse_duration(cl.value.trim()),
            "RECURRENCE-ID" => recurrence_id = Some(parse_date_time(&cl, cl.value)?.0),
            "EXDATE" => {
                for value in cl.value.split(',') {
                    exdates.push(parse_date_time(&cl, value)?.0);
                }
            }
            "LAST-MODIFIED" => last_modified = parse_utc_stamp(cl.value),
            "CREATED" => created = parse_utc_stamp(cl.value),
            "DTSTAMP" => dtstamp = parse_utc_stamp(cl.value),
            _ => extra.push(line.to_string()),
        }
    }

    let uid = uid.ok_or_else(|| anyhow!("VEVENT missing UID"))?;
    let start = start.ok_or_else(|| anyhow!("VEVENT '{}' missing DTSTART", uid))?;
    let end = end
        .or_else(|| duration.map(|d| start + d))
        .unwrap_or_else(|| {
            if all_day {
                start + Duration::days(1)
            } else {
                start
            }
        });

    Ok(Event {
        uid,
        calendar_id: calendar_id.to_string(),
        recurrence_id,
        summary: if summary.is_empty() {
            "Untitled Event".to_string()
        } else {
            summary
        },
        description,
        location,
        start,
        end: end.max(start),
        all_day,
        rrule,
        exdates,
        status,
        tzid,
        last_modified: last_modified.or(dtstamp).or(created),
        created,
        extra,
    })
}

fn resolve_tz(tzid: &str) -> Option<chrono_tz::Tz> {
    tzid.trim().trim_start_matches('/').parse().ok()
}

/// Converts a wall-clock time in `tz` to local time.
fn tz_to_local<Tz: TimeZone>(tz: &Tz, naive: NaiveDateTime) -> NaiveDateTime {
    match tz.from_local_datetime(&naive) {
        LocalResult::Single(dt) | LocalResult::Ambiguous(dt, _) => {
            dt.with_timezone(&Local).naive_local()
        }
        // Non-existent wall time (DST gap): interpret one hour later.
        LocalResult::None => tz_to_local(tz, naive + Duration::hours(1)),
    }
}

/// Converts local wall-clock time to UTC.
pub fn local_to_utc(naive: NaiveDateTime) -> DateTime<Utc> {
    match Local.from_local_datetime(&naive) {
        LocalResult::Single(dt) | LocalResult::Ambiguous(dt, _) => dt.with_timezone(&Utc),
        LocalResult::None => local_to_utc(naive + Duration::hours(1)) - Duration::hours(1),
    }
}

pub fn utc_to_local(utc: DateTime<Utc>) -> NaiveDateTime {
    utc.with_timezone(&Local).naive_local()
}

/// Fast path for the fixed-width basic formats `YYYYMMDD`, `YYYYMMDDTHHMM`
/// and `YYYYMMDDTHHMMSS` (no `Z`). Returns `None` for anything else.
fn parse_basic(value: &str) -> Option<NaiveDateTime> {
    let b = value.as_bytes();
    let num = |range: std::ops::Range<usize>| -> Option<u32> {
        b.get(range)?.iter().try_fold(0u32, |acc, &d| {
            d.is_ascii_digit().then(|| acc * 10 + u32::from(d - b'0'))
        })
    };
    let date = NaiveDate::from_ymd_opt(num(0..4)? as i32, num(4..6)?, num(6..8)?)?;
    let time = match b.len() {
        8 => NaiveTime::MIN,
        13 | 15 if b[8] | 0x20 == b't' => {
            let sec = if b.len() == 15 { num(13..15)? } else { 0 };
            NaiveTime::from_hms_opt(num(9..11)?, num(11..13)?, sec)?
        }
        _ => return None,
    };
    Some(date.and_time(time))
}

/// Parses a DATE or DATE-TIME property value into local time.
/// Returns `(value, is_date)`.
fn parse_date_time(cl: &ContentLine, value: &str) -> Result<(NaiveDateTime, bool)> {
    let value = value.trim();
    let invalid = || anyhow!("invalid date/time '{}' in {}", value, cl.name);
    let is_date = value.len() == 8
        || cl
            .param("VALUE")
            .is_some_and(|v| v.eq_ignore_ascii_case("DATE"));
    if is_date {
        let date = parse_basic(value.get(..8).unwrap_or(value)).ok_or_else(invalid)?;
        return Ok((date, true));
    }
    let (naive_str, utc) = match value.strip_suffix(['Z', 'z']) {
        Some(s) => (s, true),
        None => (value, false),
    };
    let naive = parse_basic(naive_str).ok_or_else(invalid)?;
    let local = if utc {
        utc_to_local(Utc.from_utc_datetime(&naive))
    } else if let Some(tz) = cl.param("TZID").and_then(resolve_tz) {
        tz_to_local(&tz, naive)
    } else {
        naive
    };
    Ok((local, false))
}

/// Parses `LAST-MODIFIED` / `CREATED` / `DTSTAMP` style UTC stamps.
pub fn parse_utc_stamp(value: &str) -> Option<DateTime<Utc>> {
    let v = value.trim();
    match parse_basic(v.trim_end_matches(['Z', 'z'])) {
        Some(dt) => Some(Utc.from_utc_datetime(&dt)),
        None => DateTime::parse_from_rfc3339(v)
            .ok()
            .map(|dt| dt.with_timezone(&Utc)),
    }
}

/// Parses an RFC 5545 DURATION such as `PT1H30M`, `P1D`, `-PT15M`, `P2W`.
pub fn parse_duration(value: &str) -> Option<Duration> {
    let (sign, rest) = match value.strip_prefix('-') {
        Some(r) => (-1, r),
        None => (1, value.strip_prefix('+').unwrap_or(value)),
    };
    let rest = rest.strip_prefix(['P', 'p'])?;
    let mut total = Duration::zero();
    let mut number = String::new();
    let mut in_time = false;
    for c in rest.chars() {
        match c.to_ascii_uppercase() {
            'T' => in_time = true,
            d if d.is_ascii_digit() => number.push(d),
            unit => {
                let n: i64 = number.parse().ok()?;
                number.clear();
                total += match (unit, in_time) {
                    ('W', false) => Duration::weeks(n),
                    ('D', false) => Duration::days(n),
                    ('H', true) => Duration::hours(n),
                    ('M', true) => Duration::minutes(n),
                    ('S', true) => Duration::seconds(n),
                    _ => return None,
                };
            }
        }
    }
    number.is_empty().then_some(total * sign)
}

fn unescape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(other @ ('\\' | ';' | ',' | ':' | '"')) => out.push(other),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn escape_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            _ => out.push(c),
        }
    }
    out
}

/// How DATE-TIME values of an object are written.
enum TimeMode<'a> {
    Utc,
    Floating,
    Zone(&'a str, chrono_tz::Tz),
}

impl TimeMode<'_> {
    fn format(&self, name: &str, dt: NaiveDateTime, all_day: bool) -> String {
        if all_day {
            return format!("{};VALUE=DATE:{}", name, dt.format("%Y%m%d"));
        }
        match self {
            TimeMode::Utc => format!("{}:{}", name, local_to_utc(dt).format("%Y%m%dT%H%M%SZ")),
            TimeMode::Floating => format!("{}:{}", name, dt.format("%Y%m%dT%H%M%S")),
            TimeMode::Zone(id, tz) => {
                let zoned = local_to_utc(dt).with_timezone(tz).naive_local();
                format!("{};TZID={}:{}", name, id, zoned.format("%Y%m%dT%H%M%S"))
            }
        }
    }
}

/// Serializes a calendar object as a complete VCALENDAR document (CRLF, folded).
pub fn serialize(object: &CalendarObject) -> String {
    let anchor = object.primary();
    let mode = match anchor
        .tzid
        .as_deref()
        .and_then(|id| resolve_tz(id).map(|tz| (id, tz)))
    {
        Some((id, tz)) => TimeMode::Zone(id, tz),
        None if anchor.rrule.is_some() || object.events.len() > 1 => TimeMode::Floating,
        None => TimeMode::Utc,
    };
    let stamp = |dt: DateTime<Utc>| dt.format("%Y%m%dT%H%M%SZ").to_string();
    let now = Utc::now();

    let mut lines: Vec<String> = vec![
        "BEGIN:VCALENDAR".into(),
        "VERSION:2.0".into(),
        format!("PRODID:{}", PRODID),
    ];
    lines.extend(object.preamble.iter().cloned());
    for ev in &object.events {
        lines.push("BEGIN:VEVENT".into());
        lines.push(format!("UID:{}", ev.uid));
        lines.push(format!("DTSTAMP:{}", stamp(now)));
        if let Some(c) = ev.created {
            lines.push(format!("CREATED:{}", stamp(c)));
        }
        lines.push(format!(
            "LAST-MODIFIED:{}",
            stamp(ev.last_modified.unwrap_or(now))
        ));
        if let Some(rid) = ev.recurrence_id {
            lines.push(mode.format("RECURRENCE-ID", rid, ev.all_day));
        }
        lines.push(mode.format("DTSTART", ev.start, ev.all_day));
        lines.push(mode.format("DTEND", ev.end, ev.all_day));
        lines.push(format!("SUMMARY:{}", escape_text(&ev.summary)));
        if let Some(d) = &ev.description {
            lines.push(format!("DESCRIPTION:{}", escape_text(d)));
        }
        if let Some(l) = &ev.location {
            lines.push(format!("LOCATION:{}", escape_text(l)));
        }
        if let Some(s) = &ev.status {
            lines.push(format!("STATUS:{}", s));
        }
        if let Some(r) = &ev.rrule {
            lines.push(format!("RRULE:{}", r));
        }
        for ex in &ev.exdates {
            lines.push(mode.format("EXDATE", *ex, ev.all_day));
        }
        lines.extend(ev.extra.iter().cloned());
        lines.push("END:VEVENT".into());
    }
    lines.push("END:VCALENDAR".into());

    let mut out = String::with_capacity(lines.iter().map(|l| l.len() + 4).sum());
    for line in &lines {
        fold_into(&mut out, line);
    }
    out
}

/// Appends `line` folded at 75 octets (RFC 5545 §3.1), never splitting a
/// UTF-8 character, terminated by CRLF.
fn fold_into(out: &mut String, line: &str) {
    let mut width = 0;
    for c in line.chars() {
        let len = c.len_utf8();
        if width + len > 75 {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(c);
        width += len;
    }
    out.push_str("\r\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dt(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
    }

    const FOREIGN: &str = "BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
PRODID:-//Example Corp//EN\r\n\
X-WR-CALNAME:Team\r\n\
BEGIN:VTIMEZONE\r\n\
TZID:Europe/Rome\r\n\
BEGIN:STANDARD\r\n\
DTSTART:19701025T030000\r\n\
TZOFFSETFROM:+0200\r\n\
TZOFFSETTO:+0100\r\n\
END:STANDARD\r\n\
END:VTIMEZONE\r\n\
BEGIN:VEVENT\r\n\
UID:series-1@example.com\r\n\
DTSTAMP:20260901T080000Z\r\n\
DTSTART;TZID=Europe/Rome:20260907T100000\r\n\
DURATION:PT45M\r\n\
SUMMARY:Team Standup\\, daily\r\n\
DESCRIPTION:Line one\\nLine two with a very long text that needs folding because it is lo\r\n\
\x20nger than seventy-five octets\r\n\
RRULE:FREQ=WEEKLY;BYDAY=MO,WE\r\n\
EXDATE;TZID=Europe/Rome:20260909T100000\r\n\
ATTENDEE;CN=\"Alex: Example\":mailto:user@example.com\r\n\
BEGIN:VALARM\r\n\
ACTION:DISPLAY\r\n\
TRIGGER:-PT10M\r\n\
END:VALARM\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:series-1@example.com\r\n\
RECURRENCE-ID;TZID=Europe/Rome:20260914T100000\r\n\
DTSTART;TZID=Europe/Rome:20260914T110000\r\n\
DTEND;TZID=Europe/Rome:20260914T114500\r\n\
SUMMARY:Team Standup (moved)\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

    #[test]
    fn parses_foreign_series_with_override() {
        let obj = parse_object(FOREIGN, "team", Some("abc.ics")).unwrap();
        assert_eq!(obj.uid, "series-1@example.com");
        assert_eq!(obj.file_name, "abc.ics");
        assert_eq!(obj.events.len(), 2);
        let master = obj.master().unwrap();
        assert_eq!(master.summary, "Team Standup, daily");
        assert!(
            master
                .description
                .as_deref()
                .unwrap()
                .contains("longer than seventy-five")
        );
        assert_eq!(master.duration_minutes(), 45);
        assert_eq!(master.rrule.as_deref(), Some("FREQ=WEEKLY;BYDAY=MO,WE"));
        assert_eq!(master.exdates.len(), 1);
        assert_eq!(master.tzid.as_deref(), Some("Europe/Rome"));
        assert!(master.extra.iter().any(|l| l.starts_with("ATTENDEE")));
        assert!(master.extra.iter().any(|l| l == "BEGIN:VALARM"));
        assert!(obj.preamble.iter().any(|l| l == "X-WR-CALNAME:Team"));
        assert!(obj.preamble.iter().any(|l| l == "BEGIN:VTIMEZONE"));
        assert!(obj.events[1].recurrence_id.is_some());
    }

    #[test]
    fn roundtrip_preserves_content() {
        let obj = parse_object(FOREIGN, "team", Some("abc.ics")).unwrap();
        let text = serialize(&obj);
        assert!(text.contains("TZID=Europe/Rome:20260907T100000"));
        assert!(text.contains("BEGIN:VALARM"));
        assert!(text.contains("ATTENDEE;CN=\"Alex: Example\":mailto:user@example.com"));
        assert!(text.lines().all(|l| l.len() <= 76), "lines must be folded");
        let back = parse_object(&text, "team", Some("abc.ics")).unwrap();
        assert_eq!(back.fingerprint(), obj.fingerprint());
        assert_eq!(back.preamble, obj.preamble);
    }

    #[test]
    fn single_event_written_as_utc_and_read_back_as_local() {
        let mut e = Event::new(
            "default",
            "Gym; legs, arms",
            dt("2026-09-08 10:00"),
            dt("2026-09-08 11:30"),
        );
        e.location = Some("Main St\n2nd floor".into());
        let obj = CalendarObject::new(e.clone());
        let text = serialize(&obj);
        assert!(text.contains("SUMMARY:Gym\\; legs\\, arms"));
        assert!(text.contains(&format!(
            "DTSTART:{}",
            local_to_utc(e.start).format("%Y%m%dT%H%M%SZ")
        )));
        let back = parse_object(&text, "default", None).unwrap();
        assert_eq!(back.events[0].start, e.start);
        assert_eq!(back.events[0].end, e.end);
        assert_eq!(back.events[0].location, e.location);
        assert_eq!(back.file_name, format!("{}.ics", e.uid));
    }

    #[test]
    fn legacy_floating_file_parses() {
        let legacy = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:abc\r\n\
DTSTART:20260908T100000\r\nDTEND:20260908T110000\r\nSUMMARY:Run\r\n\
LAST-MODIFIED:20260901T120000Z\r\nSTATUS:CONFIRMED\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let obj = parse_object(legacy, "default", Some("abc.ics")).unwrap();
        let e = &obj.events[0];
        assert_eq!(e.start, dt("2026-09-08 10:00"));
        assert_eq!(e.status.as_deref(), Some("CONFIRMED"));
        assert!(e.last_modified.is_some());
    }

    #[test]
    fn all_day_events() {
        let text = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:h\nDTSTART;VALUE=DATE:20261225\nSUMMARY:Holiday\nEND:VEVENT\nEND:VCALENDAR\n";
        let obj = parse_object(text, "h", None).unwrap();
        let e = &obj.events[0];
        assert!(e.all_day);
        assert_eq!(e.end, dt("2026-12-26 00:00"));
        assert!(serialize(&obj).contains("DTSTART;VALUE=DATE:20261225"));
    }

    #[test]
    fn bundles_split_by_uid() {
        let text = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a\nDTSTART:20260901T100000\nEND:VEVENT\n\
BEGIN:VEVENT\nUID:b\nDTSTART:20260902T100000\nEND:VEVENT\nEND:VCALENDAR\n";
        let objs = parse_objects(text, "c", Some("bundle.ics")).unwrap();
        assert_eq!(objs.len(), 2);
        assert_eq!(objs[0].file_name, "a.ics");
        assert_eq!(objs[1].file_name, "b.ics");
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse_objects("hello", "c", None).is_err());
        assert!(
            parse_object(
                "BEGIN:VCALENDAR\nBEGIN:VEVENT\nSUMMARY:x\nEND:VEVENT\nEND:VCALENDAR",
                "c",
                None
            )
            .is_err()
        );
    }

    #[test]
    fn basic_date_time_formats() {
        assert_eq!(parse_basic("20260908"), Some(dt("2026-09-08 00:00")));
        assert_eq!(parse_basic("20260908T1030"), Some(dt("2026-09-08 10:30")));
        assert_eq!(
            parse_basic("20260908t103005").map(|d| d.time().to_string()),
            Some("10:30:05".into())
        );
        for bad in [
            "2026090",
            "20261308",
            "20260908T25",
            "2026-09-08",
            "20260908X103000",
            "２０２６",
        ] {
            assert_eq!(parse_basic(bad), None, "{}", bad);
        }
        assert_eq!(
            parse_utc_stamp("2026-09-01T10:00:00+02:00")
                .unwrap()
                .to_rfc3339(),
            "2026-09-01T08:00:00+00:00"
        );
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("PT1H30M"), Some(Duration::minutes(90)));
        assert_eq!(parse_duration("P1D"), Some(Duration::days(1)));
        assert_eq!(parse_duration("P2W"), Some(Duration::weeks(2)));
        assert_eq!(parse_duration("-PT15M"), Some(Duration::minutes(-15)));
        assert_eq!(parse_duration("P1DT2H"), Some(Duration::hours(26)));
        assert_eq!(parse_duration("1H"), None);
    }

    #[test]
    fn folding_respects_utf8() {
        let mut out = String::new();
        fold_into(&mut out, &format!("SUMMARY:{}", "é".repeat(60)));
        for line in out.split("\r\n").filter(|l| !l.is_empty()) {
            assert!(line.len() <= 75);
        }
        assert_eq!(unfold(&out)[0], format!("SUMMARY:{}", "é".repeat(60)));
    }
}

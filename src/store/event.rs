//! Event model: a single VEVENT component, the calendar object (file) that
//! groups a recurring master with its overrides, and concrete occurrences.

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, Timelike, Utc};
use sha2::{Digest, Sha256};

/// Minimum event duration enforced by in-place resizing.
pub const MIN_DURATION_MINUTES: i64 = 15;

/// Stable identity of one VEVENT component within the store.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EventId {
    pub calendar_id: String,
    pub uid: String,
    /// Set for overrides of a single occurrence of a recurring event.
    pub recurrence_id: Option<NaiveDateTime>,
}

/// One VEVENT. All date-times are in the system's local time zone; the ICS
/// codec converts UTC and `TZID` values on the way in and out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub uid: String,
    pub calendar_id: String,
    pub recurrence_id: Option<NaiveDateTime>,
    pub summary: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
    pub all_day: bool,
    /// Raw RRULE value (without the `RRULE:` prefix).
    pub rrule: Option<String>,
    pub exdates: Vec<NaiveDateTime>,
    /// `CONFIRMED`, `TENTATIVE` or `CANCELLED`.
    pub status: Option<String>,
    /// Original `TZID` of DTSTART, re-used when writing so recurring series keep
    /// their wall-clock time across DST in other clients.
    pub tzid: Option<String>,
    pub last_modified: Option<DateTime<Utc>>,
    pub created: Option<DateTime<Utc>>,
    /// Properties and sub-components rescal does not interpret (alarms,
    /// attendees, categories, ...), preserved verbatim as unfolded lines.
    pub extra: Vec<String>,
}

impl Event {
    /// A new, timed event with a fresh UUID.
    pub fn new(
        calendar_id: impl Into<String>,
        summary: impl Into<String>,
        start: NaiveDateTime,
        end: NaiveDateTime,
    ) -> Self {
        let now = Utc::now();
        Self {
            uid: uuid::Uuid::new_v4().to_string(),
            calendar_id: calendar_id.into(),
            recurrence_id: None,
            summary: summary.into(),
            description: None,
            location: None,
            start,
            end,
            all_day: false,
            rrule: None,
            exdates: Vec::new(),
            status: None,
            tzid: None,
            last_modified: Some(now),
            created: Some(now),
            extra: Vec::new(),
        }
    }

    pub fn id(&self) -> EventId {
        EventId {
            calendar_id: self.calendar_id.clone(),
            uid: self.uid.clone(),
            recurrence_id: self.recurrence_id,
        }
    }

    /// A copy with a new UID, as a standalone (non-recurring, non-override) event.
    pub fn duplicate(&self) -> Self {
        let now = Utc::now();
        Self {
            uid: uuid::Uuid::new_v4().to_string(),
            recurrence_id: None,
            rrule: None,
            exdates: Vec::new(),
            last_modified: Some(now),
            created: Some(now),
            ..self.clone()
        }
    }

    pub fn duration(&self) -> Duration {
        self.end - self.start
    }

    pub fn duration_minutes(&self) -> i64 {
        self.duration().num_minutes()
    }

    pub fn is_cancelled(&self) -> bool {
        self.status
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case("CANCELLED"))
    }

    pub fn touch(&mut self) {
        self.last_modified = Some(Utc::now());
    }

    /// Moves the event to `start`, keeping its duration.
    pub fn move_to(&mut self, start: NaiveDateTime) {
        let duration = self.duration();
        self.start = start;
        self.end = start + duration;
        self.touch();
    }

    /// Changes DTEND by `delta_minutes`. Rejects (returns `false`) any change
    /// that would make the event shorter than [`MIN_DURATION_MINUTES`].
    pub fn resize(&mut self, delta_minutes: i64) -> bool {
        let new_end = self.end + Duration::minutes(delta_minutes);
        if (new_end - self.start).num_minutes() < MIN_DURATION_MINUTES {
            return false;
        }
        self.end = new_end;
        self.touch();
        true
    }

    /// Shifts start and end by `delta_minutes`, keeping the duration.
    pub fn shift_minutes(&mut self, delta_minutes: i64) {
        self.move_to(self.start + Duration::minutes(delta_minutes));
    }

    /// Shifts to another day at the same time, keeping the duration.
    pub fn shift_days(&mut self, delta_days: i64) {
        self.move_to(self.start + Duration::days(delta_days));
    }

    /// Dates this (non-recurring) event covers. An end at midnight is
    /// exclusive, so `22:00 → 00:00` and all-day events don't spill over.
    pub fn covered_dates(&self) -> impl Iterator<Item = NaiveDate> {
        let first = self.start.date();
        let last = if self.end <= self.start {
            first
        } else if self.end.time() == chrono::NaiveTime::MIN {
            (self.end.date() - Duration::days(1)).max(first)
        } else {
            self.end.date()
        };
        // Cap pathological spans from malformed data.
        let last = last.min(first + Duration::days(366));
        first.iter_days().take_while(move |d| *d <= last)
    }

    /// Single-line summary with whitespace normalized.
    pub fn clean_summary(&self) -> String {
        single_line(&self.summary)
    }

    /// Location on one line, joining multi-line address parts with commas.
    pub fn clean_location(&self) -> Option<String> {
        let joined = self
            .location
            .as_deref()?
            .lines()
            .map(|l| l.trim().trim_end_matches(',').trim())
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        (!joined.is_empty()).then_some(joined)
    }

    fn hash_into(&self, h: &mut Sha256) {
        let opt = |o: &Option<String>| o.clone().unwrap_or_default();
        // CONFIRMED is what servers report for events without a status.
        let status = self
            .status
            .clone()
            .filter(|s| !s.eq_ignore_ascii_case("CONFIRMED"));
        let fields = [
            self.uid.clone(),
            format!("{:?}", self.recurrence_id),
            self.summary.clone(),
            opt(&self.description),
            opt(&self.location),
            self.start.to_string(),
            self.end.to_string(),
            self.all_day.to_string(),
            opt(&self.rrule),
            format!("{:?}", self.exdates),
            opt(&status),
        ];
        for field in fields.iter().chain(self.extra.iter()) {
            h.update(field.as_bytes());
            h.update([0u8]);
        }
    }
}

/// Collapses a possibly multi-line string onto one line.
pub fn single_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One `.ics` file: a VEVENT (or recurring master plus overrides) sharing a UID,
/// together with calendar-level components such as VTIMEZONE.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarObject {
    pub calendar_id: String,
    pub uid: String,
    /// File name inside the calendar directory.
    pub file_name: String,
    /// Master first (no RECURRENCE-ID), then overrides.
    pub events: Vec<Event>,
    /// VCALENDAR-level lines and components other than VEVENTs (VTIMEZONE,
    /// X-WR-*, CALSCALE, ...), preserved verbatim.
    pub preamble: Vec<String>,
}

impl CalendarObject {
    pub fn new(event: Event) -> Self {
        Self {
            calendar_id: event.calendar_id.clone(),
            uid: event.uid.clone(),
            file_name: file_name_for_uid(&event.uid),
            events: vec![event],
            preamble: Vec::new(),
        }
    }

    pub fn master(&self) -> Option<&Event> {
        self.events.iter().find(|e| e.recurrence_id.is_none())
    }

    /// The component to use for display/sorting: the master, or the first override.
    pub fn primary(&self) -> &Event {
        self.master().unwrap_or(&self.events[0])
    }

    pub fn latest_modification(&self) -> Option<DateTime<Utc>> {
        self.events.iter().filter_map(|e| e.last_modified).max()
    }

    /// Content hash used by the sync engine to detect local edits. Ignores
    /// timestamps (DTSTAMP, LAST-MODIFIED, CREATED) so re-serializing an
    /// unchanged event never looks like an edit.
    pub fn fingerprint(&self) -> String {
        let mut h = Sha256::new();
        let mut events: Vec<&Event> = self.events.iter().collect();
        events.sort_by_key(|e| e.recurrence_id);
        for e in events {
            e.hash_into(&mut h);
            h.update([1u8]);
        }
        let digest = h.finalize();
        digest
            .iter()
            .take(16)
            .map(|b| format!("{:02x}", b))
            .collect()
    }
}

/// File name for a UID: filesystem-safe characters only.
pub fn file_name_for_uid(uid: &str) -> String {
    let safe: String = uid
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let safe = safe.trim_start_matches('.');
    format!("{}.ics", if safe.is_empty() { "event" } else { safe })
}

/// A concrete occurrence of an event on the calendar.
#[derive(Debug, Clone, Copy)]
pub struct Occurrence<'a> {
    pub event: &'a Event,
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
}

impl Occurrence<'_> {
    pub fn id(&self) -> EventId {
        self.event.id()
    }

    pub fn duration_minutes(&self) -> i64 {
        (self.end - self.start).num_minutes()
    }

    /// `[start, end)` minutes of this occurrence clipped to `day`
    /// (0..=1440), or `None` if it doesn't touch that day.
    pub fn minutes_on(&self, day: NaiveDate) -> Option<(i64, i64)> {
        let day_start = day.and_time(chrono::NaiveTime::MIN);
        let day_end = day_start + Duration::days(1);
        let start = self.start.max(day_start);
        let end = self.end.min(day_end).max(start);
        if self.start >= day_end || (self.end <= day_start && self.start < day_start) {
            return None;
        }
        Some((
            (start - day_start).num_minutes(),
            (end - day_start).num_minutes(),
        ))
    }

    /// `HH:MM - HH:MM` (or `ALL DAY`), marking an end on a later day with `(+Nd)`.
    pub fn time_range(&self) -> String {
        if self.event.all_day {
            return "All day".to_string();
        }
        let days = (self.end.date() - self.start.date()).num_days();
        let crosses = days > 0 && !(days == 1 && self.end.time() == chrono::NaiveTime::MIN);
        let suffix = if crosses {
            format!(" (+{}d)", days)
        } else {
            String::new()
        };
        format!(
            "{} - {}{}",
            self.start.format("%H:%M"),
            self.end.format("%H:%M"),
            suffix
        )
    }

    pub fn start_minutes(&self) -> i64 {
        i64::from(self.start.hour()) * 60 + i64::from(self.start.minute())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(d: &str, t: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(&format!("{} {}", d, t), "%Y-%m-%d %H:%M").unwrap()
    }

    #[test]
    fn resize_enforces_minimum() {
        let mut e = Event::new(
            "c",
            "Gym",
            at("2026-09-08", "10:00"),
            at("2026-09-08", "10:30"),
        );
        assert!(e.resize(-15));
        assert_eq!(e.duration_minutes(), 15);
        assert!(!e.resize(-15));
        assert_eq!(e.duration_minutes(), 15);
    }

    #[test]
    fn shifting_keeps_duration() {
        let mut e = Event::new(
            "c",
            "Gym",
            at("2026-09-08", "10:00"),
            at("2026-09-08", "11:00"),
        );
        e.shift_minutes(15);
        assert_eq!(e.start, at("2026-09-08", "10:15"));
        assert_eq!(e.end, at("2026-09-08", "11:15"));
        e.shift_days(-1);
        assert_eq!(e.start, at("2026-09-07", "10:15"));
    }

    #[test]
    fn covered_dates_treat_midnight_end_as_exclusive() {
        let e = Event::new(
            "c",
            "Late",
            at("2026-09-08", "22:00"),
            at("2026-09-09", "00:00"),
        );
        assert_eq!(e.covered_dates().count(), 1);
        let e = Event::new(
            "c",
            "Party",
            at("2026-09-08", "22:00"),
            at("2026-09-09", "02:00"),
        );
        assert_eq!(e.covered_dates().count(), 2);
    }

    #[test]
    fn occurrence_minutes_are_clipped_per_day() {
        let e = Event::new(
            "c",
            "Party",
            at("2026-09-08", "22:00"),
            at("2026-09-09", "02:00"),
        );
        let occ = Occurrence {
            event: &e,
            start: e.start,
            end: e.end,
        };
        let d1 = NaiveDate::from_ymd_opt(2026, 9, 8).unwrap();
        let d2 = NaiveDate::from_ymd_opt(2026, 9, 9).unwrap();
        assert_eq!(occ.minutes_on(d1), Some((1320, 1440)));
        assert_eq!(occ.minutes_on(d2), Some((0, 120)));
        assert_eq!(occ.time_range(), "22:00 - 02:00 (+1d)");
    }

    #[test]
    fn fingerprint_ignores_timestamps() {
        let mut e = Event::new(
            "c",
            "Gym",
            at("2026-09-08", "10:00"),
            at("2026-09-08", "11:00"),
        );
        let obj = CalendarObject::new(e.clone());
        e.touch();
        e.created = None;
        assert_eq!(
            obj.fingerprint(),
            CalendarObject::new(e.clone()).fingerprint()
        );
        e.summary = "Run".into();
        assert_ne!(obj.fingerprint(), CalendarObject::new(e).fingerprint());
    }

    #[test]
    fn file_names_are_sanitized() {
        assert_eq!(file_name_for_uid("abc_123"), "abc_123.ics");
        assert_eq!(file_name_for_uid("a/b c"), "a_b_c.ics");
        assert_eq!(file_name_for_uid("..hidden"), "hidden.ics");
    }
}

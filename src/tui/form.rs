//! The Add / Edit / Duplicate event form.
//!
//! Start time, end time and duration stay consistent while typing: editing
//! the start or the duration moves the end, editing the end recomputes the
//! duration. A pristine (just focused) field is replaced by the first typed
//! character.

use crate::cli::parser::{combine, parse_date, parse_duration, parse_time_lenient};
use crate::store::{Event, EventId};
use chrono::{Duration, NaiveDate, NaiveDateTime, NaiveTime};

pub const TITLE: usize = 0;
pub const DATE: usize = 1;
pub const START: usize = 2;
pub const END: usize = 3;
pub const DURATION: usize = 4;
pub const LOCATION: usize = 5;
pub const CALENDAR: usize = 6;
pub const FIELDS: usize = 7;
pub const LABELS: [&str; FIELDS] = [
    "Title",
    "Date",
    "Start Time",
    "End Time",
    "Duration",
    "Location",
    "Calendar",
];
/// Start/end field value marking an all-day event.
pub const ALL_DAY: &str = "all day";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormKind {
    Add,
    Edit {
        id: EventId,
        /// Set when editing a single occurrence of a recurring master.
        occurrence_start: Option<NaiveDateTime>,
    },
    Duplicate(EventId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventForm {
    pub kind: FormKind,
    pub fields: [String; FIELDS],
    pub active: usize,
    /// The active field still shows its initial value and is replaced on typing.
    pub pristine: bool,
    pub error: Option<String>,
}

/// Validated form contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormValues {
    pub title: String,
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
    pub all_day: bool,
    pub location: Option<String>,
    pub calendar: String,
}

/// `45m`, `1h`, `1h30m`.
pub fn format_duration(minutes: i64) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{}m", m),
        (h, 0) => format!("{}h", h),
        (h, m) => format!("{}h{}m", h, m),
    }
}

impl EventForm {
    pub fn new_event(date: NaiveDate, start: NaiveTime, calendar: &str) -> Self {
        let end = start + Duration::hours(1);
        Self {
            kind: FormKind::Add,
            fields: [
                String::new(),
                date.format("%Y-%m-%d").to_string(),
                start.format("%H:%M").to_string(),
                end.format("%H:%M").to_string(),
                "1h".to_string(),
                String::new(),
                calendar.to_string(),
            ],
            active: TITLE,
            pristine: true,
            error: None,
        }
    }

    /// Prefills from an event; `date` overrides the event's own date (used
    /// when duplicating onto the selected day).
    pub fn from_event(kind: FormKind, ev: &Event, date: NaiveDate) -> Self {
        let (start, end, duration) = if ev.all_day {
            let days = (ev.end.date() - ev.start.date()).num_days().max(1);
            (
                ALL_DAY.to_string(),
                ALL_DAY.to_string(),
                format!("{}d", days),
            )
        } else {
            (
                ev.start.format("%H:%M").to_string(),
                ev.end.format("%H:%M").to_string(),
                format_duration(ev.duration_minutes()),
            )
        };
        Self {
            kind,
            fields: [
                ev.clean_summary(),
                date.format("%Y-%m-%d").to_string(),
                start,
                end,
                duration,
                ev.clean_location().unwrap_or_default(),
                ev.calendar_id.clone(),
            ],
            active: TITLE,
            pristine: true,
            error: None,
        }
    }

    pub fn heading(&self) -> &'static str {
        match self.kind {
            FormKind::Add => " Add Event ",
            FormKind::Edit { .. } => " Edit Event ",
            FormKind::Duplicate(_) => " Duplicate Event ",
        }
    }

    pub fn type_char(&mut self, c: char) {
        if self.pristine {
            self.fields[self.active].clear();
            self.pristine = false;
        }
        self.fields[self.active].push(c);
        self.error = None;
        self.sync_times();
    }

    pub fn backspace(&mut self) {
        if self.pristine {
            self.fields[self.active].clear();
            self.pristine = false;
        } else {
            self.fields[self.active].pop();
        }
        self.error = None;
        self.sync_times();
    }

    pub fn next_field(&mut self) {
        self.normalize(self.active);
        self.active = (self.active + 1) % FIELDS;
        self.pristine = true;
    }

    pub fn prev_field(&mut self) {
        self.normalize(self.active);
        self.active = (self.active + FIELDS - 1) % FIELDS;
        self.pristine = true;
    }

    /// Arrow keys switch from "replace" to "append" editing.
    pub fn unpristine(&mut self) {
        self.pristine = false;
    }

    fn timed(&self) -> bool {
        !self.fields[START].eq_ignore_ascii_case(ALL_DAY)
    }

    fn start_time(&self) -> Option<NaiveTime> {
        parse_time_lenient(&self.fields[START]).ok()
    }

    fn duration(&self) -> Option<Duration> {
        parse_duration(&self.fields[DURATION])
            .ok()
            .filter(|d| *d > Duration::zero())
    }

    /// Keeps end / duration consistent with the field being edited.
    fn sync_times(&mut self) {
        if !self.timed() {
            return;
        }
        match self.active {
            START | DURATION => {
                if let (Some(s), Some(d)) = (self.start_time(), self.duration()) {
                    self.fields[END] = (s + d).format("%H:%M").to_string();
                }
            }
            END => {
                if let (Some(s), Ok(e)) = (self.start_time(), parse_time_lenient(&self.fields[END]))
                {
                    let (start, end) = combine(NaiveDate::MIN, s, e);
                    self.fields[DURATION] = format_duration((end - start).num_minutes());
                }
            }
            _ => {}
        }
    }

    /// Rewrites lenient input (`9`, `1430`) into canonical `HH:MM` on leave.
    fn normalize(&mut self, field: usize) {
        if matches!(field, START | END)
            && self.timed()
            && let Ok(t) = parse_time_lenient(&self.fields[field])
        {
            self.fields[field] = t.format("%H:%M").to_string();
        }
        if field == DURATION
            && let Some(d) = self.duration()
        {
            self.fields[DURATION] = format_duration(d.num_minutes());
        }
        let active = self.active;
        self.active = field;
        self.sync_times();
        self.active = active;
    }

    /// Validates the form. `today` anchors relative dates such as `tomorrow`.
    pub fn values(&mut self, today: NaiveDate) -> Result<FormValues, String> {
        self.normalize(self.active);
        let f = &self.fields;
        let date = parse_date(f[DATE].trim(), today).map_err(|e| e.to_string())?;
        let (start, end, all_day) = if self.timed() {
            let start_t = parse_time_lenient(&f[START]).map_err(|e| e.to_string())?;
            match parse_time_lenient(&f[END]) {
                Ok(end_t) => {
                    let (s, e) = combine(date, start_t, end_t);
                    (s, e, false)
                }
                Err(_) => {
                    let d = self
                        .duration()
                        .ok_or_else(|| format!("Invalid end time '{}'", f[END]))?;
                    let s = date.and_time(start_t);
                    (s, s + d, false)
                }
            }
        } else {
            let days = f[DURATION]
                .trim()
                .trim_end_matches('d')
                .parse::<i64>()
                .unwrap_or(1)
                .max(1);
            let s = date.and_time(NaiveTime::MIN);
            (s, s + Duration::days(days), true)
        };
        let title = f[TITLE].trim();
        let location = f[LOCATION].trim();
        Ok(FormValues {
            title: if title.is_empty() {
                "New Event".to_string()
            } else {
                title.to_string()
            },
            start,
            end,
            all_day,
            location: (!location.is_empty()).then(|| location.to_string()),
            calendar: f[CALENDAR].trim().to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 9, 8).unwrap()
    }

    fn t(h: u32, m: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(h, m, 0).unwrap()
    }

    fn type_str(form: &mut EventForm, s: &str) {
        for c in s.chars() {
            form.type_char(c);
        }
    }

    #[test]
    fn durations_format() {
        assert_eq!(format_duration(45), "45m");
        assert_eq!(format_duration(60), "1h");
        assert_eq!(format_duration(90), "1h30m");
    }

    #[test]
    fn times_stay_in_sync() {
        let mut form = EventForm::new_event(d(), t(8, 30), "default");
        type_str(&mut form, "Planning");
        form.next_field();
        form.next_field(); // start
        type_str(&mut form, "9");
        assert_eq!(form.fields[END], "10:00");
        form.next_field(); // end (normalizes start to 09:00)
        assert_eq!(form.fields[START], "09:00");
        type_str(&mut form, "1030");
        assert_eq!(form.fields[DURATION], "1h30m");
        form.next_field(); // duration
        type_str(&mut form, "45m");
        assert_eq!(form.fields[END], "09:45");
        let v = form.values(d()).unwrap();
        assert_eq!(v.title, "Planning");
        assert_eq!((v.start.time(), v.end.time()), (t(9, 0), t(9, 45)));
    }

    #[test]
    fn end_before_start_rolls_over_midnight() {
        let mut form = EventForm::new_event(d(), t(22, 0), "default");
        form.active = END;
        form.pristine = true;
        type_str(&mut form, "01:00");
        assert_eq!(form.fields[DURATION], "3h");
        let v = form.values(d()).unwrap();
        assert_eq!(v.end, d().succ_opt().unwrap().and_time(t(1, 0)));
    }

    #[test]
    fn invalid_input_is_reported() {
        let mut form = EventForm::new_event(d(), t(9, 0), "default");
        form.fields[DATE] = "someday".into();
        assert!(form.values(d()).is_err());
        form.fields[DATE] = "tomorrow".into();
        assert_eq!(
            form.values(d()).unwrap().start.date(),
            d().succ_opt().unwrap()
        );
    }

    #[test]
    fn all_day_events_roundtrip() {
        let mut ev = Event::new(
            "c",
            "Holiday",
            d().and_time(NaiveTime::MIN),
            d().and_time(NaiveTime::MIN) + Duration::days(2),
        );
        ev.all_day = true;
        let mut form = EventForm::from_event(
            FormKind::Edit {
                id: ev.id(),
                occurrence_start: None,
            },
            &ev,
            d(),
        );
        assert_eq!(form.fields[START], ALL_DAY);
        assert_eq!(form.fields[DURATION], "2d");
        let v = form.values(d()).unwrap();
        assert!(v.all_day);
        assert_eq!(v.end - v.start, Duration::days(2));
    }

    #[test]
    fn pristine_backspace_clears_field() {
        let mut form = EventForm::new_event(d(), t(9, 0), "default");
        form.active = DATE;
        form.pristine = true;
        form.backspace();
        assert!(form.fields[DATE].is_empty());
    }
}

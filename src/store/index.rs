//! In-memory event index.
//!
//! Single events are bucketed by every date they cover; recurring masters
//! are kept with their parsed rule and checked per date. This keeps
//! `occurrences_on` cheap even when the month and year views ask for every
//! day on every frame.

use super::event::{CalendarObject, Event, EventId, Occurrence};
use super::recurrence::RecurrenceRule;
use chrono::{Duration, NaiveDate, NaiveDateTime};
use std::collections::{BTreeMap, HashMap, HashSet};

/// `(calendar_id, uid)` — identity of one file.
pub type ObjectKey = (String, String);

#[derive(Debug, Clone)]
struct Recurring {
    key: ObjectKey,
    rule: RecurrenceRule,
    last: Option<NaiveDate>,
    /// Extra days an occurrence spills into (0 for same-day events).
    span_days: i64,
    exdates: HashSet<NaiveDate>,
    overridden: HashSet<NaiveDate>,
}

#[derive(Debug, Clone, Default)]
pub struct EventIndex {
    objects: HashMap<ObjectKey, CalendarObject>,
    by_day: BTreeMap<NaiveDate, Vec<(ObjectKey, Option<NaiveDateTime>)>>,
    recurring: Vec<Recurring>,
}

impl EventIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_objects(objects: impl IntoIterator<Item = CalendarObject>) -> Self {
        let mut index = Self::new();
        for obj in objects {
            index
                .objects
                .insert((obj.calendar_id.clone(), obj.uid.clone()), obj);
        }
        index.rebuild();
        index
    }

    pub fn insert(&mut self, object: CalendarObject) {
        self.objects
            .insert((object.calendar_id.clone(), object.uid.clone()), object);
        self.rebuild();
    }

    pub fn remove(&mut self, calendar_id: &str, uid: &str) -> Option<CalendarObject> {
        let removed = self
            .objects
            .remove(&(calendar_id.to_string(), uid.to_string()));
        if removed.is_some() {
            self.rebuild();
        }
        removed
    }

    fn rebuild(&mut self) {
        self.by_day.clear();
        self.recurring.clear();
        for (key, obj) in &self.objects {
            let overridden: HashSet<NaiveDate> = obj
                .events
                .iter()
                .filter_map(|e| e.recurrence_id.map(|r| r.date()))
                .collect();
            for ev in &obj.events {
                let rule = match (&ev.rrule, ev.recurrence_id) {
                    (Some(raw), None) => RecurrenceRule::parse(raw),
                    _ => None,
                };
                match rule {
                    Some(rule) => self.recurring.push(Recurring {
                        key: key.clone(),
                        last: rule.last_date(ev.start),
                        rule,
                        span_days: (ev.end.date() - ev.start.date()).num_days().max(0),
                        exdates: ev.exdates.iter().map(|d| d.date()).collect(),
                        overridden: overridden.clone(),
                    }),
                    None if ev.is_cancelled() => {}
                    None => {
                        for day in ev.covered_dates() {
                            self.by_day
                                .entry(day)
                                .or_default()
                                .push((key.clone(), ev.recurrence_id));
                        }
                    }
                }
            }
        }
    }

    pub fn object(&self, calendar_id: &str, uid: &str) -> Option<&CalendarObject> {
        self.objects
            .get(&(calendar_id.to_string(), uid.to_string()))
    }

    pub fn objects(&self) -> impl Iterator<Item = &CalendarObject> {
        self.objects.values()
    }

    pub fn get(&self, id: &EventId) -> Option<&Event> {
        self.object(&id.calendar_id, &id.uid)?
            .events
            .iter()
            .find(|e| e.recurrence_id == id.recurrence_id)
    }

    /// Every stored VEVENT, sorted by start.
    pub fn all_events(&self) -> Vec<&Event> {
        let mut all: Vec<&Event> = self
            .objects
            .values()
            .flat_map(|o| o.events.iter())
            .collect();
        all.sort_by(|a, b| (a.start, &a.summary).cmp(&(b.start, &b.summary)));
        all
    }

    /// Occurrences touching `date`, sorted by start time then end time.
    pub fn occurrences_on(&self, date: NaiveDate) -> Vec<Occurrence<'_>> {
        let mut out = Vec::new();
        if let Some(entries) = self.by_day.get(&date) {
            for (key, rid) in entries {
                if let Some(ev) = self.lookup(key, *rid) {
                    out.push(Occurrence {
                        event: ev,
                        start: ev.start,
                        end: ev.end,
                    });
                }
            }
        }
        for rec in &self.recurring {
            let Some(master) = self.lookup(&rec.key, None) else {
                continue;
            };
            for back in 0..=rec.span_days {
                let origin = date - Duration::days(back);
                if rec.exdates.contains(&origin) || rec.overridden.contains(&origin) {
                    continue;
                }
                if rec.rule.occurs_on(master.start, rec.last, origin) {
                    let start = origin.and_time(master.start.time());
                    let end = start + master.duration();
                    let occ = Occurrence {
                        event: master,
                        start,
                        end,
                    };
                    if occ.minutes_on(date).is_some() {
                        out.push(occ);
                    }
                }
            }
        }
        out.sort_by(|a, b| {
            (!a.event.all_day, a.start, a.end, &a.event.summary).cmp(&(
                !b.event.all_day,
                b.start,
                b.end,
                &b.event.summary,
            ))
        });
        out
    }

    pub fn count_on(&self, date: NaiveDate) -> usize {
        self.occurrences_on(date).len()
    }

    fn lookup(&self, key: &ObjectKey, rid: Option<NaiveDateTime>) -> Option<&Event> {
        self.objects
            .get(key)?
            .events
            .iter()
            .find(|e| e.recurrence_id == rid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
    }

    fn day(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn recurring_with_exdate_and_override() {
        let mut master = Event::new(
            "c",
            "Standup",
            at("2026-09-07 09:00"),
            at("2026-09-07 09:15"),
        );
        master.rrule = Some("FREQ=DAILY;COUNT=5".into());
        master.exdates.push(at("2026-09-08 09:00"));
        let mut moved = master.clone();
        moved.rrule = None;
        moved.exdates.clear();
        moved.recurrence_id = Some(at("2026-09-09 09:00"));
        moved.start = at("2026-09-09 11:00");
        moved.end = at("2026-09-09 11:15");
        let mut obj = CalendarObject::new(master);
        obj.events.push(moved);
        let index = EventIndex::from_objects([obj]);

        assert_eq!(index.count_on(day("2026-09-07")), 1);
        assert_eq!(
            index.count_on(day("2026-09-08")),
            0,
            "EXDATE removes the occurrence"
        );
        let on_9th = index.occurrences_on(day("2026-09-09"));
        assert_eq!(on_9th.len(), 1, "override replaces the master occurrence");
        assert_eq!(on_9th[0].start, at("2026-09-09 11:00"));
        assert_eq!(index.count_on(day("2026-09-11")), 1);
        assert_eq!(
            index.count_on(day("2026-09-12")),
            0,
            "COUNT=5 ends on the 11th"
        );
    }

    #[test]
    fn multi_day_and_sorting() {
        let a = Event::new("c", "Late", at("2026-09-08 22:00"), at("2026-09-09 02:00"));
        let b = Event::new("c", "Early", at("2026-09-09 08:00"), at("2026-09-09 09:00"));
        let mut c = Event::new(
            "c",
            "Holiday",
            at("2026-09-09 00:00"),
            at("2026-09-10 00:00"),
        );
        c.all_day = true;
        let index = EventIndex::from_objects([a, b, c].map(CalendarObject::new));
        let names: Vec<_> = index
            .occurrences_on(day("2026-09-09"))
            .iter()
            .map(|o| o.event.summary.clone())
            .collect();
        assert_eq!(names, vec!["Holiday", "Late", "Early"]);
        assert_eq!(index.count_on(day("2026-09-10")), 0);
    }

    #[test]
    fn same_uid_in_two_calendars_does_not_collide() {
        let mut a = Event::new(
            "it",
            "Natale",
            at("2026-12-25 00:00"),
            at("2026-12-26 00:00"),
        );
        a.uid = "holiday-1".into();
        let mut b = a.clone();
        b.calendar_id = "en".into();
        let index = EventIndex::from_objects([a, b].map(CalendarObject::new));
        assert_eq!(index.count_on(day("2026-12-25")), 2);
    }

    #[test]
    fn daily_overnight_recurrence_shows_both_segments() {
        let mut nightly = Event::new(
            "c",
            "Night Shift",
            at("2026-09-07 22:00"),
            at("2026-09-08 02:00"),
        );
        nightly.rrule = Some("FREQ=DAILY;COUNT=3".into());
        let index = EventIndex::from_objects([CalendarObject::new(nightly)]);
        let occs = index.occurrences_on(day("2026-09-08"));
        assert_eq!(occs.len(), 2);
        assert_eq!(occs[0].minutes_on(day("2026-09-08")), Some((0, 120)));
        assert_eq!(occs[1].minutes_on(day("2026-09-08")), Some((1320, 1440)));
    }
}

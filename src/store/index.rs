use crate::store::ics::{contains_ignore_case, Event};
use crate::store::recurrence::RecurrenceRule;
use chrono::{Duration, NaiveDate, NaiveTime};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Result of looking up an event by exact UID or UID prefix.
#[derive(Debug)]
pub enum UidLookup<'a> {
    Exact(&'a Event),
    UniquePrefix(&'a Event),
    Ambiguous(Vec<&'a Event>),
    NotFound,
}

#[derive(Debug, Default, Clone)]
pub struct EventIndex {
    events: HashMap<String, Event>,
    /// Pre-indexed non-recurring events whose base span is <= 366 days.
    by_date: BTreeMap<NaiveDate, Vec<String>>,
    /// Pre-parsed recurrence rules for recurring events (uid -> rule).
    recurring: HashMap<String, RecurrenceRule>,
    /// Non-recurring events spanning more than 366 days.
    long_spanning: HashSet<String>,
}

impl EventIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            events: HashMap::with_capacity(capacity),
            by_date: BTreeMap::new(),
            recurring: HashMap::new(),
            long_spanning: HashSet::new(),
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.events.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn has_events_for_calendar(&self, calendar_id: &str) -> bool {
        self.events
            .values()
            .any(|e| e.calendar_id.eq_ignore_ascii_case(calendar_id))
    }

    fn index_secondary(&mut self, event: &Event) {
        if let Some(rrule_str) = &event.rrule
            && let Some(rule) = RecurrenceRule::parse(rrule_str)
        {
            self.recurring.insert(event.uid.clone(), rule);
            return;
        }

        let start_date = event.start.date();
        let end_date = event.end.date();
        let inclusive_end = if event.start == event.end {
            start_date
        } else if end_date > start_date
            && event.end.time() == NaiveTime::from_hms_opt(0, 0, 0).unwrap_or_default()
        {
            end_date - Duration::days(1)
        } else {
            end_date
        };

        if inclusive_end < start_date {
            return;
        }

        let span_days = (inclusive_end - start_date).num_days();
        if span_days > 366 {
            self.long_spanning.insert(event.uid.clone());
            return;
        }

        let mut d = start_date;
        while d <= inclusive_end {
            self.by_date.entry(d).or_default().push(event.uid.clone());
            let Some(next) = d.succ_opt() else { break };
            d = next;
        }
    }

    fn unindex_secondary(&mut self, event: &Event) {
        if self.recurring.remove(&event.uid).is_some() {
            return;
        }
        if self.long_spanning.remove(&event.uid) {
            return;
        }

        let start_date = event.start.date();
        let end_date = event.end.date();
        let inclusive_end = if event.start == event.end {
            start_date
        } else if end_date > start_date
            && event.end.time() == NaiveTime::from_hms_opt(0, 0, 0).unwrap_or_default()
        {
            end_date - Duration::days(1)
        } else {
            end_date
        };

        if inclusive_end < start_date {
            return;
        }

        let mut d = start_date;
        while d <= inclusive_end {
            let mut remove_key = false;
            if let Some(uids) = self.by_date.get_mut(&d) {
                uids.retain(|u| u != &event.uid);
                if uids.is_empty() {
                    remove_key = true;
                }
            }
            if remove_key {
                self.by_date.remove(&d);
            }
            let Some(next) = d.succ_opt() else { break };
            d = next;
        }
    }

    pub fn insert(&mut self, event: Event) {
        if let Some(old) = self.events.remove(&event.uid) {
            self.unindex_secondary(&old);
        }
        self.index_secondary(&event);
        self.events.insert(event.uid.clone(), event);
    }

    pub fn remove(&mut self, uid: &str) -> Option<Event> {
        let removed = self.events.remove(uid)?;
        self.unindex_secondary(&removed);
        Some(removed)
    }

    pub fn get(&self, uid: &str) -> Option<&Event> {
        self.events.get(uid)
    }

    pub fn get_mut(&mut self, uid: &str) -> Option<&mut Event> {
        self.events.get_mut(uid)
    }

    /// Mutates an event in place while keeping secondary date/recurrence indexes consistent.
    pub fn mutate_event<R>(&mut self, uid: &str, f: impl FnOnce(&mut Event) -> R) -> Option<R> {
        let mut event = self.events.remove(uid)?;
        self.unindex_secondary(&event);
        let res = f(&mut event);
        self.index_secondary(&event);
        self.events.insert(event.uid.clone(), event);
        Some(res)
    }

    pub fn all_events(&self) -> Vec<&Event> {
        let mut list: Vec<&Event> = self.events.values().collect();
        list.sort_by_key(|e| e.start);
        list
    }

    /// Iterator over all stored events without allocating or sorting.
    pub fn values(&self) -> impl Iterator<Item = &Event> {
        self.events.values()
    }

    /// Events occurring on a specific date (sorted by start time, end time, UID).
    pub fn events_for_date(&self, date: NaiveDate) -> Vec<&Event> {
        let mut list = Vec::new();
        if let Some(uids) = self.by_date.get(&date) {
            for uid in uids {
                if let Some(ev) = self.events.get(uid) {
                    list.push(ev);
                }
            }
        }
        for (uid, rule) in &self.recurring {
            if let Some(ev) = self.events.get(uid)
                && (rule.occurs_on(ev.start, date) || ev.occurs_on_base_span(date))
            {
                list.push(ev);
            }
        }
        for uid in &self.long_spanning {
            if let Some(ev) = self.events.get(uid)
                && ev.occurs_on_base_span(date)
            {
                list.push(ev);
            }
        }
        list.sort_by(|a, b| {
            (a.start.time(), a.end.time(), a.uid.as_str()).cmp(&(
                b.start.time(),
                b.end.time(),
                b.uid.as_str(),
            ))
        });
        list
    }

    /// Events within a date range `[start_date, end_date]` inclusive.
    pub fn events_for_range(&self, start_date: NaiveDate, end_date: NaiveDate) -> Vec<&Event> {
        if start_date > end_date {
            return Vec::new();
        }
        let mut seen: HashSet<&str> = HashSet::new();
        let mut list = Vec::new();

        for (_d, uids) in self.by_date.range(start_date..=end_date) {
            for uid in uids {
                if seen.insert(uid.as_str())
                    && let Some(ev) = self.events.get(uid)
                {
                    list.push(ev);
                }
            }
        }

        for (uid, rule) in &self.recurring {
            if seen.contains(uid.as_str()) {
                continue;
            }
            if let Some(ev) = self.events.get(uid)
                && (rule.occurs_in_range(ev.start, start_date, end_date)
                    || span_overlaps_range(ev, start_date, end_date))
                && seen.insert(uid.as_str())
            {
                list.push(ev);
            }
        }

        for uid in &self.long_spanning {
            if seen.contains(uid.as_str()) {
                continue;
            }
            if let Some(ev) = self.events.get(uid)
                && span_overlaps_range(ev, start_date, end_date)
                && seen.insert(uid.as_str())
            {
                list.push(ev);
            }
        }

        list.sort_by_key(|e| (e.start, e.end));
        list
    }

    /// Zero-allocation count of events occurring on a given date for activity badges/dots.
    pub fn count_for_date(&self, date: NaiveDate) -> usize {
        let mut count = self.by_date.get(&date).map_or(0, Vec::len);
        for (uid, rule) in &self.recurring {
            if let Some(ev) = self.events.get(uid)
                && (rule.occurs_on(ev.start, date) || ev.occurs_on_base_span(date))
            {
                count += 1;
            }
        }
        for uid in &self.long_spanning {
            if let Some(ev) = self.events.get(uid)
                && ev.occurs_on_base_span(date)
            {
                count += 1;
            }
        }
        count
    }

    /// Filters events by case-insensitive substring match across summary, description, and location,
    /// sorting only the matching subset by start datetime.
    pub fn search(&self, query: &str) -> Vec<&Event> {
        let mut matches: Vec<&Event> = if query.is_empty() {
            self.events.values().collect()
        } else {
            self.events
                .values()
                .filter(|e| {
                    contains_ignore_case(&e.summary, query)
                        || e.description
                            .as_deref()
                            .is_some_and(|d| contains_ignore_case(d, query))
                        || e.location
                            .as_deref()
                            .is_some_and(|l| contains_ignore_case(l, query))
                })
                .collect()
        };
        matches.sort_by_key(|e| e.start);
        matches
    }

    /// Fast exact UID lookup with unsorted prefix fallback.
    pub fn find_by_uid_or_prefix(&self, query: &str) -> UidLookup<'_> {
        if let Some(ev) = self.events.get(query) {
            return UidLookup::Exact(ev);
        }
        let mut matches = Vec::new();
        for ev in self.events.values() {
            if ev.uid.starts_with(query) {
                matches.push(ev);
            }
        }
        match matches.len() {
            0 => UidLookup::NotFound,
            1 => UidLookup::UniquePrefix(matches[0]),
            _ => {
                matches.sort_by(|a, b| a.uid.cmp(&b.uid));
                UidLookup::Ambiguous(matches)
            }
        }
    }
}

#[inline]
fn span_overlaps_range(event: &Event, range_start: NaiveDate, range_end: NaiveDate) -> bool {
    let start_date = event.start.date();
    let end_date = event.end.date();
    let inclusive_end = if event.start == event.end {
        start_date
    } else if end_date > start_date
        && event.end.time() == NaiveTime::from_hms_opt(0, 0, 0).unwrap_or_default()
    {
        end_date - Duration::days(1)
    } else {
        end_date
    };
    start_date <= range_end && inclusive_end >= range_start
}

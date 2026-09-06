use crate::store::ics::Event;
use chrono::NaiveDate;
use std::collections::HashMap;

#[derive(Debug, Default, Clone)]
pub struct EventIndex {
    events: HashMap<String, Event>,
}

impl EventIndex {
    pub fn new() -> Self {
        Self {
            events: HashMap::new(),
        }
    }

    pub fn insert(&mut self, event: Event) {
        self.events.insert(event.uid.clone(), event);
    }

    pub fn remove(&mut self, uid: &str) -> Option<Event> {
        self.events.remove(uid)
    }

    pub fn get(&self, uid: &str) -> Option<&Event> {
        self.events.get(uid)
    }

    pub fn get_mut(&mut self, uid: &str) -> Option<&mut Event> {
        self.events.get_mut(uid)
    }

    pub fn all_events(&self) -> Vec<&Event> {
        let mut list: Vec<&Event> = self.events.values().collect();
        list.sort_by_key(|e| e.start);
        list
    }

    /// Events occurring on a specific date (sorted by start time)
    pub fn events_for_date(&self, date: NaiveDate) -> Vec<&Event> {
        let mut list: Vec<&Event> = self
            .events
            .values()
            .filter(|e| e.occurs_on(date))
            .collect();
        list.sort_by_key(|e| (e.start.time(), e.end.time()));
        list
    }

    /// Events within a date range [start_date, end_date] inclusive
    pub fn events_for_range(&self, start_date: NaiveDate, end_date: NaiveDate) -> Vec<&Event> {
        let mut list: Vec<&Event> = self
            .events
            .values()
            .filter(|e| {
                let mut d = start_date;
                while d <= end_date {
                    if e.occurs_on(d) {
                        return true;
                    }
                    d += chrono::Duration::days(1);
                }
                false
            })
            .collect();
        list.sort_by_key(|e| (e.start, e.end));
        list
    }

    /// Count events on a given date for activity badges/dots
    pub fn count_for_date(&self, date: NaiveDate) -> usize {
        self.events_for_date(date).len()
    }
}

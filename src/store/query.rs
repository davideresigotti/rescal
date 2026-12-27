use crate::store::ics::{contains_ignore_case, Event};
use crate::store::index::EventIndex;
use chrono::NaiveDate;

#[derive(Debug, Clone, Default)]
pub struct EventQuery {
    pub calendar_id: Option<String>,
    pub start_date: Option<NaiveDate>,
    pub end_date: Option<NaiveDate>,
    pub search_term: Option<String>,
}

impl EventQuery {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_calendar(mut self, cal_id: impl Into<String>) -> Self {
        self.calendar_id = Some(cal_id.into());
        self
    }

    pub fn with_range(mut self, start: NaiveDate, end: NaiveDate) -> Self {
        self.start_date = Some(start);
        self.end_date = Some(end);
        self
    }

    pub fn with_search(mut self, term: impl Into<String>) -> Self {
        self.search_term = Some(term.into());
        self
    }

    pub fn execute<'a>(&self, index: &'a EventIndex) -> Vec<&'a Event> {
        let term = self.search_term.as_deref();
        let cal = self.calendar_id.as_deref();

        let events = match (self.start_date, self.end_date) {
            (Some(s), Some(e)) => index.events_for_range(s, e),
            (Some(s), None) => index.events_for_date(s),
            _ => {
                // Filter before sorting when scanning the whole index.
                let mut list: Vec<&'a Event> = index
                    .values()
                    .filter(|e| matches_filters(e, cal, term))
                    .collect();
                list.sort_by_key(|e| e.start);
                return list;
            }
        };

        events
            .into_iter()
            .filter(|e| matches_filters(e, cal, term))
            .collect()
    }
}

#[inline]
fn matches_filters(e: &Event, cal: Option<&str>, term: Option<&str>) -> bool {
    if let Some(cal_id) = cal
        && e.calendar_id != cal_id
    {
        return false;
    }
    if let Some(q) = term {
        let in_summary = contains_ignore_case(&e.summary, q);
        let in_desc = e
            .description
            .as_deref()
            .is_some_and(|d| contains_ignore_case(d, q));
        let in_loc = e
            .location
            .as_deref()
            .is_some_and(|l| contains_ignore_case(l, q));
        if !in_summary && !in_desc && !in_loc {
            return false;
        }
    }
    true
}

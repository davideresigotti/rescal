use crate::store::ics::Event;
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
        let events = match (self.start_date, self.end_date) {
            (Some(s), Some(e)) => index.events_for_range(s, e),
            (Some(s), None) => index.events_for_date(s),
            _ => index.all_events(),
        };

        let term_lower = self.search_term.as_ref().map(|s| s.to_lowercase());

        events
            .into_iter()
            .filter(|e| {
                if let Some(cal) = &self.calendar_id
                    && &e.calendar_id != cal
                {
                    return false;
                }
                if let Some(term) = &term_lower {
                    let in_summary = e.summary.to_lowercase().contains(term);
                    let in_desc = e
                        .description
                        .as_ref()
                        .map(|d| d.to_lowercase().contains(term))
                        .unwrap_or(false);
                    let in_loc = e
                        .location
                        .as_ref()
                        .map(|l| l.to_lowercase().contains(term))
                        .unwrap_or(false);
                    if !in_summary && !in_desc && !in_loc {
                        return false;
                    }
                }
                true
            })
            .collect()
    }
}

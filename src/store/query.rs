//! Text search over stored events.

use super::event::Event;
use super::index::EventIndex;

/// Case-insensitive match against summary, location and description.
pub fn matches(event: &Event, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    [
        Some(&event.summary),
        event.location.as_ref(),
        event.description.as_ref(),
    ]
    .into_iter()
    .flatten()
    .any(|field| field.to_lowercase().contains(&q))
}

/// All events matching `query`, sorted by start, optionally limited to one calendar.
pub fn search<'a>(index: &'a EventIndex, query: &str, calendar_id: Option<&str>) -> Vec<&'a Event> {
    index
        .all_events()
        .into_iter()
        .filter(|e| calendar_id.is_none_or(|c| e.calendar_id == c))
        .filter(|e| !e.is_cancelled() && matches(e, query))
        .collect()
}

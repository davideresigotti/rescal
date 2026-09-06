pub mod parser;
pub mod stdout;

use crate::store::{Event, Store};
use anyhow::{Context, Result};
use chrono::{Datelike, Duration, Local, NaiveDate};
use parser::{parse_duration, parse_natural_event, parse_time};
use stdout::StdoutPrinter;
use uuid::Uuid;

#[derive(Debug, Default)]
pub struct AddEventArgs<'a> {
    pub title: &'a str,
    pub date: Option<NaiveDate>,
    pub time: Option<&'a str>,
    pub duration: Option<&'a str>,
    pub calendar: Option<&'a str>,
    pub location: Option<&'a str>,
    pub description: Option<&'a str>,
}

pub struct CliRunner;

impl CliRunner {
    pub fn show_today(store: &Store) -> Result<()> {
        let today = Local::now().date_naive();
        let events = store.index.events_for_date(today);
        StdoutPrinter::print_day(today, &events)
            .context("Failed to print today's schedule to stdout")?;
        Ok(())
    }

    pub fn show_week(store: &Store) -> Result<()> {
        let today = Local::now().date_naive();
        // Determine Monday of the current week
        let days_from_mon = today.weekday().num_days_from_monday();
        let monday = today - Duration::days(days_from_mon as i64);

        let mut week_events = Vec::with_capacity(7);
        for d in 0..7 {
            let day = monday + Duration::days(d);
            let events = store.index.events_for_date(day);
            week_events.push((day, events));
        }

        StdoutPrinter::print_week(monday, &week_events)
            .context("Failed to print week's schedule to stdout")?;
        Ok(())
    }

    pub fn show_list(
        store: &Store,
        from_date: Option<NaiveDate>,
        to_date: Option<NaiveDate>,
    ) -> Result<()> {
        let today = Local::now().date_naive();
        let start = from_date.unwrap_or(today);
        let end = to_date.unwrap_or(start);

        let mut cur = start;
        while cur <= end {
            let events = store.index.events_for_date(cur);
            StdoutPrinter::print_day(cur, &events)?;
            cur += Duration::days(1);
        }
        Ok(())
    }

    pub fn search(store: &Store, query: &str) -> Result<()> {
        let q_lower = query.to_lowercase();
        let matches: Vec<&Event> = store
            .index
            .all_events()
            .into_iter()
            .filter(|e| {
                e.summary.to_lowercase().contains(&q_lower)
                    || e.location
                        .as_ref()
                        .map(|l| l.to_lowercase().contains(&q_lower))
                        .unwrap_or(false)
                    || e.description
                        .as_ref()
                        .map(|d| d.to_lowercase().contains(&q_lower))
                        .unwrap_or(false)
            })
            .collect();
        StdoutPrinter::print_search_results(query, &matches)?;
        Ok(())
    }

    pub fn delete_by_uid(store: &mut Store, uid: &str, cal_opt: Option<&str>) -> Result<()> {
        let cal_id = if let Some(c) = cal_opt {
            c.to_string()
        } else if let Some(ev) = store.index.get(uid) {
            ev.calendar_id.clone()
        } else {
            store.config.default_calendar.clone()
        };

        if let Some(ev) = store.delete_event(uid, &cal_id)? {
            println!("Deleted event: \"{}\" [UID: {}]", ev.summary, uid);
        } else {
            println!("No event found with UID: {}", uid);
        }
        Ok(())
    }

    pub fn add_from_natural(store: &mut Store, text: &str) -> Result<()> {
        let today = Local::now().date_naive();
        let parsed = parse_natural_event(text, today)?;
        let uid = Uuid::new_v4().to_string();
        let cal_id = store.config.default_calendar.clone();

        let event = Event {
            uid: uid.clone(),
            calendar_id: cal_id,
            summary: parsed.summary,
            description: None,
            location: None,
            start: parsed.start,
            end: parsed.end,
            all_day: false,
            rrule: None,
        };

        store.add_event(event.clone())?;
        println!(
            "Added event: \"{}\" on {} ({} - {}) [UID: {}]",
            event.summary,
            event.start.format("%Y-%m-%d"),
            event.start.format("%H:%M"),
            event.end.format("%H:%M"),
            uid
        );
        Ok(())
    }

    pub fn add_from_flags(store: &mut Store, args: AddEventArgs<'_>) -> Result<()> {
        let today = Local::now().date_naive();
        let event_date = args.date.unwrap_or(today);

        let event_time = if let Some(t_str) = args.time {
            parse_time(t_str)?
        } else {
            Local::now().time()
        };

        let duration = if let Some(dur_str) = args.duration {
            parse_duration(dur_str)?
        } else {
            Duration::hours(1)
        };

        let start = chrono::NaiveDateTime::new(event_date, event_time);
        let end = start + duration;
        let uid = Uuid::new_v4().to_string();
        let cal_id = args
            .calendar
            .map(|s| s.to_string())
            .unwrap_or_else(|| store.config.default_calendar.clone());

        let event = Event {
            uid: uid.clone(),
            calendar_id: cal_id,
            summary: args.title.to_string(),
            description: args.description.map(|s| s.to_string()),
            location: args.location.map(|s| s.to_string()),
            start,
            end,
            all_day: false,
            rrule: None,
        };

        store.add_event(event.clone())?;
        println!(
            "Added event: \"{}\" on {} ({} - {}) [UID: {}]",
            event.summary,
            event.start.format("%Y-%m-%d"),
            event.start.format("%H:%M"),
            event.end.format("%H:%M"),
            uid
        );
        Ok(())
    }
}

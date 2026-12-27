//! Plain-text formatting for headless commands. Everything is written to a
//! caller-provided writer so the formats are unit-testable.

use crate::config::{CalendarConfig, CalendarKind};
use crate::store::{Event, Occurrence};
use chrono::{Duration, NaiveDate};
use std::io::{self, Write};

/// `  HH:MM - HH:MM │ Title [Location]` — one line, whatever the input contains.
pub fn format_occurrence(occ: &Occurrence) -> String {
    let time = if occ.event.all_day {
        "ALL DAY      ".to_string()
    } else {
        occ.time_range()
    };
    let location = occ
        .event
        .clean_location()
        .map(|l| format!(" [{}]", l))
        .unwrap_or_default();
    format!("  {} │ {}{}", time, occ.event.clean_summary(), location)
}

pub fn print_day(
    out: &mut impl Write,
    date: NaiveDate,
    occurrences: &[Occurrence],
) -> io::Result<()> {
    writeln!(out, "📅 {}", date.format("%A, %d %B %Y"))?;
    writeln!(out, "{}", "─".repeat(50))?;
    if occurrences.is_empty() {
        writeln!(out, "  No events scheduled.")?;
    }
    for occ in occurrences {
        writeln!(out, "{}", format_occurrence(occ))?;
    }
    writeln!(out)
}

pub fn print_week(
    out: &mut impl Write,
    monday: NaiveDate,
    days: &[(NaiveDate, Vec<Occurrence>)],
) -> io::Result<()> {
    writeln!(
        out,
        "🗓️  Week {} ({} to {})",
        monday.format("%V"),
        monday.format("%d %b"),
        (monday + Duration::days(6)).format("%d %b %Y")
    )?;
    writeln!(out, "{}", "═".repeat(60))?;
    for (date, occurrences) in days {
        let label = date.format("%a %d %b").to_string();
        if occurrences.is_empty() {
            writeln!(out, "{:<12} │ (no events)", label)?;
        }
        for (i, occ) in occurrences.iter().enumerate() {
            let prefix = if i == 0 { label.as_str() } else { "" };
            let time = if occ.event.all_day {
                "All day    ".to_string()
            } else {
                format!("{}-{}", occ.start.format("%H:%M"), occ.end.format("%H:%M"))
            };
            let location = occ
                .event
                .clean_location()
                .map(|l| format!(" ({})", l))
                .unwrap_or_default();
            writeln!(
                out,
                "{:<12} │ {} {}{}",
                prefix,
                time,
                occ.event.clean_summary(),
                location
            )?;
        }
    }
    writeln!(out)
}

pub fn print_search(out: &mut impl Write, query: &str, events: &[&Event]) -> io::Result<()> {
    writeln!(out, "🔍 Search results for: \"{}\"", query)?;
    writeln!(out, "{}", "─".repeat(60))?;
    if events.is_empty() {
        writeln!(out, "  No matching events found.")?;
    }
    for ev in events {
        let time = if ev.all_day {
            "ALL DAY".to_string()
        } else {
            format!("{}-{}", ev.start.format("%H:%M"), ev.end.format("%H:%M"))
        };
        let location = ev
            .clean_location()
            .map(|l| format!(" [{}]", l))
            .unwrap_or_default();
        writeln!(
            out,
            "  {}  {:<11} │ {:<25} │ {} │ UID: {}{}",
            ev.start.format("%Y-%m-%d"),
            time,
            ev.clean_summary(),
            ev.calendar_id,
            ev.uid,
            location
        )?;
    }
    writeln!(out)
}

pub fn print_calendars(
    out: &mut impl Write,
    calendars: &[CalendarConfig],
    default_id: &str,
    counts: impl Fn(&str) -> usize,
) -> io::Result<()> {
    writeln!(
        out,
        "{:<2}{:<22} {:<24} {:<8} {:>7}  ACCESS",
        "", "ID", "NAME", "TYPE", "EVENTS"
    )?;
    for cal in calendars {
        let kind = match cal.kind {
            CalendarKind::Local => "local",
            CalendarKind::Google => "google",
            CalendarKind::Caldav => "caldav",
        };
        writeln!(
            out,
            "{:<2}{:<22} {:<24} {:<8} {:>7}  {}",
            if cal.id == default_id { "*" } else { "" },
            cal.id,
            crate::store::event::single_line(&cal.name),
            kind,
            counts(&cal.id),
            if cal.read_only {
                "read-only"
            } else {
                "read-write"
            }
        )?;
    }
    writeln!(out, "\n* default calendar")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDateTime;

    #[test]
    fn multiline_fields_render_on_one_row() {
        let at = |s: &str| NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap();
        let mut ev = Event::new(
            "default",
            "Calisthenics\nSession",
            at("2026-09-07 17:40"),
            at("2026-09-07 19:10"),
        );
        ev.location = Some("123 Example Street\nSuite 4B, City, Country".into());
        let occ = Occurrence {
            event: &ev,
            start: ev.start,
            end: ev.end,
        };
        assert_eq!(
            format_occurrence(&occ),
            "  17:40 - 19:10 │ Calisthenics Session [123 Example Street, Suite 4B, City, Country]"
        );
    }

    #[test]
    fn empty_day_message() {
        let mut buf = Vec::new();
        print_day(&mut buf, NaiveDate::from_ymd_opt(2026, 9, 7).unwrap(), &[]).unwrap();
        let text = String::from_utf8(buf).unwrap();
        assert!(text.starts_with("📅 Monday, 07 September 2026"));
        assert!(text.contains("No events scheduled."));
    }
}

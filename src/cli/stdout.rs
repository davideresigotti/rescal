use crate::store::ics::Event;
use chrono::NaiveDate;
use std::io::{self, Write};

pub struct StdoutPrinter;

impl StdoutPrinter {
    pub fn print_day(date: NaiveDate, events: &[&Event]) -> io::Result<()> {
        let stdout = io::stdout();
        let mut handle = stdout.lock();

        let day_str = date.format("%A, %d %B %Y").to_string();
        writeln!(handle, "📅 {}", day_str)?;
        writeln!(handle, "{}", "─".repeat(50))?;

        if events.is_empty() {
            writeln!(handle, "  No events scheduled.")?;
        } else {
            for ev in events {
                writeln!(handle, "{}", Self::format_day_event(ev))?;
            }
        }
        writeln!(handle)?;
        Ok(())
    }

    pub fn format_day_event(ev: &Event) -> String {
        let time_str = if ev.all_day {
            "ALL DAY    ".to_string()
        } else {
            format!(
                "{} - {}",
                ev.start.format("%H:%M"),
                ev.end.format("%H:%M")
            )
        };

        let summary_clean = ev.clean_summary();
        let loc_str = ev
            .clean_location()
            .map(|l| format!(" [{}]", l))
            .unwrap_or_default();

        format!("  {} │ {}{}", time_str, summary_clean, loc_str)
    }

    pub fn print_week(
        start_date: NaiveDate,
        events_by_day: &[(NaiveDate, Vec<&Event>)],
    ) -> io::Result<()> {
        let stdout = io::stdout();
        let mut handle = stdout.lock();

        let end_date = start_date + chrono::Duration::days(6);
        writeln!(
            handle,
            "🗓️  Week {} ({} to {})",
            start_date.format("%V"),
            start_date.format("%d %b"),
            end_date.format("%d %b %Y")
        )?;
        writeln!(handle, "{}", "═".repeat(60))?;

        for (date, events) in events_by_day {
            let day_name = date.format("%a %d %b").to_string();
            if events.is_empty() {
                writeln!(handle, "{:<12} │ (no events)", day_name)?;
            } else {
                for (i, ev) in events.iter().enumerate() {
                    let prefix = if i == 0 {
                        format!("{:<12} │", day_name)
                    } else {
                        format!("{:<12} │", "")
                    };

                    let time_str = if ev.all_day {
                        "All Day    ".to_string()
                    } else {
                        format!("{}-{}", ev.start.format("%H:%M"), ev.end.format("%H:%M"))
                    };

                    let summary_clean = ev.clean_summary();
                    let loc_str = ev
                        .clean_location()
                        .map(|l| format!(" ({})", l))
                        .unwrap_or_default();

                    writeln!(handle, "{} {} {}{}", prefix, time_str, summary_clean, loc_str)?;
                }
            }
        }
        writeln!(handle)?;
        Ok(())
    }

    pub fn print_search_results(query: &str, events: &[&Event]) -> io::Result<()> {
        let stdout = io::stdout();
        let mut handle = stdout.lock();

        writeln!(handle, "🔍 Search results for: \"{}\"", query)?;
        writeln!(handle, "{}", "─".repeat(60))?;

        if events.is_empty() {
            writeln!(handle, "  No matching events found.")?;
        } else {
            for ev in events {
                let date_str = ev.start.format("%Y-%m-%d").to_string();
                let time_str = if ev.all_day {
                    "ALL DAY".to_string()
                } else {
                    format!("{}-{}", ev.start.format("%H:%M"), ev.end.format("%H:%M"))
                };
                let summary_clean = ev.clean_summary();
                let loc_str = ev
                    .clean_location()
                    .map(|l| format!(" [{}]", l))
                    .unwrap_or_default();

                writeln!(
                    handle,
                    "  {}  {:<11} │ {:<25} │ UID: {}{}",
                    date_str, time_str, summary_clean, ev.uid, loc_str
                )?;
            }
        }
        writeln!(handle)?;
        Ok(())
    }
}

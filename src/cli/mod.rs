pub mod parser;
pub mod stdout;

use crate::config::{CalendarConfig, Config};
use crate::store::{Event, Store};
use anyhow::{Context, Result};
use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, Utc};
use parser::{parse_duration, parse_natural_event, parse_time};
use stdout::StdoutPrinter;
use uuid::Uuid;

#[derive(Debug, PartialEq, Eq)]
pub enum CalendarAction {
    ShowToday(String),
    ShowWeek(String),
    AddEvent {
        calendar_id: String,
        text: String,
    },
}

pub fn is_reserved_flag(candidate: &str) -> bool {
    matches!(
        candidate,
        "t" | "today"
            | "w"
            | "week"
            | "r"
            | "reload"
            | "h"
            | "help"
            | "V"
            | "version"
            | "d"
            | "date"
            | "dur"
            | "duration"
            | "c"
            | "calendar"
            | "l"
            | "location"
            | "m"
            | "description"
            | "from"
            | "to"
            | "client-id"
    )
}

pub fn find_matching_calendar<'a>(candidate: &str, config: &'a Config) -> Option<&'a CalendarConfig> {
    let cand_clean = candidate.trim().to_lowercase();
    if cand_clean.is_empty() {
        return None;
    }

    // 1. Exact match by id (case-insensitive)
    if let Some(c) = config.calendars.iter().find(|c| c.id.to_lowercase() == cand_clean) {
        return Some(c);
    }

    // 2. Exact match by name (case-insensitive, spaces replaced by '-' or direct)
    if let Some(c) = config.calendars.iter().find(|c| {
        c.name.to_lowercase() == cand_clean
            || c.name.to_lowercase().replace(' ', "-") == cand_clean
            || c.name.to_lowercase().replace(' ', "_") == cand_clean
    }) {
        return Some(c);
    }

    // 3. Prefix match if candidate has at least 2 characters
    if cand_clean.len() >= 2 {
        if let Some(c) = config.calendars.iter().find(|c| {
            c.id.to_lowercase().starts_with(&cand_clean)
        }) {
            return Some(c);
        }

        if let Some(c) = config.calendars.iter().find(|c| {
            c.name.to_lowercase().starts_with(&cand_clean)
                || c.name.to_lowercase().replace(' ', "-").starts_with(&cand_clean)
        }) {
            return Some(c);
        }
    }

    None
}

pub fn check_calendar_shortcut(args: &[String], config: &Config) -> Option<CalendarAction> {
    if args.len() < 2 {
        return None;
    }

    let mut cal_candidate_opt = None;
    let mut remaining_args = Vec::new();

    if args[1] == "add" {
        if args.len() >= 3 && args[2].starts_with('-') {
            let candidate = args[2].trim_start_matches('-');
            if !is_reserved_flag(candidate) {
                cal_candidate_opt = Some(candidate);
                remaining_args = args[3..].to_vec();
            }
        }
    } else if args[1].starts_with('-') {
        let candidate = args[1].trim_start_matches('-');
        if !is_reserved_flag(candidate) {
            cal_candidate_opt = Some(candidate);
            remaining_args = args[2..].to_vec();
        }
    }

    let candidate = cal_candidate_opt?;
    let matched_cal = find_matching_calendar(candidate, config)?;
    let cal_id = matched_cal.id.clone();

    if remaining_args.is_empty() {
        return Some(CalendarAction::ShowToday(cal_id));
    }

    if remaining_args.len() == 1 {
        let arg = remaining_args[0].as_str();
        if arg == "-t" || arg == "--today" {
            return Some(CalendarAction::ShowToday(cal_id));
        }
        if arg == "-w" || arg == "--week" {
            return Some(CalendarAction::ShowWeek(cal_id));
        }
    }

    let text = remaining_args.join(" ");
    Some(CalendarAction::AddEvent {
        calendar_id: cal_id,
        text,
    })
}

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

    pub fn show_today_for_calendar(store: &Store, calendar_id: &str) -> Result<()> {
        let today = Local::now().date_naive();
        let events: Vec<&Event> = store
            .index
            .events_for_date(today)
            .into_iter()
            .filter(|e| e.calendar_id.eq_ignore_ascii_case(calendar_id))
            .collect();
        println!("Calendar: {}", calendar_id);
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

    pub fn show_week_for_calendar(store: &Store, calendar_id: &str) -> Result<()> {
        let today = Local::now().date_naive();
        let days_from_mon = today.weekday().num_days_from_monday();
        let monday = today - Duration::days(days_from_mon as i64);

        let mut week_events = Vec::with_capacity(7);
        for d in 0..7 {
            let day = monday + Duration::days(d);
            let events: Vec<&Event> = store
                .index
                .events_for_date(day)
                .into_iter()
                .filter(|e| e.calendar_id.eq_ignore_ascii_case(calendar_id))
                .collect();
            week_events.push((day, events));
        }

        println!("Calendar: {}", calendar_id);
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

    pub fn copy_by_uid(
        store: &mut Store,
        uid_query: &str,
        target_date_str: Option<String>,
        target_time_str: Option<String>,
        target_cal: Option<&str>,
    ) -> Result<()> {
        let matching = store
            .index
            .all_events()
            .into_iter()
            .find(|e| e.uid == uid_query || e.uid.starts_with(uid_query))
            .cloned();

        let Some(existing) = matching else {
            println!("No event found with UID matching: {}", uid_query);
            return Ok(());
        };

        let today = Local::now().date_naive();
        let target_date = if let Some(d_str) = target_date_str {
            if let Ok(d) = NaiveDate::parse_from_str(&d_str, "%Y-%m-%d") {
                d
            } else if let Ok(d) = parser::parse_date(&d_str, today) {
                d
            } else {
                existing.start.date()
            }
        } else {
            existing.start.date()
        };

        let target_time = if let Some(t_str) = target_time_str {
            crate::cli::parser::parse_time_lenient(&t_str)
                .unwrap_or_else(|_| existing.start.time())
        } else {
            existing.start.time()
        };

        let dur = existing.end - existing.start;
        let new_start = NaiveDateTime::new(target_date, target_time);
        let new_end = new_start + dur;

        let cal_id = if let Some(input_cal) = target_cal {
            if let Some(matched) = store.config.calendars.iter().find(|c| {
                c.id.eq_ignore_ascii_case(input_cal)
                    || c.name.eq_ignore_ascii_case(input_cal)
                    || c.id.to_lowercase().starts_with(&input_cal.to_lowercase())
                    || c.name.to_lowercase().starts_with(&input_cal.to_lowercase())
            }) {
                matched.id.clone()
            } else {
                input_cal.to_string()
            }
        } else {
            existing.calendar_id.clone()
        };

        let new_uid = Uuid::new_v4().to_string();
        let new_event = Event {
            uid: new_uid.clone(),
            calendar_id: cal_id.clone(),
            summary: existing.summary.clone(),
            description: existing.description.clone(),
            location: existing.location.clone(),
            start: new_start,
            end: new_end,
            all_day: existing.all_day,
            rrule: existing.rrule.clone(),
            last_modified: Some(Utc::now()),
            created: Some(Utc::now()),
        };

        store.add_event(new_event.clone())?;
        println!(
            "Copied event: \"{}\" to {} {} - {} [Calendar: {}, UID: {}]",
            new_event.summary,
            new_event.start.format("%Y-%m-%d"),
            new_event.start.format("%H:%M"),
            new_event.end.format("%H:%M"),
            new_event.calendar_id,
            new_event.uid
        );
        Ok(())
    }

    pub fn add_from_natural(store: &mut Store, text: &str) -> Result<()> {
        Self::add_from_natural_with_calendar(store, None, text)
    }

    pub fn add_from_natural_with_calendar(
        store: &mut Store,
        target_cal: Option<&str>,
        text: &str,
    ) -> Result<()> {
        let today = Local::now().date_naive();
        let parsed = parse_natural_event(text, today)?;
        let uid = Uuid::new_v4().to_string();

        let cal_id = if let Some(input_cal) = target_cal {
            if let Some(matched) = store.config.calendars.iter().find(|c| {
                c.id.eq_ignore_ascii_case(input_cal)
                    || c.name.eq_ignore_ascii_case(input_cal)
                    || c.id.to_lowercase().starts_with(&input_cal.to_lowercase())
                    || c.name.to_lowercase().starts_with(&input_cal.to_lowercase())
            }) {
                matched.id.clone()
            } else {
                input_cal.to_string()
            }
        } else {
            store.config.default_calendar.clone()
        };

        let event = Event {
            uid: uid.clone(),
            calendar_id: cal_id.clone(),
            summary: parsed.summary,
            description: None,
            location: None,
            start: parsed.start,
            end: parsed.end,
            all_day: false,
            rrule: None,
            last_modified: Some(Utc::now()),
            created: Some(Utc::now()),
        };

        store.add_event(event.clone())?;

        let is_google = store
            .config
            .calendars
            .iter()
            .any(|c| c.id == cal_id && c.calendar_type == crate::config::CalendarType::Google);
        let sync_msg = if is_google { " [✓ Synced to Google]" } else { "" };

        let end_display = if event.end.date() != event.start.date() {
            format!("{} (+1d)", event.end.format("%H:%M"))
        } else {
            event.end.format("%H:%M").to_string()
        };

        println!(
            "Added event: \"{}\" on {} ({} - {}) [Calendar: {}]{}",
            event.summary,
            event.start.format("%Y-%m-%d"),
            event.start.format("%H:%M"),
            end_display,
            cal_id,
            sync_msg
        );
        Ok(())
    }

    pub fn add_from_flags(store: &mut Store, args: AddEventArgs<'_>) -> Result<()> {
        let today = Local::now().date_naive();
        let event_date = args.date.unwrap_or(today);

        let (start, end) = if let Some(t_str) = args.time {
            if let Some((t1, t2)) = parser::parse_time_range(t_str) {
                let start_dt = chrono::NaiveDateTime::new(event_date, t1);
                let mut end_dt = chrono::NaiveDateTime::new(event_date, t2);
                if end_dt <= start_dt {
                    end_dt += Duration::days(1);
                }
                (start_dt, end_dt)
            } else {
                let t = parse_time(t_str)?;
                let dur = if let Some(dur_str) = args.duration {
                    parse_duration(dur_str)?
                } else {
                    Duration::hours(1)
                };
                let start_dt = chrono::NaiveDateTime::new(event_date, t);
                let end_dt = start_dt + dur;
                (start_dt, end_dt)
            }
        } else {
            let dur = if let Some(dur_str) = args.duration {
                parse_duration(dur_str)?
            } else {
                Duration::hours(1)
            };
            let start_dt = chrono::NaiveDateTime::new(event_date, Local::now().time());
            let end_dt = start_dt + dur;
            (start_dt, end_dt)
        };
        let uid = Uuid::new_v4().to_string();

        let cal_id = if let Some(input_cal) = args.calendar {
            if let Some(matched) = store.config.calendars.iter().find(|c| {
                c.id.eq_ignore_ascii_case(input_cal)
                    || c.name.eq_ignore_ascii_case(input_cal)
            }) {
                matched.id.clone()
            } else {
                input_cal.to_string()
            }
        } else {
            store.config.default_calendar.clone()
        };

        let event = Event {
            uid: uid.clone(),
            calendar_id: cal_id.clone(),
            summary: args.title.to_string(),
            description: args.description.map(|s| s.to_string()),
            location: args.location.map(|s| s.to_string()),
            start,
            end,
            all_day: false,
            rrule: None,
            last_modified: Some(Utc::now()),
            created: Some(Utc::now()),
        };

        store.add_event(event.clone())?;

        let is_google = store
            .config
            .calendars
            .iter()
            .any(|c| c.id == cal_id && c.calendar_type == crate::config::CalendarType::Google);
        let sync_msg = if is_google { " [✓ Synced to Google]" } else { "" };

        let end_display = if event.end.date() != event.start.date() {
            format!("{} (+1d)", event.end.format("%H:%M"))
        } else {
            event.end.format("%H:%M").to_string()
        };

        println!(
            "Added event: \"{}\" on {} ({} - {}) [Calendar: {}]{}",
            event.summary,
            event.start.format("%Y-%m-%d"),
            event.start.format("%H:%M"),
            end_display,
            cal_id,
            sync_msg
        );
        Ok(())
    }

    pub fn login(store: &mut Store, cli_client_id: Option<&str>) -> Result<()> {
        use std::io::{self, BufRead, Write};

        println!("========================================");
        println!("       calres Calendar Login");
        println!("========================================");
        println!();
        println!("Select calendar service to sync:");
        println!("  1) Google Calendar");
        println!("  2) CalDAV / Nextcloud (coming soon)");
        println!();
        print!("Enter choice [1]: ");
        io::stdout().flush()?;

        let mut input = String::new();
        let stdin = io::stdin();
        stdin.lock().read_line(&mut input)?;
        let choice = input.trim();

        if choice.is_empty() || choice == "1" || choice.eq_ignore_ascii_case("google") {
            println!();
            println!("Configuring Google Calendar synchronization...");

            // Check if there's already a configured non-placeholder Google client_id
            let existing_client_id = cli_client_id
                .map(|s| s.to_string())
                .or_else(|| {
                    store
                        .config
                        .calendars
                        .iter()
                        .find(|c| c.calendar_type == crate::config::CalendarType::Google)
                        .and_then(|c| c.client_id.clone())
                        .filter(|cid| cid != crate::sync::google::DEFAULT_CLIENT_ID && !cid.trim().is_empty())
                })
                .or_else(|| std::env::var("GOOGLE_CLIENT_ID").ok())
                .or_else(|| std::env::var("CALRES_GOOGLE_CLIENT_ID").ok());

            let client_id = if let Some(cid) = existing_client_id {
                println!("Using configured Google Client ID: {}", cid);
                print!("Press Enter to keep this ID or paste a new Client ID: ");
                io::stdout().flush()?;
                let mut cid_input = String::new();
                stdin.lock().read_line(&mut cid_input)?;
                let trimmed = cid_input.trim();
                if trimmed.is_empty() {
                    cid
                } else {
                    trimmed.to_string()
                }
            } else {
                println!("A Google Cloud OAuth 2.0 Client ID is required for Google Calendar sync.");
                println!("(Create one at: https://console.cloud.google.com -> Credentials -> OAuth client ID -> Desktop app)");
                println!();
                print!("Enter your Google OAuth Client ID: ");
                io::stdout().flush()?;
                let mut cid_input = String::new();
                stdin.lock().read_line(&mut cid_input)?;
                let trimmed = cid_input.trim();
                if trimmed.is_empty() {
                    println!("[!] Note: No Client ID entered; using demo placeholder.");
                    crate::sync::google::DEFAULT_CLIENT_ID.to_string()
                } else {
                    trimmed.to_string()
                }
            };

            // Check for client_secret in existing saved tokens or env
            let saved_secret = crate::sync::google::load_google_tokens()
                .ok()
                .and_then(|t| t.client_secret)
                .or_else(|| std::env::var("GOOGLE_CLIENT_SECRET").ok())
                .or_else(|| std::env::var("CALRES_GOOGLE_CLIENT_SECRET").ok());

            let client_secret = if let Some(sec) = saved_secret {
                println!("Using previously saved Google Client Secret.");
                print!("Press Enter to keep this secret or paste a new one: ");
                io::stdout().flush()?;
                let mut sec_input = String::new();
                stdin.lock().read_line(&mut sec_input)?;
                let trimmed = sec_input.trim();
                if trimmed.is_empty() {
                    sec
                } else {
                    trimmed.to_string()
                }
            } else {
                print!("Enter your Google OAuth Client Secret (starts with GOCSPX-...): ");
                io::stdout().flush()?;
                let mut sec_input = String::new();
                stdin.lock().read_line(&mut sec_input)?;
                sec_input.trim().to_string()
            };

            // Update or create google calendar entry in config
            if let Some(cal) = store
                .config
                .calendars
                .iter_mut()
                .find(|c| c.calendar_type == crate::config::CalendarType::Google)
            {
                cal.client_id = Some(client_id.clone());
            } else {
                store.config.calendars.push(crate::config::CalendarConfig {
                    id: "google".to_string(),
                    name: "Google Calendar".to_string(),
                    color: "green".to_string(),
                    calendar_type: crate::config::CalendarType::Google,
                    url: None,
                    user: None,
                    auth_service: Some("calres_google_oauth".to_string()),
                    client_id: Some(client_id.clone()),
                    read_only: false,
                });
            }
            let _ = store.config.save();
            let _ = store.config.ensure_dirs();

            let redirect_uri = crate::sync::google::DEFAULT_REDIRECT_URI;

            // Bind listener to port 8085 BEFORE opening the browser
            let listener = match std::net::TcpListener::bind("127.0.0.1:8085") {
                Ok(l) => l,
                Err(e) => {
                    println!("[!] Failed to bind to 127.0.0.1:8085: {}", e);
                    println!("    Please make sure port 8085 is not already in use by another program.");
                    return Err(e.into());
                }
            };

            let auth_url = crate::sync::google::build_google_auth_url(&client_id, redirect_uri);

            println!();
            println!("Generated Google OAuth authorization link:");
            println!("--------------------------------------------------------------------------------");
            println!("{}", auth_url);
            println!("--------------------------------------------------------------------------------");
            println!();
            println!("Opening link in your default browser to select Google account...");

            match crate::sync::google::open_in_browser(&auth_url) {
                Ok(()) => {
                    println!("[✓] Browser opened successfully!");
                    println!("Please select your Google account in the browser to authorize calendar sync.");
                }
                Err(_) => {
                    println!("[!] Could not automatically open browser.");
                    println!("Please copy and paste the link above into your web browser to select your account.");
                }
            }
            println!();
            println!("Listening for Google authorization callback on http://127.0.0.1:8085...");
            println!("(If Firefox currently displays \"Unable to connect\" from a previous attempt, simply refresh that tab!)");
            println!();

            let code = crate::sync::google::listen_for_auth_code(listener)?;
            println!("[✓] Authorization code received from browser!");
            println!("Exchanging authorization code with Google for tokens...");

            let tokens = crate::sync::google::exchange_code_for_tokens(
                &client_id,
                &client_secret,
                &code,
                redirect_uri,
            )?;
            let token_path = crate::sync::google::save_google_tokens(&tokens)?;
            println!();
            println!("================================================================================");
            println!(" [✓] Successfully authenticated with Google Calendar!");
            println!(" Tokens saved securely to: {}", token_path.display());
            println!("================================================================================");
            println!();
            println!("Synchronizing events from Google Calendar...");
            match crate::sync::SyncEngine::sync_all(&mut store.config) {
                Ok(count) => {
                    println!("[✓] Successfully synchronized {} events across your calendars!", count);
                }
                Err(e) => {
                    println!("[!] Note: Could not immediately synchronize events: {}", e);
                    println!("    You can synchronize anytime by running: calres sync");
                }
            }
            println!();
            Ok(())
        } else if choice == "2" || choice.eq_ignore_ascii_case("caldav") {
            println!();
            println!("CalDAV support is coming soon! Please check back in a future release.");
            Ok(())
        } else {
            println!("Invalid selection '{}'. Aborted.", choice);
            Ok(())
        }
    }
}

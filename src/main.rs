use anyhow::Result;
use rescal::cli::{self, CliRunner};
use rescal::config::Config;
use rescal::store::Store;
use rescal::sync::SyncEngine;
use rescal::tui::app::App;
use rescal::tui::TuiApp;
use chrono::NaiveDate;
use clap::{Parser, Subcommand};

const HELP_EXAMPLES: &str = "\
EXAMPLES:
  1. Interactive TUI Mode:
    rescal                                Launch full interactive TUI (Week view by default)
    c                                     Short alias for rescal

  2. Fast Schedule Inspection (CLI):
    rescal -t, --today                    Print today's schedule and exit (<10ms)
    rescal -w, --week                     Print current week's schedule (Monday to Sunday)
    rescal -work                          Print today's schedule for \"work\" calendar
    rescal -work -w                       Print current week for \"work\" calendar

  3. Quick Natural Language Event Creation (quotes optional):
    rescal Team Standup tomorrow at 10am
    rescal Sprint Planning next monday at 10
    rescal Gym workout last sat at 17
    rescal Hangout with Alex last sat 2030-0120
    rescal test 2 today at 17
    rescal Client call next mon 1430 for 1h
    rescal Dinner with Alice last saturday 20:00
    rescal -work Architecture Review tomorrow at 14:00

  4. Explicit Flag Event Creation (add, quotes optional):
    rescal add Quarterly Planning -d 2026-09-10 -t 14:00 --dur 2h
    rescal add Lunch with Sarah -t 12:30 --dur 1h -l Trattoria
    rescal add -work Client Demo -t 15:00 --dur 45m -m MVP Release Review

  5. List Events:
    rescal list -d 2026-09-15             List events on a specific date
    rescal list --from 2026-09-01 --to 2026-09-30  List events across a date range

  6. Search Events (quotes optional):
    rescal search standup                 Search titles, descriptions, and locations
    rescal search Team Standup

  7. Copy & Duplicate Events:
    rescal copy <UID>                     Duplicate event with new UID
    rescal copy <UID> -d tomorrow         Copy event to tomorrow at same time
    rescal copy <UID> -d next mon -t 10   Copy to next Monday at 10:00

  8. Delete Events:
    rescal delete <UID>                   Delete event by UID
    rescal delete <UID> -c work           Delete event from a specific calendar

  9. Calendar Synchronization & Reload:
    rescal reload / rescal sync           Trigger two-way sync with remote providers (pull & push)
    rescal -r                             Quick sync/reload flag

  10. Provider Authentication & Setup:
    rescal login                          Interactive login (Google Calendar)
    rescal login --client-id <ID>         Provide Google OAuth Client ID directly
    rescal login --caldav <URL> --username <USER>  Connect a CalDAV server (e.g. Radicale)

SUPPORTED DATE FORMATS:
  Relative days:     today, tomorrow, yesterday
  Relative weekdays: next mon, next monday, last sat, last saturday, this fri
  Specific dates:    2026-09-15, on 2026-09-15, on next monday

SUPPORTED TIME FORMATS:
  Pure hours:        17, 9, at 17, at 9 (resolves to 17:00, 09:00)
  Compact numbers:   1730, 930 (resolves to 17:30, 09:30)
  12-hour AM/PM:     5pm, 10am, 5:30pm (resolves to 17:00, 10:00, 17:30)
  24-hour with PM:   17pm, 17:30pm (gracefully preserved as 17:00, 17:30)
  Standard 24-hour:  17:30, 09:30, 9:30
  Time ranges:       2030-0120, 20:30-01:20, 1400-1630, 8pm-2am (midnight crossing supported)

TUI KEYBINDINGS SUMMARY:
  Views:             1: Day (3-Col)  2: Week  3: Month  4: Year
  Navigation:        h / l: Move day       j / k: Next / prev event
                     w / b: Next / prev week or month
                     t: Jump to today and focus nearest event by time
  Event Resizing:    Ctrl+j / Ctrl+k: Increase / decrease duration by 15m
  Event Shifting:    Shift+J / Shift+K: Slide event earlier / later by 15m
                     Shift+H / Shift+L: Move event to previous / next day
  Yank & Paste:      y: Yank event (enters Yank Mode for hourly movement)
                     j / k (in Yank Mode): Move event hourly up / down (whole view)
                     p: Paste yanked event at target date & hour
  Actions:           d / c: Duplicate event modal  x: Delete event
                     a: Add event modal            e: Edit selected event modal
                     r / s: Reload & synchronize calendars
                     /: Search events              ?: Help modal  q: Quit";

#[derive(Parser, Debug)]
#[command(
    name = "rescal",
    author,
    version,
    about = "Ultra-fast terminal calendar (CLI + TUI)",
    after_help = HELP_EXAMPLES
)]
struct Cli {
    /// Show today's schedule and exit immediately
    #[arg(short = 't', long = "today")]
    today: bool,

    /// Show this week's schedule and exit immediately
    #[arg(short = 'w', long = "week")]
    week: bool,

    /// Synchronize/reload all calendars with remote providers and exit
    #[arg(short = 'r', long = "reload")]
    reload: bool,

    /// Subcommand or natural language event string
    #[command(subcommand)]
    command: Option<Commands>,

    /// Quick natural language input if no subcommand was matched
    #[arg(trailing_var_arg = true)]
    natural_input: Vec<String>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Add an event with explicit flags or natural language
    #[command(after_help = "\
EXAMPLES:
  rescal add Architecture Review -d 2026-09-08 -t 14:00 --dur 1h
  rescal add Sprint Planning -t 10:00 --dur 45m -c work
  rescal add test 2 today at 17
  rescal add dinner with friends tomorrow at 8pm
  rescal add -work Client Presentation -t 15:00 --dur 1h")]
    Add {
        /// Event title or natural language expression (no quotes required)
        #[arg(required = true, num_args = 1..)]
        title: Vec<String>,

        /// Event date (YYYY-MM-DD, default: today)
        #[arg(short = 'd', long = "date")]
        date: Option<NaiveDate>,

        /// Start time (e.g. 14:00, 2pm, 1730, 17)
        #[arg(short = 't', long = "time")]
        time: Option<String>,

        /// Duration (e.g. 30m, 1h, 1h30m, default: 1h)
        #[arg(long = "dur", alias = "duration")]
        duration: Option<String>,

        /// Destination calendar ID
        #[arg(short = 'c', long = "calendar")]
        calendar: Option<String>,

        /// Event location
        #[arg(short = 'l', long = "location")]
        location: Option<String>,

        /// Description or notes
        #[arg(short = 'm', long = "description")]
        description: Option<String>,
    },

    /// List events for a given date or range
    #[command(after_help = "\
EXAMPLES:
  rescal list -d 2026-09-15
  rescal list --from 2026-09-01 --to 2026-09-30")]
    List {
        /// Specific date (YYYY-MM-DD)
        #[arg(short = 'd', long = "date")]
        date: Option<NaiveDate>,

        /// Start of range (YYYY-MM-DD)
        #[arg(long = "from")]
        from: Option<NaiveDate>,

        /// End of range (YYYY-MM-DD)
        #[arg(long = "to")]
        to: Option<NaiveDate>,

        /// Optional trailing text for natural language fallback (e.g. `c list groceries tomorrow at 5pm`)
        #[arg(trailing_var_arg = true)]
        extra: Vec<String>,
    },

    /// Copy/duplicate an event by UID
    #[command(after_help = "\
EXAMPLES:
  rescal copy 3fa85f64
  rescal copy 3fa85f64 -d 2026-09-10
  rescal copy 3fa85f64 -d tomorrow -t 14:00 -c work")]
    Copy {
        /// UID (or prefix) of the event to copy
        uid: String,

        /// Optional target date (YYYY-MM-DD or relative like 'tomorrow', 'next mon')
        #[arg(short = 'd', long = "date")]
        date: Option<String>,

        /// Optional target start time (e.g. 14:00, 2pm, 1400)
        #[arg(short = 't', long = "time")]
        time: Option<String>,

        /// Target calendar ID
        #[arg(short = 'c', long = "calendar")]
        calendar: Option<String>,

        /// Optional trailing text for natural language fallback
        #[arg(trailing_var_arg = true)]
        extra: Vec<String>,
    },

    /// Delete an event by UID
    #[command(after_help = "\
EXAMPLES:
  rescal delete 3fa85f64-5717-4562-b3fc-2c963f66afa6
  rescal delete 3fa85f64 -c work")]
    Delete {
        /// UID of the event to delete
        uid: String,

        /// Calendar ID (optional, defaults to event's calendar or default)
        #[arg(short = 'c', long = "calendar")]
        calendar: Option<String>,

        /// Optional trailing text for natural language fallback
        #[arg(trailing_var_arg = true)]
        extra: Vec<String>,
    },

    /// Search events by title, description, or location
    #[command(after_help = "\
EXAMPLES:
  rescal search standup
  rescal search Team Standup")]
    Search {
        /// Search query term (no quotes required)
        #[arg(required = true, num_args = 1..)]
        query: Vec<String>,
    },

    /// Trigger remote calendar synchronization (Google Calendar, CalDAV/Radicale)
    #[command(alias = "reload", after_help = "\
EXAMPLES:
  rescal sync
  rescal reload")]
    Sync {
        /// Optional trailing text for natural language fallback (e.g. `c sync database tomorrow at 10am`)
        #[arg(trailing_var_arg = true)]
        extra: Vec<String>,
    },

    /// Log in to a calendar provider (Google Calendar or CalDAV/Radicale)
    #[command(after_help = "\
EXAMPLES:
  rescal login
  rescal login --client-id 123456789.apps.googleusercontent.com
  rescal login --caldav https://calendar.example.com --username user
  rescal login --caldav https://radicale.example.com --username user --ca-cert /path/to/root.crt")]
    Login {
        /// Optional Google OAuth Client ID
        #[arg(long = "client-id")]
        client_id: Option<String>,

        /// CalDAV server base URL (enables CalDAV/Radicale login)
        #[arg(long = "caldav")]
        caldav: Option<String>,

        /// CalDAV username
        #[arg(long = "username")]
        username: Option<String>,

        /// Read the CalDAV password from stdin (first line) instead of prompting
        #[arg(long = "password-stdin")]
        password_stdin: bool,

        /// Optional CA certificate (PEM) for a self-signed CalDAV server
        #[arg(long = "ca-cert")]
        ca_cert: Option<String>,
    },
}

fn ensure_initial_sync(store: &mut Store) -> Result<()> {
    // Fast in-memory check first: avoid touching the filesystem when every remote calendar has events.
    let empty_remote_cals: Vec<_> = store
        .config
        .calendars
        .iter()
        .filter(|cal| cal.calendar_type != rescal::config::CalendarType::Local)
        .filter(|cal| !store.index.has_events_for_calendar(&cal.id))
        .collect();

    if empty_remote_cals.is_empty() {
        return Ok(());
    }

    if let Ok(cal_dir) = Config::calendars_dir() {
        let data_dir = cal_dir.parent().map(|p| p.to_path_buf());
        let has_google_tokens = data_dir
            .as_ref()
            .is_some_and(|p| p.join("google_tokens.json").exists());
        let has_caldav_creds = data_dir
            .as_ref()
            .is_some_and(|p| p.join("caldav_credentials.json").exists());

        let needs_sync = empty_remote_cals.iter().any(|cal| match cal.calendar_type {
            rescal::config::CalendarType::Local => false,
            rescal::config::CalendarType::Google => has_google_tokens,
            rescal::config::CalendarType::Caldav => {
                has_caldav_creds && !rescal::sync::caldav::has_synced_calendar(&cal.id)
            }
        });

        if needs_sync {
            eprintln!("Performing initial calendar synchronization...");
            let _ = SyncEngine::sync_all(&mut store.config);
            if let Ok(reloaded) = Store::load(Config::load()?) {
                *store = reloaded;
            }
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    let raw_args: Vec<String> = std::env::args().collect();
    let config = Config::load()?;

    // Check for quick calendar shortcut: e.g. `c -work gym workout` or `c add -work gym workout`
    if let Some(action) = rescal::cli::check_calendar_shortcut(&raw_args, &config) {
        let mut store = Store::load(config)?;
        ensure_initial_sync(&mut store)?;
        match action {
            rescal::cli::CalendarAction::ShowToday(cal_id) => {
                return CliRunner::show_today_for_calendar(&store, &cal_id);
            }
            rescal::cli::CalendarAction::ShowWeek(cal_id) => {
                return CliRunner::show_week_for_calendar(&store, &cal_id);
            }
            rescal::cli::CalendarAction::AddEvent { calendar_id, text } => {
                return CliRunner::add_from_natural_with_calendar(&mut store, Some(&calendar_id), &text);
            }
        }
    }

    let cli = Cli::parse();
    let mut store = Store::load(config)?;

    if !matches!(cli.command, Some(Commands::Login { .. })) {
        ensure_initial_sync(&mut store)?;
    }

    // 0. Fast path: reload / sync
    if cli.reload {
        println!("Synchronizing remote calendars...");
        let count = SyncEngine::sync_all(&mut store.config)?;
        println!("Synchronization complete. Total events synchronized: {}.", count);
        return Ok(());
    }

    // 1. Fast path: today
    if cli.today {
        return CliRunner::show_today(&store);
    }

    // 2. Fast path: week
    if cli.week {
        return CliRunner::show_week(&store);
    }

    // 3. Subcommand dispatch
    if let Some(cmd) = cli.command {
        match cmd {
            Commands::Login {
                client_id,
                caldav,
                username,
                password_stdin,
                ca_cert,
            } => {
                if let Some(server_url) = caldav.as_deref() {
                    return CliRunner::login_caldav(
                        &mut store,
                        server_url,
                        username.as_deref(),
                        password_stdin,
                        ca_cert.as_deref(),
                    );
                }
                return CliRunner::login(&mut store, client_id.as_deref());
            }
            Commands::Add {
                title,
                date,
                time,
                duration,
                calendar,
                location,
                description,
            } => {
                let full_title = title.join(" ");
                if date.is_none()
                    && time.is_none()
                    && duration.is_none()
                    && location.is_none()
                    && description.is_none()
                {
                    return CliRunner::add_from_natural_with_calendar(
                        &mut store,
                        calendar.as_deref(),
                        &full_title,
                    );
                }

                return CliRunner::add_from_flags(
                    &mut store,
                    cli::AddEventArgs {
                        title: &full_title,
                        date,
                        time: time.as_deref(),
                        duration: duration.as_deref(),
                        calendar: calendar.as_deref(),
                        location: location.as_deref(),
                        description: description.as_deref(),
                    },
                );
            }
            Commands::List {
                date,
                from,
                to,
                extra,
            } => {
                if !extra.is_empty() {
                    let full_text = format!("list {}", extra.join(" "));
                    return CliRunner::add_from_natural(&mut store, &full_text);
                }
                let from_date = date.or(from);
                let to_date = date.or(to);
                return CliRunner::show_list(&store, from_date, to_date);
            }
            Commands::Copy {
                uid,
                date,
                time,
                calendar,
                extra,
            } => {
                if !extra.is_empty() {
                    let full_text = format!("copy {} {}", uid, extra.join(" "));
                    return CliRunner::add_from_natural(&mut store, &full_text);
                }
                return CliRunner::copy_by_uid(
                    &mut store,
                    &uid,
                    date,
                    time,
                    calendar.as_deref(),
                );
            }
            Commands::Delete {
                uid,
                calendar,
                extra,
            } => {
                if !extra.is_empty() {
                    let full_text = format!("delete {} {}", uid, extra.join(" "));
                    return CliRunner::add_from_natural(&mut store, &full_text);
                }
                return CliRunner::delete_by_uid(&mut store, &uid, calendar.as_deref());
            }
            Commands::Search { query } => {
                let q = query.join(" ");
                return CliRunner::search(&store, &q);
            }
            Commands::Sync { extra } => {
                if !extra.is_empty() {
                    let full_text = format!("sync {}", extra.join(" "));
                    return CliRunner::add_from_natural(&mut store, &full_text);
                }
                println!("Synchronizing remote calendars...");
                let count = SyncEngine::sync_all(&mut store.config)?;
                println!("Synchronization complete. Total events synchronized: {}.", count);
                return Ok(());
            }
        }
    }

    // 4. Natural language quick add (e.g. `c "Dinner with friends tomorrow at 8pm"`)
    if !cli.natural_input.is_empty() {
        let input_text = cli.natural_input.join(" ");
        return CliRunner::add_from_natural(&mut store, &input_text);
    }

    // 5. Default: Interactive TUI mode
    let app = App::new(store);
    TuiApp::run(app)
}

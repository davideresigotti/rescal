//! Headless command line (AGENTS.md §3.3): argument parsing and every
//! command that runs without entering the TUI.

pub mod parser;
pub mod stdout;

use crate::config::{CalendarKind, Config};
use crate::paths::Paths;
use crate::store::{Event, Store, query};
use crate::sync::{self, CalendarReport, caldav, oauth, secrets};
use anyhow::{Context, Result, bail};
use chrono::{Datelike, Duration, Local, NaiveDate, NaiveTime, Timelike};
use clap::{Parser, Subcommand, ValueEnum};
use std::io::{BufRead, Write};

const HELP_EXAMPLES: &str = "\
EXAMPLES:
  1. Interactive TUI Mode:
    rescal                                Launch the full interactive TUI (Week view)
    c                                     Short alias (alias c=rescal)

  2. Fast Schedule Inspection (CLI):
    rescal -t, --today                    Print today's schedule and exit (<10ms)
    rescal -w, --week                     Print this week's schedule (Monday to Sunday)
    rescal -work                          Print today's schedule of the \"work\" calendar
    rescal -work -w                       Print this week of the \"work\" calendar
    rescal calendars                      List calendars, their type and event counts

  3. Quick Natural Language Event Creation (quotes optional):
    rescal Team Standup tomorrow at 10am
    rescal Sprint Planning next monday at 10
    rescal Gym workout last sat at 17
    rescal Hangout with Alex last sat 2030-0120
    rescal Client call next mon 1430 for 1h
    rescal Doctor appointment next mon 14:30 45m
    rescal -work Architecture Review tomorrow at 14:00

  4. Explicit Flag Event Creation (add, quotes optional):
    rescal add Quarterly Planning -d 2026-09-10 -t 14:00 --dur 2h
    rescal add Lunch with Alex -d tomorrow -t 12:30 --dur 1h -l Trattoria
    rescal add Holiday -d 2026-12-24 --all-day -c personal

  5. List, Search, Copy and Delete:
    rescal list -d 2026-09-15             Events on a date
    rescal list --from 2026-09-01 --to 2026-09-30
    rescal search standup                 Search titles, descriptions and locations
    rescal copy <UID> -d next mon -t 10   Duplicate an event (UID prefix is enough)
    rescal delete <UID> [-c work]         Delete an event

  6. Synchronization:
    rescal sync / rescal reload / -r      Two-way sync with every remote calendar

  7. Accounts:
    rescal login                          Choose a provider interactively
    rescal login google                   Google Calendar (browser login, your own OAuth client)
    rescal login caldav cloud.example.com -u alex
                                          Self-hosted CalDAV (Nextcloud, Radicale, Baikal, ...)
    rescal logout [google|caldav [ACCOUNT]]
                                          Remove stored credentials (local events untouched)
    rescal logout --remove [--yes]        Also delete ALL local event data (never remote data)

SUPPORTED DATE FORMATS:
  Relative days:     today, tomorrow, yesterday
  Relative weekdays: next mon, next monday, last sat, last saturday, this fri, friday
  Specific dates:    2026-09-15, on 2026-09-15, on next monday

SUPPORTED TIME FORMATS:
  Pure hours:        17, 9, at 17, at 9 (resolves to 17:00, 09:00)
  Compact numbers:   1730, 930 (resolves to 17:30, 09:30)
  12-hour AM/PM:     5pm, 10am, 5:30pm (resolves to 17:00, 10:00, 17:30)
  24-hour with PM:   17pm, 17:30pm (gracefully preserved as 17:00, 17:30)
  Standard 24-hour:  17:30, 09:30, 9:30
  Time ranges:       2030-0120, 20:30-01:20, 1400-1630, 8pm-2am, from 9 to 11
  Durations:         for 2h, for 45m, for 1h30m, for 2 hours, 14:30 45m

TUI KEYBINDINGS SUMMARY:
  Views:             1: Day (3-Col)  2: Week  3: Month  4: Year
  Navigation:        h / l: Move day       j / k: Next / prev event
                     w / b: Next / prev week or month   t: Today
  Event Resizing:    Ctrl+j / Ctrl+k: Increase / decrease duration by 15m
  Event Shifting:    Shift+J / Shift+K: Slide event later / earlier by 15m
                     Shift+H / Shift+L: Move event to previous / next day
  Yank & Paste:      y: Yank event (enters Yank Mode for hourly movement)
                     j / k (in Yank Mode): Move hourly   p: Paste
  Actions:           a: Add  e: Edit  d / c: Duplicate  x: Delete
                     r / s: Sync   /: Search   ?: Help   q: Quit";

#[derive(Parser, Debug)]
#[command(
    name = "rescal",
    version,
    about = "Ultra-fast terminal calendar (CLI + TUI) with Google Calendar and CalDAV sync",
    after_help = HELP_EXAMPLES
)]
pub struct Cli {
    /// Show today's schedule and exit
    #[arg(short = 't', long = "today")]
    today: bool,

    /// Show this week's schedule and exit
    #[arg(short = 'w', long = "week")]
    week: bool,

    /// Synchronize all remote calendars and exit
    #[arg(short = 'r', long = "reload")]
    reload: bool,

    #[command(subcommand)]
    command: Option<Command>,

    /// Natural language event to add, e.g. `Gym tomorrow at 17`
    #[arg(trailing_var_arg = true)]
    natural_input: Vec<String>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Add an event with flags or natural language
    #[command(after_help = "\
EXAMPLES:
  rescal add Architecture Review -d 2026-09-08 -t 14:00 --dur 1h
  rescal add Sprint Planning -t 10:00 --dur 45m -c work
  rescal add Holiday -d 2026-12-24 --all-day
  rescal add dinner with friends tomorrow at 8pm
  rescal add -work Client Presentation -t 15:00 --dur 1h")]
    Add {
        /// Title, or a full natural-language description when no flags are given
        #[arg(required = true, num_args = 1..)]
        title: Vec<String>,
        /// Date: YYYY-MM-DD, today, tomorrow, next mon, ... (default: today)
        #[arg(short = 'd', long = "date")]
        date: Option<String>,
        /// Start time or range: 14:00, 2pm, 1730, 17, 9-11 (default: now)
        #[arg(short = 't', long = "time")]
        time: Option<String>,
        /// Duration: 30m, 1h, 1h30m (default: 1h)
        #[arg(long = "dur", alias = "duration")]
        duration: Option<String>,
        /// All-day event
        #[arg(long = "all-day")]
        all_day: bool,
        /// Destination calendar (id or name; default: default_calendar)
        #[arg(short = 'c', long = "calendar")]
        calendar: Option<String>,
        /// Location
        #[arg(short = 'l', long = "location")]
        location: Option<String>,
        /// Description or notes
        #[arg(short = 'm', long = "description")]
        description: Option<String>,
    },

    /// List events for a date or date range
    #[command(after_help = "\
EXAMPLES:
  rescal list -d 2026-09-15
  rescal list -d tomorrow
  rescal list --from 2026-09-01 --to 2026-09-30")]
    List {
        /// Date (YYYY-MM-DD or relative)
        #[arg(short = 'd', long = "date")]
        date: Option<String>,
        /// Start of range
        #[arg(long = "from")]
        from: Option<String>,
        /// End of range
        #[arg(long = "to")]
        to: Option<String>,
        /// Words after `list` turn the command into a quick add (`c list groceries tomorrow`)
        #[arg(trailing_var_arg = true, hide = true)]
        extra: Vec<String>,
    },

    /// Duplicate an event by UID (a unique prefix is enough)
    #[command(after_help = "\
EXAMPLES:
  rescal copy 3fa85f64
  rescal copy 3fa85f64 -d tomorrow
  rescal copy 3fa85f64 -d 2026-09-10 -t 14:00 -c work")]
    Copy {
        uid: String,
        /// Target date (default: same date)
        #[arg(short = 'd', long = "date", num_args = 1..)]
        date: Vec<String>,
        /// Target start time (default: same time)
        #[arg(short = 't', long = "time")]
        time: Option<String>,
        /// Target calendar (default: same calendar)
        #[arg(short = 'c', long = "calendar")]
        calendar: Option<String>,
        #[arg(trailing_var_arg = true, hide = true)]
        extra: Vec<String>,
    },

    /// Delete an event by UID (a unique prefix is enough)
    #[command(after_help = "\
EXAMPLES:
  rescal delete 3fa85f64-5717-4562-b3fc-2c963f66afa6
  rescal delete 3fa85f64 -c work")]
    Delete {
        uid: String,
        /// Only look in this calendar
        #[arg(short = 'c', long = "calendar")]
        calendar: Option<String>,
        #[arg(trailing_var_arg = true, hide = true)]
        extra: Vec<String>,
    },

    /// Search events by title, description, or location
    Search {
        #[arg(required = true, num_args = 1..)]
        query: Vec<String>,
    },

    /// Two-way sync with every remote calendar (Google, CalDAV)
    #[command(alias = "reload")]
    Sync {
        #[arg(trailing_var_arg = true, hide = true)]
        extra: Vec<String>,
    },

    /// List configured calendars
    Calendars,

    /// Connect a calendar account
    #[command(after_help = "\
EXAMPLES:
  rescal login
  rescal login google
  rescal login google --client-id 123456789.apps.googleusercontent.com
  rescal login caldav https://cloud.example.com -u alex
  rescal login caldav https://dav.example.com/dav/calendars/alex/ -u alex --name home
  pass show dav | rescal login caldav dav.example.com -u alex --password-stdin")]
    Login {
        #[command(subcommand)]
        provider: Option<LoginProvider>,
        /// Google OAuth client ID (implies Google)
        #[arg(long = "client-id")]
        client_id: Option<String>,
        /// Google OAuth client secret (implies Google)
        #[arg(long = "client-secret")]
        client_secret: Option<String>,
    },

    /// Remove stored credentials (local events are kept unless --remove)
    #[command(after_help = "\
EXAMPLES:
  rescal logout                 Remove all stored credentials
  rescal logout google
  rescal logout caldav home
  rescal logout --remove        Also delete ALL local events (asks first)
  rescal logout --remove --yes")]
    Logout {
        /// Only this provider (default: all)
        provider: Option<ProviderArg>,
        /// CalDAV account id (default: all CalDAV accounts)
        account: Option<String>,
        /// Also delete every local event file in every calendar (never remote data)
        #[arg(long = "remove")]
        remove: bool,
        /// Skip the confirmation prompt for --remove
        #[arg(long = "yes", requires = "remove")]
        yes: bool,
    },
}

#[derive(Subcommand, Debug)]
enum LoginProvider {
    /// Google Calendar via browser login (OAuth loopback + PKCE)
    Google {
        #[arg(long = "client-id")]
        client_id: Option<String>,
        #[arg(long = "client-secret")]
        client_secret: Option<String>,
    },
    /// Self-hosted CalDAV server (Nextcloud, Radicale, Baikal, SOGo, ...)
    Caldav {
        /// Server, principal, or calendar URL (https:// is assumed)
        url: String,
        /// Username
        #[arg(short = 'u', long = "user")]
        user: Option<String>,
        /// Account id to use in config.toml (default: derived from the host)
        #[arg(long = "name")]
        name: Option<String>,
        /// Read the password from stdin instead of prompting
        #[arg(long = "password-stdin")]
        password_stdin: bool,
    },
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
enum ProviderArg {
    Google,
    Caldav,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CalendarAction {
    ShowToday(String),
    ShowWeek(String),
    AddEvent { calendar_id: String, text: String },
}

/// Flags that must never be read as a `-<calendar>` shortcut.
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
            | "all-day"
            | "c"
            | "calendar"
            | "l"
            | "location"
            | "m"
            | "description"
            | "from"
            | "to"
            | "client-id"
            | "client-secret"
            | "u"
            | "user"
            | "name"
            | "password-stdin"
            | "remove"
            | "yes"
    )
}

/// Detects `c -work [...]` and `c add -work ...` before clap parsing.
pub fn check_calendar_shortcut(args: &[String], config: &Config) -> Option<CalendarAction> {
    let (flag, rest) = match args.get(1)?.as_str() {
        "add" => (args.get(2)?, args.get(3..)?),
        _ => (args.get(1)?, args.get(2..)?),
    };
    let candidate = flag.strip_prefix('-')?.trim_start_matches('-');
    if is_reserved_flag(candidate) {
        return None;
    }
    let calendar_id = config.find_calendar(candidate)?.id.clone();
    match rest {
        [] => Some(CalendarAction::ShowToday(calendar_id)),
        [one] if one == "-t" || one == "--today" => Some(CalendarAction::ShowToday(calendar_id)),
        [one] if one == "-w" || one == "--week" => Some(CalendarAction::ShowWeek(calendar_id)),
        _ => Some(CalendarAction::AddEvent {
            calendar_id,
            text: rest.join(" "),
        }),
    }
}

/// Entry point for every invocation (`args` includes the program name).
pub fn run(paths: Paths, args: Vec<String>) -> Result<()> {
    let config = Config::load(&paths)?;
    let out = &mut std::io::stdout().lock();

    if let Some(action) = check_calendar_shortcut(&args, &config) {
        let mut store = Store::load(paths, config)?;
        return match action {
            CalendarAction::ShowToday(cal) => {
                writeln!(out, "Calendar: {}", cal)?;
                show_day(&store, out, Local::now().date_naive(), Some(&cal))
            }
            CalendarAction::ShowWeek(cal) => {
                writeln!(out, "Calendar: {}", cal)?;
                show_week(&store, out, Some(&cal))
            }
            CalendarAction::AddEvent { calendar_id, text } => {
                add_natural(&mut store, out, Some(&calendar_id), &text)
            }
        };
    }

    let cli = Cli::parse_from(&args);
    if cli.reload {
        return sync_command(&paths, out);
    }
    if cli.today || cli.week {
        let store = Store::load(paths, config)?;
        return if cli.today {
            show_day(&store, out, Local::now().date_naive(), None)
        } else {
            show_week(&store, out, None)
        };
    }

    let Some(command) = cli.command else {
        let mut store = Store::load(paths, config)?;
        if !cli.natural_input.is_empty() {
            return add_natural(&mut store, out, None, &cli.natural_input.join(" "));
        }
        return crate::tui::run(store);
    };

    let mut store = Store::load(paths.clone(), config)?;
    let fallback = |word: &str, head: &[&str], extra: &[String]| -> Option<String> {
        (!extra.is_empty()).then(|| {
            [
                &[word],
                head,
                &extra.iter().map(String::as_str).collect::<Vec<_>>()[..],
            ]
            .concat()
            .join(" ")
        })
    };
    match command {
        Command::Add {
            title,
            date,
            time,
            duration,
            all_day,
            calendar,
            location,
            description,
        } => {
            let title = title.join(" ");
            if date.is_none()
                && time.is_none()
                && duration.is_none()
                && !all_day
                && location.is_none()
                && description.is_none()
            {
                return add_natural(&mut store, out, calendar.as_deref(), &title);
            }
            add_flags(
                &mut store,
                out,
                AddArgs {
                    title: &title,
                    date: date.as_deref(),
                    time: time.as_deref(),
                    duration: duration.as_deref(),
                    all_day,
                    calendar: calendar.as_deref(),
                    location,
                    description,
                },
            )
        }
        Command::List {
            date,
            from,
            to,
            extra,
        } => {
            if let Some(text) = fallback("list", &[], &extra) {
                return add_natural(&mut store, out, None, &text);
            }
            let today = Local::now().date_naive();
            let parse = |s: Option<String>| s.map(|s| parser::parse_date(&s, today)).transpose();
            let date = parse(date)?;
            let start = date.or(parse(from)?).unwrap_or(today);
            let end = date.or(parse(to)?).unwrap_or(start);
            if end < start {
                bail!("--to is before --from");
            }
            for day in start.iter_days().take_while(|d| *d <= end) {
                stdout::print_day(out, day, &store.index().occurrences_on(day))?;
            }
            Ok(())
        }
        Command::Copy {
            uid,
            date,
            time,
            calendar,
            extra,
        } => {
            if let Some(text) = fallback("copy", &[&uid], &extra) {
                return add_natural(&mut store, out, None, &text);
            }
            let date = (!date.is_empty()).then(|| date.join(" "));
            copy(
                &mut store,
                out,
                &uid,
                date.as_deref(),
                time.as_deref(),
                calendar.as_deref(),
            )
        }
        Command::Delete {
            uid,
            calendar,
            extra,
        } => {
            if let Some(text) = fallback("delete", &[&uid], &extra) {
                return add_natural(&mut store, out, None, &text);
            }
            delete(&mut store, out, &uid, calendar.as_deref())
        }
        Command::Search { query } => {
            let q = query.join(" ");
            Ok(stdout::print_search(
                out,
                &q,
                &query::search(store.index(), &q, None),
            )?)
        }
        Command::Sync { extra } => {
            if let Some(text) = fallback("sync", &[], &extra) {
                return add_natural(&mut store, out, None, &text);
            }
            sync_command(&paths, out)
        }
        Command::Calendars => {
            let index = store.index();
            let counts = |id: &str| index.objects().filter(|o| o.calendar_id == id).count();
            Ok(stdout::print_calendars(
                out,
                &store.config.calendars,
                &store.config.default_calendar,
                counts,
            )?)
        }
        Command::Login {
            provider,
            client_id,
            client_secret,
        } => {
            let provider = match provider {
                Some(p) => p,
                None if client_id.is_some() || client_secret.is_some() => LoginProvider::Google {
                    client_id,
                    client_secret,
                },
                None => choose_provider(out, &mut std::io::stdin().lock())?,
            };
            login(&paths, &mut store.config, out, provider)
        }
        Command::Logout {
            provider,
            account,
            remove,
            yes,
        } => logout(&paths, out, provider, account.as_deref(), remove, yes),
    }
}

fn show_day(
    store: &Store,
    out: &mut impl Write,
    date: NaiveDate,
    calendar: Option<&str>,
) -> Result<()> {
    let occ: Vec<_> = store
        .index()
        .occurrences_on(date)
        .into_iter()
        .filter(|o| calendar.is_none_or(|c| o.event.calendar_id.eq_ignore_ascii_case(c)))
        .collect();
    Ok(stdout::print_day(out, date, &occ)?)
}

fn show_week(store: &Store, out: &mut impl Write, calendar: Option<&str>) -> Result<()> {
    let today = Local::now().date_naive();
    let monday = today - Duration::days(today.weekday().num_days_from_monday().into());
    let days: Vec<_> = (0..7)
        .map(|i| {
            let day = monday + Duration::days(i);
            let occ = store
                .index()
                .occurrences_on(day)
                .into_iter()
                .filter(|o| calendar.is_none_or(|c| o.event.calendar_id.eq_ignore_ascii_case(c)))
                .collect();
            (day, occ)
        })
        .collect();
    Ok(stdout::print_week(out, monday, &days)?)
}

/// Uploads a change to a remote calendar right away. Failures are not
/// fatal: the change stays local and goes out with the next sync.
fn push_note(store: &Store, calendar_id: &str) -> String {
    let Some(cal) = store.config.calendar(calendar_id) else {
        return String::new();
    };
    let provider = match cal.kind {
        CalendarKind::Local => return String::new(),
        CalendarKind::Google => "Google",
        CalendarKind::Caldav => "CalDAV",
    };
    match sync::push_calendar(&store.paths, calendar_id) {
        Ok(Some(o)) if o.errors.is_empty() => format!(" [✓ Synced to {}]", provider),
        Ok(Some(o)) => format!(" [! {} sync: {}]", provider, o.errors[0]),
        Ok(None) => String::new(),
        Err(e) => format!(" [offline: will sync later — {:#}]", e),
    }
}

fn describe(event: &Event) -> String {
    let time = if event.all_day {
        "all day".to_string()
    } else {
        crate::store::Occurrence {
            event,
            start: event.start,
            end: event.end,
        }
        .time_range()
    };
    format!(
        "\"{}\" on {} ({})",
        event.summary,
        event.start.format("%Y-%m-%d"),
        time
    )
}

fn add_natural(
    store: &mut Store,
    out: &mut impl Write,
    calendar: Option<&str>,
    text: &str,
) -> Result<()> {
    let parsed = parser::parse_natural_event(text, Local::now().date_naive())?;
    let calendar_id = store.config.resolve_calendar(calendar)?;
    let event = Event::new(&calendar_id, parsed.summary, parsed.start, parsed.end);
    finish_add(store, out, event)
}

fn finish_add(store: &mut Store, out: &mut impl Write, event: Event) -> Result<()> {
    let calendar_id = event.calendar_id.clone();
    let summary = describe(&event);
    let id = store.add(event)?;
    let note = push_note(store, &calendar_id);
    writeln!(
        out,
        "Added event: {} [Calendar: {}, UID: {}]{}",
        summary, calendar_id, id.uid, note
    )?;
    Ok(())
}

struct AddArgs<'a> {
    title: &'a str,
    date: Option<&'a str>,
    time: Option<&'a str>,
    duration: Option<&'a str>,
    all_day: bool,
    calendar: Option<&'a str>,
    location: Option<String>,
    description: Option<String>,
}

fn now_minute() -> NaiveTime {
    let now = Local::now().time();
    NaiveTime::from_hms_opt(now.hour(), now.minute(), 0).unwrap_or(now)
}

fn add_flags(store: &mut Store, out: &mut impl Write, args: AddArgs) -> Result<()> {
    let today = Local::now().date_naive();
    let date = args
        .date
        .map(|d| parser::parse_date(d, today))
        .transpose()?
        .unwrap_or(today);
    let duration = args
        .duration
        .map(parser::parse_duration)
        .transpose()?
        .unwrap_or(Duration::hours(1));
    if duration <= Duration::zero() && !args.all_day {
        bail!("Duration must be positive");
    }
    let (start, end) = if args.all_day {
        let start = date.and_time(NaiveTime::MIN);
        (start, start + Duration::days(1))
    } else {
        match args.time {
            Some(t) => match parser::parse_time_range(t) {
                Some((a, b)) => parser::combine(date, a, b),
                None => {
                    let start = date.and_time(parser::parse_time_lenient(t)?);
                    (start, start + duration)
                }
            },
            None => {
                let start = date.and_time(now_minute());
                (start, start + duration)
            }
        }
    };
    let mut event = Event::new(
        store.config.resolve_calendar(args.calendar)?,
        args.title.trim(),
        start,
        end,
    );
    event.all_day = args.all_day;
    event.location = args.location.filter(|s| !s.trim().is_empty());
    event.description = args.description.filter(|s| !s.trim().is_empty());
    finish_add(store, out, event)
}

fn copy(
    store: &mut Store,
    out: &mut impl Write,
    uid: &str,
    date: Option<&str>,
    time: Option<&str>,
    calendar: Option<&str>,
) -> Result<()> {
    let id = store.find_by_uid(uid, None)?;
    let source = store.get(&id).cloned().context("Event vanished")?;
    let today = Local::now().date_naive();
    let date = date
        .map(|d| parser::parse_date(d, today))
        .transpose()?
        .unwrap_or(source.start.date());
    let time = time
        .map(parser::parse_time_lenient)
        .transpose()?
        .unwrap_or(source.start.time());
    let mut copy = source.duplicate();
    copy.move_to(date.and_time(time));
    if let Some(c) = calendar {
        copy.calendar_id = store.config.resolve_calendar(Some(c))?;
    }
    let calendar_id = copy.calendar_id.clone();
    let summary = describe(&copy);
    let new_id = store.add(copy)?;
    let note = push_note(store, &calendar_id);
    writeln!(
        out,
        "Copied event: {} [Calendar: {}, UID: {}]{}",
        summary, calendar_id, new_id.uid, note
    )?;
    Ok(())
}

fn delete(
    store: &mut Store,
    out: &mut impl Write,
    uid: &str,
    calendar: Option<&str>,
) -> Result<()> {
    let calendar_id = calendar
        .map(|c| store.config.resolve_calendar(Some(c)))
        .transpose()?;
    let id = store.find_by_uid(uid, calendar_id.as_deref())?;
    match store.delete(&id)? {
        Some(ev) => {
            let note = push_note(store, &id.calendar_id);
            writeln!(
                out,
                "Deleted event: \"{}\" [Calendar: {}, UID: {}]{}",
                ev.summary, id.calendar_id, id.uid, note
            )?;
        }
        None => writeln!(out, "No event found with UID: {}", uid)?,
    }
    Ok(())
}

fn print_report(out: &mut impl Write, r: &CalendarReport) {
    let line = match &r.result {
        Ok(o) => format!("  [✓] {} ({}): {}", r.name, r.calendar_id, o.summary()),
        Err(e) => format!("  [✗] {} ({}): {}", r.name, r.calendar_id, e),
    };
    let _ = writeln!(out, "{}", line);
    if let Ok(o) = &r.result {
        for e in o.errors.iter().take(3) {
            let _ = writeln!(out, "      ! {}", e);
        }
    }
    let _ = out.flush();
}

fn sync_command(paths: &Paths, out: &mut impl Write) -> Result<()> {
    writeln!(out, "Synchronizing remote calendars...")?;
    out.flush()?;
    let reports = sync::sync_all(paths, |r| print_report(&mut std::io::stdout(), r))?;
    if reports.is_empty() {
        writeln!(
            out,
            "No remote calendars configured. Connect one with 'rescal login'."
        )?;
        return Ok(());
    }
    let failed = reports.iter().filter(|r| r.result.is_err()).count();
    let changes: usize = reports
        .iter()
        .filter_map(|r| r.result.as_ref().ok())
        .map(|o| o.changes())
        .sum();
    writeln!(
        out,
        "Synchronization complete: {} change(s) across {} calendar(s).",
        changes,
        reports.len()
    )?;
    if failed > 0 {
        bail!("{} calendar(s) failed to sync", failed);
    }
    Ok(())
}

fn choose_provider(out: &mut impl Write, input: &mut impl BufRead) -> Result<LoginProvider> {
    writeln!(out, "Which calendar account do you want to connect?")?;
    writeln!(out, "  [1] Google Calendar")?;
    writeln!(
        out,
        "  [2] CalDAV server (Nextcloud, Radicale, Baikal, SOGo, iCloud, ...)"
    )?;
    write!(out, "Choice [1/2]: ")?;
    out.flush()?;
    let mut line = String::new();
    input.read_line(&mut line)?;
    match line.trim() {
        "1" | "g" | "google" => Ok(LoginProvider::Google {
            client_id: None,
            client_secret: None,
        }),
        "2" | "c" | "caldav" => {
            write!(out, "CalDAV server or calendar URL: ")?;
            out.flush()?;
            let mut url = String::new();
            input.read_line(&mut url)?;
            Ok(LoginProvider::Caldav {
                url: url.trim().to_string(),
                user: None,
                name: None,
                password_stdin: false,
            })
        }
        other => bail!("Unknown choice '{}'", other),
    }
}

fn login(
    paths: &Paths,
    config: &mut Config,
    out: &mut impl Write,
    provider: LoginProvider,
) -> Result<()> {
    match provider {
        LoginProvider::Google {
            client_id,
            client_secret,
        } => {
            writeln!(out, "── rescal · Google Calendar login ──")?;
            out.flush()?;
            oauth::login(
                paths,
                config,
                client_id.as_deref(),
                client_secret.as_deref(),
            )?;
        }
        LoginProvider::Caldav {
            url,
            user,
            name,
            password_stdin,
        } => {
            writeln!(out, "── rescal · CalDAV login ──")?;
            out.flush()?;
            caldav::login(
                paths,
                config,
                &caldav::LoginOptions {
                    url,
                    username: user,
                    account: name,
                    password_stdin,
                },
            )?;
        }
    }
    writeln!(out)?;
    if let Err(e) = sync_command(paths, out) {
        writeln!(
            out,
            "[!] Initial sync incomplete: {:#}. Run 'rescal sync' to retry.",
            e
        )?;
    }
    Ok(())
}

fn confirm(out: &mut impl Write, prompt: &str) -> Result<bool> {
    write!(out, "{}", prompt)?;
    out.flush()?;
    let mut answer = String::new();
    std::io::stdin().lock().read_line(&mut answer)?;
    Ok(matches!(
        answer.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}

fn logout(
    paths: &Paths,
    out: &mut impl Write,
    provider: Option<ProviderArg>,
    account: Option<&str>,
    remove: bool,
    yes: bool,
) -> Result<()> {
    if account.is_some() && provider != Some(ProviderArg::Caldav) {
        bail!("An account id can only be given with 'rescal logout caldav <ACCOUNT>'");
    }
    if remove {
        let files = Store::all_event_files(paths)?;
        if files.is_empty() {
            writeln!(out, "No events to remove.")?;
        } else {
            let prompt = format!(
                "This will permanently delete {} event file(s) across all calendars.\n\
                 (Nothing is deleted on Google Calendar or any CalDAV server — only the local copies.)\n\
                 Continue? [y/N] ",
                files.len()
            );
            if !yes && !confirm(out, &prompt)? {
                writeln!(out, "Aborted — no credentials or events were removed.")?;
                return Ok(());
            }
            let removed = Store::remove_all_local(paths)?;
            writeln!(out, "[✓] Removed {} event file(s).", removed)?;
        }
    }

    let mut any = false;
    if provider.is_none_or(|p| p == ProviderArg::Google) {
        if secrets::clear_google(paths)? {
            any = true;
            writeln!(
                out,
                "[✓] Logged out of Google Calendar. Stored credentials removed."
            )?;
        } else if provider.is_some() {
            writeln!(
                out,
                "Not logged in to Google Calendar — no stored credentials to remove."
            )?;
        }
    }
    if provider.is_none_or(|p| p == ProviderArg::Caldav) {
        let removed = secrets::clear_caldav(paths, account)?;
        for id in &removed {
            any = true;
            writeln!(
                out,
                "[✓] Removed the stored password of CalDAV account '{}'.",
                id
            )?;
        }
        if removed.is_empty() && provider.is_some() {
            writeln!(
                out,
                "Not logged in to {} — no stored password to remove.",
                account.map_or("any CalDAV account".to_string(), |a| format!(
                    "CalDAV account '{}'",
                    a
                ))
            )?;
        }
    }
    if any {
        writeln!(
            out,
            "    Local events and config.toml are untouched. Run 'rescal login' to reconnect."
        )?;
    } else if provider.is_none() {
        writeln!(out, "Not logged in — no stored credentials to remove.")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{CalendarConfig, CalendarKind};

    fn config() -> Config {
        let mut c = Config::default();
        for (id, name) in [("work", "work"), ("sport", "Sport")] {
            c.calendars.push(CalendarConfig {
                id: id.into(),
                name: name.into(),
                color: "white".into(),
                kind: CalendarKind::Google,
                url: Some(format!("{}@example.com", id)),
                account: None,
                read_only: false,
            });
        }
        c
    }

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn calendar_shortcuts() {
        let c = config();
        assert_eq!(
            check_calendar_shortcut(&args(&["c", "-work", "gym", "workout"]), &c),
            Some(CalendarAction::AddEvent {
                calendar_id: "work".into(),
                text: "gym workout".into()
            })
        );
        assert_eq!(
            check_calendar_shortcut(
                &args(&["c", "add", "-sport", "soccer", "tomorrow", "at", "6pm"]),
                &c
            ),
            Some(CalendarAction::AddEvent {
                calendar_id: "sport".into(),
                text: "soccer tomorrow at 6pm".into()
            })
        );
        assert_eq!(
            check_calendar_shortcut(&args(&["c", "-work"]), &c),
            Some(CalendarAction::ShowToday("work".into()))
        );
        assert_eq!(
            check_calendar_shortcut(&args(&["c", "-work", "-w"]), &c),
            Some(CalendarAction::ShowWeek("work".into()))
        );
        assert_eq!(
            check_calendar_shortcut(&args(&["c", "--work", "-t"]), &c),
            Some(CalendarAction::ShowToday("work".into()))
        );
    }

    #[test]
    fn reserved_flags_and_unknown_calendars_pass_through() {
        let c = config();
        for a in [
            &["c", "-t"][..],
            &["c", "-w"],
            &["c", "--help"],
            &["c"],
            &["c", "Dinner tomorrow"],
            &["c", "-nope", "x"],
        ] {
            assert_eq!(check_calendar_shortcut(&args(a), &c), None, "{:?}", a);
        }
        assert!(is_reserved_flag("reload"));
        assert!(!is_reserved_flag("work"));
    }

    #[test]
    fn provider_choice() {
        let mut out = Vec::new();
        assert!(matches!(
            choose_provider(&mut out, &mut std::io::Cursor::new("1\n")).unwrap(),
            LoginProvider::Google { .. }
        ));
        match choose_provider(&mut out, &mut std::io::Cursor::new("2\ndav.example.com\n")).unwrap()
        {
            LoginProvider::Caldav { url, .. } => assert_eq!(url, "dav.example.com"),
            other => panic!("unexpected {:?}", other),
        }
        assert!(choose_provider(&mut out, &mut std::io::Cursor::new("9\n")).is_err());
    }

    #[test]
    fn cli_definition_is_valid() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }
}

use anyhow::Result;
use calres::cli::{self, CliRunner};
use calres::config::Config;
use calres::store::Store;
use calres::sync::SyncEngine;
use calres::tui::app::App;
use calres::tui::TuiApp;
use chrono::NaiveDate;
use clap::{Parser, Subcommand};

#[derive(Parser, Debug)]
#[command(name = "calres", author, version, about = "Ultra-fast terminal calendar (CLI + TUI)")]
struct Cli {
    /// Show today's schedule and exit immediately
    #[arg(short = 't', long = "today")]
    today: bool,

    /// Show this week's schedule and exit immediately
    #[arg(short = 'w', long = "week")]
    week: bool,

    /// Subcommand or natural language event string
    #[command(subcommand)]
    command: Option<Commands>,

    /// Quick natural language input if no subcommand was matched
    #[arg(trailing_var_arg = true)]
    natural_input: Vec<String>,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Add an event with explicit flags
    Add {
        /// Event title
        title: String,

        /// Event date (YYYY-MM-DD, default: today)
        #[arg(short = 'd', long = "date")]
        date: Option<NaiveDate>,

        /// Start time (HH:MM or 8pm)
        #[arg(short = 't', long = "time")]
        time: Option<String>,

        /// Duration (e.g., 30m, 1h, 1h30m)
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
    },

    /// Delete an event by UID
    Delete {
        /// UID of the event to delete
        uid: String,

        /// Calendar ID (optional, defaults to event's calendar or default)
        #[arg(short = 'c', long = "calendar")]
        calendar: Option<String>,
    },

    /// Search events by title, description, or location
    Search {
        /// Search query term
        query: String,
    },

    /// Trigger remote calendar synchronization
    Sync,

    /// Log in to a calendar service (e.g. Google Calendar) to set up synchronization
    Login {
        /// Optional Google OAuth Client ID
        #[arg(long = "client-id")]
        client_id: Option<String>,
    },
}

fn ensure_initial_sync(store: &mut Store) -> Result<()> {
    if let Ok(cal_dir) = Config::calendars_dir() {
        let google_dir = cal_dir.join("google");
        let has_tokens = cal_dir
            .parent()
            .map(|p| p.join("google_tokens.json").exists())
            .unwrap_or(false);
        let is_google_empty = !google_dir.exists()
            || std::fs::read_dir(&google_dir)
                .map(|mut it| it.next().is_none())
                .unwrap_or(true);

        if has_tokens && is_google_empty {
            eprintln!("Performing initial Google Calendar synchronization...");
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
    if let Some(action) = calres::cli::check_calendar_shortcut(&raw_args, &config) {
        let mut store = Store::load(config)?;
        ensure_initial_sync(&mut store)?;
        match action {
            calres::cli::CalendarAction::ShowToday(cal_id) => {
                return CliRunner::show_today_for_calendar(&store, &cal_id);
            }
            calres::cli::CalendarAction::ShowWeek(cal_id) => {
                return CliRunner::show_week_for_calendar(&store, &cal_id);
            }
            calres::cli::CalendarAction::AddEvent { calendar_id, text } => {
                return CliRunner::add_from_natural_with_calendar(&mut store, Some(&calendar_id), &text);
            }
        }
    }

    let cli = Cli::parse();
    let mut store = Store::load(config)?;

    if !matches!(cli.command, Some(Commands::Login { .. })) {
        ensure_initial_sync(&mut store)?;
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
            Commands::Login { client_id } => {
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
                return CliRunner::add_from_flags(
                    &mut store,
                    cli::AddEventArgs {
                        title: &title,
                        date,
                        time: time.as_deref(),
                        duration: duration.as_deref(),
                        calendar: calendar.as_deref(),
                        location: location.as_deref(),
                        description: description.as_deref(),
                    },
                );
            }
            Commands::List { date, from, to } => {
                let from_date = date.or(from);
                let to_date = date.or(to);
                return CliRunner::show_list(&store, from_date, to_date);
            }
            Commands::Delete { uid, calendar } => {
                return CliRunner::delete_by_uid(&mut store, &uid, calendar.as_deref());
            }
            Commands::Search { query } => {
                return CliRunner::search(&store, &query);
            }
            Commands::Sync => {
                println!("Synchronizing remote calendars...");
                SyncEngine::sync_all(&mut store.config)?;
                println!("Synchronization complete.");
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

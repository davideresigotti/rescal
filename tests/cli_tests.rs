use rescal::cli::parser::{parse_duration, parse_natural_event, parse_time};
use chrono::{Datelike, Duration, NaiveDate, NaiveTime};

#[test]
fn test_parse_duration() {
    assert_eq!(parse_duration("15m").unwrap(), Duration::minutes(15));
    assert_eq!(parse_duration("30m").unwrap(), Duration::minutes(30));
    assert_eq!(parse_duration("1h").unwrap(), Duration::hours(1));
    assert_eq!(parse_duration("2h").unwrap(), Duration::hours(2));
    assert_eq!(parse_duration("1h30m").unwrap(), Duration::minutes(90));
}

#[test]
fn test_parse_time() {
    assert_eq!(parse_time("10:00").unwrap(), NaiveTime::from_hms_opt(10, 0, 0).unwrap());
    assert_eq!(parse_time("14:30").unwrap(), NaiveTime::from_hms_opt(14, 30, 0).unwrap());
    assert_eq!(parse_time("8pm").unwrap(), NaiveTime::from_hms_opt(20, 0, 0).unwrap());
    assert_eq!(parse_time("10am").unwrap(), NaiveTime::from_hms_opt(10, 0, 0).unwrap());
    assert_eq!(parse_time("12pm").unwrap(), NaiveTime::from_hms_opt(12, 0, 0).unwrap());
    assert_eq!(parse_time("12am").unwrap(), NaiveTime::from_hms_opt(0, 0, 0).unwrap());
}

#[test]
fn test_parse_natural_event_tomorrow() {
    let base_date = NaiveDate::from_ymd_opt(2026, 9, 6).unwrap();
    let res = parse_natural_event("Team Standup tomorrow at 10am", base_date).unwrap();

    assert_eq!(res.summary, "Team Standup");
    assert_eq!(res.start.date(), NaiveDate::from_ymd_opt(2026, 9, 7).unwrap());
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(10, 0, 0).unwrap());
    assert_eq!(res.end.time(), NaiveTime::from_hms_opt(11, 0, 0).unwrap());
}

#[test]
fn test_parse_natural_event_with_duration() {
    let base_date = NaiveDate::from_ymd_opt(2026, 9, 6).unwrap();
    let res = parse_natural_event("Dinner with friends at 20:00 for 2h", base_date).unwrap();

    assert_eq!(res.summary, "Dinner with friends");
    assert_eq!(res.start.date(), base_date);
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(20, 0, 0).unwrap());
    assert_eq!(res.end.time(), NaiveTime::from_hms_opt(22, 0, 0).unwrap());
}

#[test]
fn test_parse_natural_event_weekday() {
    let base_date = NaiveDate::from_ymd_opt(2026, 9, 6).unwrap(); // Sunday
    let res = parse_natural_event("Doctor's appointment Friday at 15:30", base_date).unwrap();

    assert_eq!(res.summary, "Doctor's appointment");
    assert_eq!(res.start.date().weekday(), chrono::Weekday::Fri);
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(15, 30, 0).unwrap());
}

#[test]
fn test_calendar_shortcut_add_event() {
    use rescal::cli::{check_calendar_shortcut, CalendarAction};
    use rescal::config::{CalendarConfig, CalendarType, Config};

    let config = Config {
        default_calendar: "default".to_string(),
        time_format_24h: true,
        week_start_monday: true,
        timeline_start_hour: 8,
        timeline_end_hour: 22,
        calendars: vec![
            CalendarConfig {
                id: "default".to_string(),
                name: "Personal".to_string(),
                color: "blue".to_string(),
                calendar_type: CalendarType::Local,
                url: None,
                user: None,
                auth_service: None,
                client_id: None,
                read_only: false,
            },
            CalendarConfig {
                id: "work".to_string(),
                name: "work".to_string(),
                color: "white".to_string(),
                calendar_type: CalendarType::Google,
                url: Some("work@example.com".to_string()),
                user: None,
                auth_service: None,
                client_id: None,
                read_only: false,
            },
            CalendarConfig {
                id: "sport".to_string(),
                name: "Sport".to_string(),
                color: "magenta".to_string(),
                calendar_type: CalendarType::Google,
                url: None,
                user: None,
                auth_service: None,
                client_id: None,
                read_only: false,
            },
        ],
        custom_data_dir: None,
    };

    // c -work gym workout
    let args = vec!["c".into(), "-work".into(), "gym".into(), "workout".into()];
    let res = check_calendar_shortcut(&args, &config);
    assert_eq!(
        res,
        Some(CalendarAction::AddEvent {
            calendar_id: "work".to_string(),
            text: "gym workout".to_string(),
        })
    );

    // c -sport soccer practice tomorrow at 6pm
    let args = vec![
        "c".into(),
        "-sport".into(),
        "soccer".into(),
        "practice".into(),
        "tomorrow".into(),
        "at".into(),
        "6pm".into(),
    ];
    let res = check_calendar_shortcut(&args, &config);
    assert_eq!(
        res,
        Some(CalendarAction::AddEvent {
            calendar_id: "sport".to_string(),
            text: "soccer practice tomorrow at 6pm".to_string(),
        })
    );

    // c add -work gym workout
    let args = vec!["c".into(), "add".into(), "-work".into(), "gym".into(), "workout".into()];
    let res = check_calendar_shortcut(&args, &config);
    assert_eq!(
        res,
        Some(CalendarAction::AddEvent {
            calendar_id: "work".to_string(),
            text: "gym workout".to_string(),
        })
    );
}

#[test]
fn test_calendar_shortcut_views() {
    use rescal::cli::{check_calendar_shortcut, CalendarAction};
    use rescal::config::{CalendarConfig, CalendarType, Config};

    let config = Config {
        default_calendar: "default".to_string(),
        time_format_24h: true,
        week_start_monday: true,
        timeline_start_hour: 8,
        timeline_end_hour: 22,
        calendars: vec![CalendarConfig {
            id: "work".to_string(),
            name: "work".to_string(),
            color: "white".to_string(),
            calendar_type: CalendarType::Google,
            url: Some("work@example.com".to_string()),
            user: None,
            auth_service: None,
            client_id: None,
            read_only: false,
        }],
        custom_data_dir: None,
    };

    // c -work
    let args = vec!["c".into(), "-work".into()];
    let res = check_calendar_shortcut(&args, &config);
    assert_eq!(res, Some(CalendarAction::ShowToday("work".to_string())));

    // c -work -w
    let args = vec!["c".into(), "-work".into(), "-w".into()];
    let res = check_calendar_shortcut(&args, &config);
    assert_eq!(res, Some(CalendarAction::ShowWeek("work".to_string())));
}

#[test]
fn test_calendar_shortcut_reserved_flags_not_intercepted() {
    use rescal::cli::check_calendar_shortcut;
    use rescal::config::Config;

    let config = Config::default();

    // c -t
    let args = vec!["c".into(), "-t".into()];
    assert_eq!(check_calendar_shortcut(&args, &config), None);

    // c -w
    let args = vec!["c".into(), "-w".into()];
    assert_eq!(check_calendar_shortcut(&args, &config), None);

    // c --help
    let args = vec!["c".into(), "--help".into()];
    assert_eq!(check_calendar_shortcut(&args, &config), None);

    // c (no args)
    let args = vec!["c".into()];
    assert_eq!(check_calendar_shortcut(&args, &config), None);

    // c "Dinner tomorrow"
    let args = vec!["c".into(), "Dinner tomorrow".into()];
    assert_eq!(check_calendar_shortcut(&args, &config), None);
}

#[test]
fn test_parse_time_lenient() {
    use rescal::cli::parser::parse_time_lenient;

    assert_eq!(
        parse_time_lenient("14").unwrap(),
        NaiveTime::from_hms_opt(14, 0, 0).unwrap()
    );
    assert_eq!(
        parse_time_lenient("9").unwrap(),
        NaiveTime::from_hms_opt(9, 0, 0).unwrap()
    );
    assert_eq!(
        parse_time_lenient("1430").unwrap(),
        NaiveTime::from_hms_opt(14, 30, 0).unwrap()
    );
    assert_eq!(
        parse_time_lenient("930").unwrap(),
        NaiveTime::from_hms_opt(9, 30, 0).unwrap()
    );
    assert_eq!(
        parse_time_lenient("9:30").unwrap(),
        NaiveTime::from_hms_opt(9, 30, 0).unwrap()
    );
    assert_eq!(
        parse_time_lenient("14:00").unwrap(),
        NaiveTime::from_hms_opt(14, 0, 0).unwrap()
    );
    assert_eq!(
        parse_time_lenient("17").unwrap(),
        NaiveTime::from_hms_opt(17, 0, 0).unwrap()
    );
    assert_eq!(
        parse_time_lenient("17pm").unwrap(),
        NaiveTime::from_hms_opt(17, 0, 0).unwrap()
    );
    assert_eq!(
        parse_time_lenient("5pm").unwrap(),
        NaiveTime::from_hms_opt(17, 0, 0).unwrap()
    );
    assert_eq!(
        parse_time_lenient("17:30").unwrap(),
        NaiveTime::from_hms_opt(17, 30, 0).unwrap()
    );
    assert_eq!(
        parse_time_lenient("1730").unwrap(),
        NaiveTime::from_hms_opt(17, 30, 0).unwrap()
    );
}

#[test]
fn test_parse_natural_event_various_time_formats() {
    let base_date = NaiveDate::from_ymd_opt(2026, 9, 7).unwrap();

    // c "test 2" today at 17
    let res = parse_natural_event("test 2 today at 17", base_date).unwrap();
    assert_eq!(res.summary, "test 2");
    assert_eq!(res.start.date(), base_date);
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(17, 0, 0).unwrap());
    assert_eq!(res.end.time(), NaiveTime::from_hms_opt(18, 0, 0).unwrap());

    // c "test 2" today at 1730
    let res = parse_natural_event("test 2 today at 1730", base_date).unwrap();
    assert_eq!(res.summary, "test 2");
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(17, 30, 0).unwrap());

    // c "test 2" today at 17pm
    let res = parse_natural_event("test 2 today at 17pm", base_date).unwrap();
    assert_eq!(res.summary, "test 2");
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(17, 0, 0).unwrap());

    // c "test 2" today at 5pm
    let res = parse_natural_event("test 2 today at 5pm", base_date).unwrap();
    assert_eq!(res.summary, "test 2");
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(17, 0, 0).unwrap());

    // c "test 2" today at 17:30
    let res = parse_natural_event("test 2 today at 17:30", base_date).unwrap();
    assert_eq!(res.summary, "test 2");
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(17, 30, 0).unwrap());

    // c "test 2" today 17 (without 'at')
    let res = parse_natural_event("test 2 today 17", base_date).unwrap();
    assert_eq!(res.summary, "test 2");
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(17, 0, 0).unwrap());

    // c "test 2" today 1730 (without 'at')
    let res = parse_natural_event("test 2 today 1730", base_date).unwrap();
    assert_eq!(res.summary, "test 2");
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(17, 30, 0).unwrap());

    // With explicit surrounding quotes: "\"test 2\" today at 17"
    let res = parse_natural_event("\"test 2\" today at 17", base_date).unwrap();
    assert_eq!(res.summary, "test 2");
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(17, 0, 0).unwrap());
}

#[test]
fn test_parse_natural_event_relative_weekdays() {
    // 2026-09-07 is Monday
    let base_date = NaiveDate::from_ymd_opt(2026, 9, 7).unwrap();
    assert_eq!(base_date.weekday(), chrono::Weekday::Mon);

    // "Gym last sat at 17" -> Saturday 2026-09-05 at 17:00
    let res = parse_natural_event("Gym last sat at 17", base_date).unwrap();
    assert_eq!(res.summary, "Gym");
    assert_eq!(res.start.date(), NaiveDate::from_ymd_opt(2026, 9, 5).unwrap());
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(17, 0, 0).unwrap());

    // "Gym last saturday at 17" -> Saturday 2026-09-05 at 17:00
    let res = parse_natural_event("Gym last saturday at 17", base_date).unwrap();
    assert_eq!(res.summary, "Gym");
    assert_eq!(res.start.date(), NaiveDate::from_ymd_opt(2026, 9, 5).unwrap());
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(17, 0, 0).unwrap());

    // "Sprint planning next mon at 10" -> Monday 2026-09-14 at 10:00
    let res = parse_natural_event("Sprint planning next mon at 10", base_date).unwrap();
    assert_eq!(res.summary, "Sprint planning");
    assert_eq!(res.start.date(), NaiveDate::from_ymd_opt(2026, 9, 14).unwrap());
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(10, 0, 0).unwrap());

    // "Sprint planning next monday at 10" -> Monday 2026-09-14 at 10:00
    let res = parse_natural_event("Sprint planning next monday at 10", base_date).unwrap();
    assert_eq!(res.summary, "Sprint planning");
    assert_eq!(res.start.date(), NaiveDate::from_ymd_opt(2026, 9, 14).unwrap());
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(10, 0, 0).unwrap());

    // "Lunch on next mon 12:30" -> Monday 2026-09-14 at 12:30
    let res = parse_natural_event("Lunch on next mon 12:30", base_date).unwrap();
    assert_eq!(res.summary, "Lunch");
    assert_eq!(res.start.date(), NaiveDate::from_ymd_opt(2026, 9, 14).unwrap());
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(12, 30, 0).unwrap());

    // "Soccer on last sat 1530" -> Saturday 2026-09-05 at 15:30
    let res = parse_natural_event("Soccer on last sat 1530", base_date).unwrap();
    assert_eq!(res.summary, "Soccer");
    assert_eq!(res.start.date(), NaiveDate::from_ymd_opt(2026, 9, 5).unwrap());
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(15, 30, 0).unwrap());

    // "Review next tue at 14:00" -> Tuesday 2026-09-08 at 14:00
    let res = parse_natural_event("Review next tue at 14:00", base_date).unwrap();
    assert_eq!(res.summary, "Review");
    assert_eq!(res.start.date(), NaiveDate::from_ymd_opt(2026, 9, 8).unwrap());
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(14, 0, 0).unwrap());
}

#[test]
fn test_help_flag_includes_commands_and_examples() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_rescal"))
        .arg("-h")
        .output()
        .expect("Failed to execute rescal -h");

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);

    // Assert commands are listed
    assert!(stdout.contains("add"));
    assert!(stdout.contains("list"));
    assert!(stdout.contains("delete"));
    assert!(stdout.contains("search"));
    assert!(stdout.contains("sync"));
    assert!(stdout.contains("login"));

    // Assert examples section is included
    assert!(stdout.contains("EXAMPLES:"));
    assert!(stdout.contains("Interactive TUI Mode"));
    assert!(stdout.contains("Fast Schedule Inspection"));
    assert!(stdout.contains("Natural Language Event Creation"));
    assert!(stdout.contains("SUPPORTED TIME FORMATS:"));
    assert!(stdout.contains("TUI KEYBINDINGS SUMMARY:"));

    // Test --help as well
    let output_long = std::process::Command::new(env!("CARGO_BIN_EXE_rescal"))
        .arg("--help")
        .output()
        .expect("Failed to execute rescal --help");

    assert!(output_long.status.success());
    let stdout_long = String::from_utf8_lossy(&output_long.stdout);
    assert!(stdout_long.contains("EXAMPLES:"));
    assert!(stdout_long.contains("SUPPORTED TIME FORMATS:"));
}

#[test]
fn test_unquoted_natural_event_parsing() {
    let base_date = NaiveDate::from_ymd_opt(2026, 9, 7).unwrap();

    // No quotes: test 2 today at 17
    let res = parse_natural_event("test 2 today at 17", base_date).unwrap();
    assert_eq!(res.summary, "test 2");
    assert_eq!(res.start.date(), base_date);
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(17, 0, 0).unwrap());

    // No quotes: dinner with friends tomorrow at 8pm
    let res = parse_natural_event("dinner with friends tomorrow at 8pm", base_date).unwrap();
    assert_eq!(res.summary, "dinner with friends");
    assert_eq!(res.start.date(), base_date + Duration::days(1));
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(20, 0, 0).unwrap());

    // No quotes: sprint planning next monday at 10
    let res = parse_natural_event("sprint planning next monday at 10", base_date).unwrap();
    assert_eq!(res.summary, "sprint planning");
    assert_eq!(res.start.date(), base_date + Duration::days(7));
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(10, 0, 0).unwrap());

    // No quotes: gym workout last sat at 17
    let res = parse_natural_event("gym workout last sat at 17", base_date).unwrap();
    assert_eq!(res.summary, "gym workout");
    assert_eq!(res.start.date(), NaiveDate::from_ymd_opt(2026, 9, 5).unwrap());
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(17, 0, 0).unwrap());
}

#[test]
fn test_time_range_and_midnight_crossing() {
    // Base date is Monday, 2026-09-07
    let base_date = NaiveDate::from_ymd_opt(2026, 9, 7).unwrap();

    // Prompt: "Hangout with Alex last sat 2030-0120"
    let res = parse_natural_event("Hangout with Alex last sat 2030-0120", base_date).unwrap();
    assert_eq!(res.summary, "Hangout with Alex");
    assert_eq!(res.start.date(), NaiveDate::from_ymd_opt(2026, 9, 5).unwrap()); // Saturday
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(20, 30, 0).unwrap());
    assert_eq!(res.end.date(), NaiveDate::from_ymd_opt(2026, 9, 6).unwrap());   // Sunday (crosses midnight)
    assert_eq!(res.end.time(), NaiveTime::from_hms_opt(1, 20, 0).unwrap());

    // Colon format: "Hangout with Alex last saturday 20:30-01:20"
    let res = parse_natural_event("Hangout with Alex last saturday 20:30-01:20", base_date).unwrap();
    assert_eq!(res.summary, "Hangout with Alex");
    assert_eq!(res.start.date(), NaiveDate::from_ymd_opt(2026, 9, 5).unwrap());
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(20, 30, 0).unwrap());
    assert_eq!(res.end.date(), NaiveDate::from_ymd_opt(2026, 9, 6).unwrap());
    assert_eq!(res.end.time(), NaiveTime::from_hms_opt(1, 20, 0).unwrap());

    // From ... to ... format: "Hangout with Alex last sat from 2030 to 0120"
    let res = parse_natural_event("Hangout with Alex last sat from 2030 to 0120", base_date).unwrap();
    assert_eq!(res.summary, "Hangout with Alex");
    assert_eq!(res.start.date(), NaiveDate::from_ymd_opt(2026, 9, 5).unwrap());
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(20, 30, 0).unwrap());
    assert_eq!(res.end.date(), NaiveDate::from_ymd_opt(2026, 9, 6).unwrap());
    assert_eq!(res.end.time(), NaiveTime::from_hms_opt(1, 20, 0).unwrap());

    // Same-day time range: "team workshop tomorrow 1400-1630"
    let res = parse_natural_event("team workshop tomorrow 1400-1630", base_date).unwrap();
    assert_eq!(res.summary, "team workshop");
    assert_eq!(res.start.date(), NaiveDate::from_ymd_opt(2026, 9, 8).unwrap());
    assert_eq!(res.start.time(), NaiveTime::from_hms_opt(14, 0, 0).unwrap());
    assert_eq!(res.end.date(), NaiveDate::from_ymd_opt(2026, 9, 8).unwrap());
    assert_eq!(res.end.time(), NaiveTime::from_hms_opt(16, 30, 0).unwrap());
}

#[test]
fn test_cli_copy_by_uid() {
    use rescal::cli::CliRunner;
    use rescal::config::{CalendarConfig, CalendarType, Config};
    use rescal::store::ics::Event;
    use rescal::store::Store;
    use chrono::{NaiveDate, NaiveDateTime, NaiveTime};

    let tmp_dir = std::env::temp_dir().join(format!("rescal_test_{}", uuid::Uuid::new_v4()));
    let _ = std::fs::create_dir_all(&tmp_dir);

    let config = Config {
        default_calendar: "default".to_string(),
        time_format_24h: true,
        week_start_monday: true,
        timeline_start_hour: 8,
        timeline_end_hour: 22,
        calendars: vec![
            CalendarConfig {
                id: "default".to_string(),
                name: "Personal".to_string(),
                color: "blue".to_string(),
                calendar_type: CalendarType::Local,
                url: None,
                user: None,
                auth_service: None,
                client_id: None,
                read_only: false,
            },
            CalendarConfig {
                id: "work".to_string(),
                name: "Work".to_string(),
                color: "white".to_string(),
                calendar_type: CalendarType::Local,
                url: None,
                user: None,
                auth_service: None,
                client_id: None,
                read_only: false,
            },
        ],
        custom_data_dir: Some(tmp_dir.clone()),
    };

    let mut store = Store::from_parts(rescal::store::EventIndex::new(), config);

    let d1 = NaiveDate::from_ymd_opt(2026, 9, 8).unwrap();
    let t1 = NaiveTime::from_hms_opt(10, 0, 0).unwrap();
    let t2 = NaiveTime::from_hms_opt(10, 30, 0).unwrap();
    let orig = Event {
        uid: "standup-1".to_string(),
        calendar_id: "default".to_string(),
        summary: "Standup".to_string(),
        description: None,
        location: Some("Online".to_string()),
        start: NaiveDateTime::new(d1, t1),
        end: NaiveDateTime::new(d1, t2),
        all_day: false,
        rrule: None,
        last_modified: None,
        created: None,
    };
    store.add_event(orig).unwrap();

    // Copy to tomorrow at 11:00 in "work" calendar
    CliRunner::copy_by_uid(
        &mut store,
        "standup-1",
        Some("2026-09-09".to_string()),
        Some("11:00".to_string()),
        Some("work"),
    )
    .unwrap();

    let d2 = NaiveDate::from_ymd_opt(2026, 9, 9).unwrap();
    let copied_events = store.index.events_for_date(d2);
    assert_eq!(copied_events.len(), 1);
    let copied = copied_events[0];
    assert_eq!(copied.summary, "Standup");
    assert_eq!(copied.calendar_id, "work");
    assert_eq!(copied.location, Some("Online".to_string()));
    assert_eq!(copied.start.time(), NaiveTime::from_hms_opt(11, 0, 0).unwrap());
    assert_eq!(copied.end.time(), NaiveTime::from_hms_opt(11, 30, 0).unwrap());
    assert_ne!(copied.uid, "standup-1");

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_reload_flag_and_reserved_word() {
    use rescal::cli::is_reserved_flag;
    assert!(is_reserved_flag("r"));
    assert!(is_reserved_flag("reload"));
    assert!(!is_reserved_flag("work"));
}

#[test]
fn test_multiline_location_and_summary_single_row_formatting() {
    use rescal::cli::StdoutPrinter;
    use rescal::store::ics::Event;
    use chrono::{NaiveDate, NaiveDateTime, NaiveTime};

    let start = NaiveDateTime::new(
        NaiveDate::from_ymd_opt(2026, 9, 7).unwrap(),
        NaiveTime::from_hms_opt(17, 40, 0).unwrap(),
    );
    let end = NaiveDateTime::new(
        NaiveDate::from_ymd_opt(2026, 9, 7).unwrap(),
        NaiveTime::from_hms_opt(19, 10, 0).unwrap(),
    );

    let mut ev = Event::new(
        "test-uid-1".to_string(),
        "default".to_string(),
        "Calisthenics\nSession".to_string(),
        start,
        end,
    );
    ev.location = Some("123 Example Street\nSuite 4B, City, Country".to_string());

    assert_eq!(ev.clean_summary(), "Calisthenics Session");
    assert_eq!(
        ev.clean_location(),
        Some("123 Example Street, Suite 4B, City, Country".to_string())
    );

    let formatted = StdoutPrinter::format_day_event(&ev);
    assert!(!formatted.contains('\n'));
    assert!(!formatted.contains('\r'));
    assert_eq!(
        formatted,
        "  17:40 - 19:10 │ Calisthenics Session [123 Example Street, Suite 4B, City, Country]"
    );
}

#[test]
fn test_parse_duration_edge_cases() {
    assert!(parse_duration("0m").is_err());
    assert!(parse_duration("0h").is_err());
    assert!(parse_duration("-1h").is_err());
    assert!(parse_duration("1h-30m").is_err());
    assert!(parse_duration("").is_err());

    assert_eq!(parse_duration("2 hours").unwrap(), Duration::hours(2));
    assert_eq!(parse_duration("1 hour").unwrap(), Duration::hours(1));
    assert_eq!(parse_duration("45 mins").unwrap(), Duration::minutes(45));
    assert_eq!(parse_duration("30 minutes").unwrap(), Duration::minutes(30));

    let base_date = NaiveDate::from_ymd_opt(2026, 9, 7).unwrap();
    let res = parse_natural_event("Workshop tomorrow at 10am for 2 hours", base_date).unwrap();
    assert_eq!(res.summary, "Workshop");
    assert_eq!(res.end - res.start, Duration::hours(2));

    let res2 = parse_natural_event("Call today at 14:00 for 30 mins", base_date).unwrap();
    assert_eq!(res2.summary, "Call");
    assert_eq!(res2.end - res2.start, Duration::minutes(30));
}

#[test]
fn test_cli_delete_by_uid_prefix_and_ambiguity() {
    use rescal::cli::CliRunner;
    use rescal::config::Config;
    use rescal::store::ics::Event;
    use rescal::store::Store;
    use chrono::NaiveDateTime;

    let tmp_dir = std::env::temp_dir().join(format!("rescal_del_test_{}", uuid::Uuid::new_v4()));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let mut config = Config::default();
    config.custom_data_dir = Some(tmp_dir.clone());
    let mut store = Store::from_parts(rescal::store::EventIndex::new(), config);

    let d = NaiveDate::from_ymd_opt(2026, 9, 8).unwrap();
    let t1 = NaiveTime::from_hms_opt(9, 0, 0).unwrap();
    let t2 = NaiveTime::from_hms_opt(10, 0, 0).unwrap();
    for uid in ["dup-prefix-1", "dup-prefix-2", "unique-id-99"] {
        store
            .add_event(Event::new(
                uid.to_string(),
                "default".to_string(),
                format!("Event {uid}"),
                NaiveDateTime::new(d, t1),
                NaiveDateTime::new(d, t2),
            ))
            .unwrap();
    }

    // Ambiguous prefix must NOT delete either event.
    CliRunner::delete_by_uid(&mut store, "dup-prefix-", None).unwrap();
    assert_eq!(store.index.len(), 3);

    // Unique prefix deletes exactly the matching event.
    CliRunner::delete_by_uid(&mut store, "unique-id", None).unwrap();
    assert_eq!(store.index.len(), 2);
    assert!(store.index.get("unique-id-99").is_none());

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_reserved_caldav_flags() {
    use rescal::cli::is_reserved_flag;
    assert!(is_reserved_flag("caldav"));
    assert!(is_reserved_flag("username"));
    assert!(is_reserved_flag("password-stdin"));
    assert!(is_reserved_flag("ca-cert"));
    assert!(is_reserved_flag("sync"));
}





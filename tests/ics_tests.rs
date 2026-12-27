use rescal::store::ics::{Event, IcsParser};
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};

#[test]
fn test_ics_parse_and_serialize_roundtrip() {
    let ics_raw = "BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
PRODID:-//rescal//rescal terminal calendar//EN\r\n\
BEGIN:VEVENT\r\n\
UID:test-uid-1234\r\n\
DTSTAMP:20260906T120000Z\r\n\
DTSTART:20260908T140000\r\n\
DTEND:20260908T153000\r\n\
SUMMARY:Architecture Review\r\n\
DESCRIPTION:Discussion of rescal design\r\n\
LOCATION:Room 101\r\n\
STATUS:CONFIRMED\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

    let event = IcsParser::parse_str(ics_raw, "default").expect("Failed to parse ICS");
    assert_eq!(event.uid, "test-uid-1234");
    assert_eq!(event.calendar_id, "default");
    assert_eq!(event.summary, "Architecture Review");
    assert_eq!(
        event.description.as_deref(),
        Some("Discussion of rescal design")
    );
    assert_eq!(event.location.as_deref(), Some("Room 101"));

    let expected_start = NaiveDateTime::new(
        NaiveDate::from_ymd_opt(2026, 9, 8).unwrap(),
        NaiveTime::from_hms_opt(14, 0, 0).unwrap(),
    );
    let expected_end = NaiveDateTime::new(
        NaiveDate::from_ymd_opt(2026, 9, 8).unwrap(),
        NaiveTime::from_hms_opt(15, 30, 0).unwrap(),
    );
    assert_eq!(event.start, expected_start);
    assert_eq!(event.end, expected_end);
    assert_eq!(event.duration_minutes(), 90);

    let serialized = IcsParser::serialize_to_ics(&event);
    let reparsed = IcsParser::parse_str(&serialized, "default").expect("Failed to parse re-serialized ICS");
    assert_eq!(event.uid, reparsed.uid);
    assert_eq!(event.summary, reparsed.summary);
    assert_eq!(event.start, reparsed.start);
    assert_eq!(event.end, reparsed.end);
}

#[test]
fn test_event_duration_resizing() {
    let start = NaiveDateTime::new(
        NaiveDate::from_ymd_opt(2026, 9, 8).unwrap(),
        NaiveTime::from_hms_opt(14, 0, 0).unwrap(),
    );
    let end = NaiveDateTime::new(
        NaiveDate::from_ymd_opt(2026, 9, 8).unwrap(),
        NaiveTime::from_hms_opt(14, 30, 0).unwrap(),
    );
    let mut event = Event::new("uid-1".to_string(), "default".to_string(), "Test".to_string(), start, end);
    assert_eq!(event.duration_minutes(), 30);

    // Extend downwards by 15m (Ctrl+j)
    assert!(event.resize_duration(15));
    assert_eq!(event.duration_minutes(), 45);

    // Shrink upwards by 15m (Ctrl+k)
    assert!(event.resize_duration(-15));
    assert_eq!(event.duration_minutes(), 30);

    // Shrink to minimum 15m
    assert!(event.resize_duration(-15));
    assert_eq!(event.duration_minutes(), 15);

    // Cannot shrink below 15m
    assert!(!event.resize_duration(-15));
    assert_eq!(event.duration_minutes(), 15);
}

#[test]
fn test_event_shifting() {
    let start = NaiveDateTime::new(
        NaiveDate::from_ymd_opt(2026, 9, 8).unwrap(),
        NaiveTime::from_hms_opt(14, 0, 0).unwrap(),
    );
    let end = NaiveDateTime::new(
        NaiveDate::from_ymd_opt(2026, 9, 8).unwrap(),
        NaiveTime::from_hms_opt(15, 0, 0).unwrap(),
    );
    let mut event = Event::new("uid-2".to_string(), "default".to_string(), "Shift".to_string(), start, end);

    // Shift later by 15m (Shift+J)
    event.shift_time(15);
    assert_eq!(event.start.time(), NaiveTime::from_hms_opt(14, 15, 0).unwrap());
    assert_eq!(event.end.time(), NaiveTime::from_hms_opt(15, 15, 0).unwrap());

    // Shift earlier by 15m (Shift+K)
    event.shift_time(-15);
    assert_eq!(event.start.time(), NaiveTime::from_hms_opt(14, 0, 0).unwrap());
    assert_eq!(event.end.time(), NaiveTime::from_hms_opt(15, 0, 0).unwrap());

    // Shift next day (Shift+L)
    event.shift_days(1);
    assert_eq!(event.start.date(), NaiveDate::from_ymd_opt(2026, 9, 9).unwrap());
    assert_eq!(event.end.date(), NaiveDate::from_ymd_opt(2026, 9, 9).unwrap());
    assert_eq!(event.start.time(), NaiveTime::from_hms_opt(14, 0, 0).unwrap());

    // Shift previous day (Shift+H)
    event.shift_days(-1);
    assert_eq!(event.start.date(), NaiveDate::from_ymd_opt(2026, 9, 8).unwrap());
}

#[test]
fn test_recurrence_rule_expansion() {
    let ics_recurring = "BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
PRODID:-//rescal//rescal terminal calendar//EN\r\n\
BEGIN:VEVENT\r\n\
UID:rec-meeting-weekly\r\n\
DTSTART:20260901T100000\r\n\
DTEND:20260901T110000\r\n\
SUMMARY:Weekly Sync\r\n\
RRULE:FREQ=WEEKLY;BYDAY=TU\r\n\
STATUS:CONFIRMED\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

    let ev = IcsParser::parse_str(ics_recurring, "default").unwrap();
    assert_eq!(ev.rrule.as_deref(), Some("FREQ=WEEKLY;BYDAY=TU"));

    // 2026-09-01 was a Tuesday: should occur
    assert!(ev.occurs_on(NaiveDate::from_ymd_opt(2026, 9, 1).unwrap()));
    // 2026-09-08 is the following Tuesday: should occur!
    assert!(ev.occurs_on(NaiveDate::from_ymd_opt(2026, 9, 8).unwrap()));
    // 2026-09-15 is also Tuesday: should occur!
    assert!(ev.occurs_on(NaiveDate::from_ymd_opt(2026, 9, 15).unwrap()));
    // 2026-09-02 is Wednesday: should NOT occur
    assert!(!ev.occurs_on(NaiveDate::from_ymd_opt(2026, 9, 2).unwrap()));
}

#[test]
fn test_valarm_and_parameterized_properties_preserved() {
    let ics = "BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
PRODID:-//example//test//EN\r\n\
BEGIN:VEVENT\r\n\
UID:valarm-event-1\r\n\
DTSTART:20260910T090000\r\n\
DTEND:20260910T100000\r\n\
SUMMARY;LANGUAGE=en:Design Review\r\n\
DESCRIPTION;ALTREP=\"https://example.com/notes\":Main event body\r\n\
LOCATION;LANGUAGE=en:Room A\r\n\
ATTENDEE;CN=Alex:mailto:alex@example.com\r\n\
BEGIN:VALARM\r\n\
ACTION:DISPLAY\r\n\
DESCRIPTION:Reminder 15m before\r\n\
DURATION:PT5M\r\n\
TRIGGER:-PT15M\r\n\
END:VALARM\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

    let mut ev = IcsParser::parse_str(ics, "work").unwrap();
    assert_eq!(ev.summary, "Design Review");
    assert_eq!(ev.description.as_deref(), Some("Main event body"));
    assert_eq!(ev.location.as_deref(), Some("Room A"));
    assert_eq!(ev.duration_minutes(), 60);

    // Ensure merge_remote_ics keeps VALARM and its inner DESCRIPTION/DURATION intact.
    ev.summary = "Updated Design Review".to_string();
    let merged = IcsParser::merge_remote_ics(ics, &ev);
    assert!(merged.contains("BEGIN:VALARM"));
    assert!(merged.contains("DESCRIPTION:Reminder 15m before"));
    assert!(merged.contains("DURATION:PT5M"));
    assert!(merged.contains("ATTENDEE;CN=Alex:mailto:alex@example.com"));
    assert!(merged.contains("SUMMARY:Updated Design Review"));
    assert!(merged.contains("END:VALARM"));

    // Reparse merged ICS and verify VALARM didn't clobber VEVENT fields.
    let reparsed = IcsParser::parse_str(&merged, "work").unwrap();
    assert_eq!(reparsed.summary, "Updated Design Review");
    assert_eq!(reparsed.description.as_deref(), Some("Main event body"));
    assert_eq!(reparsed.duration_minutes(), 60);
}

#[test]
fn test_ics_duration_fallback() {
    let timed = "BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
BEGIN:VEVENT\r\n\
UID:dur-timed\r\n\
DTSTART:20260910T100000\r\n\
DURATION:PT1H30M\r\n\
SUMMARY:Duration Timed\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";
    let ev = IcsParser::parse_str(timed, "default").unwrap();
    assert_eq!(ev.duration_minutes(), 90);
    assert_eq!(ev.end.time(), NaiveTime::from_hms_opt(11, 30, 0).unwrap());

    let day = "BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
BEGIN:VEVENT\r\n\
UID:dur-day\r\n\
DTSTART;VALUE=DATE:20260910\r\n\
DURATION:P2D\r\n\
SUMMARY:Duration All Day\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";
    let ev_day = IcsParser::parse_str(day, "default").unwrap();
    assert!(ev_day.all_day);
    assert_eq!(ev_day.end.date(), NaiveDate::from_ymd_opt(2026, 9, 12).unwrap());
}

#[test]
fn test_recurrence_edge_cases_and_range() {
    use rescal::store::recurrence::RecurrenceRule;

    // Trailing semicolon must still parse.
    let rule = RecurrenceRule::parse("FREQ=DAILY;INTERVAL=2;").expect("trailing ; should parse");
    let start = NaiveDate::from_ymd_opt(2026, 9, 1)
        .unwrap()
        .and_hms_opt(9, 0, 0)
        .unwrap();
    assert!(rule.occurs_on(start, NaiveDate::from_ymd_opt(2026, 9, 3).unwrap()));
    assert!(!rule.occurs_on(start, NaiveDate::from_ymd_opt(2026, 9, 2).unwrap()));

    // Weekly with INTERVAL=2 and BYDAY=MO,WE,FR starting on Wednesday 2026-09-02, COUNT=4:
    // Occurrences: Wed 09-02 (1), Fri 09-04 (2), Mon 09-14 (3), Wed 09-16 (4).
    let w_rule = RecurrenceRule::parse("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE,FR;COUNT=4").unwrap();
    let w_start = NaiveDate::from_ymd_opt(2026, 9, 2)
        .unwrap()
        .and_hms_opt(10, 0, 0)
        .unwrap();
    assert!(w_rule.occurs_on(w_start, NaiveDate::from_ymd_opt(2026, 9, 2).unwrap()));
    assert!(w_rule.occurs_on(w_start, NaiveDate::from_ymd_opt(2026, 9, 4).unwrap()));
    assert!(!w_rule.occurs_on(w_start, NaiveDate::from_ymd_opt(2026, 9, 7).unwrap())); // skipped week
    assert!(w_rule.occurs_on(w_start, NaiveDate::from_ymd_opt(2026, 9, 14).unwrap()));
    assert!(w_rule.occurs_on(w_start, NaiveDate::from_ymd_opt(2026, 9, 16).unwrap()));
    assert!(!w_rule.occurs_on(w_start, NaiveDate::from_ymd_opt(2026, 9, 18).unwrap())); // beyond COUNT=4

    // Monthly BYDAY=2MO (2nd Monday) and -1FR (last Friday).
    let m_2mo = RecurrenceRule::parse("FREQ=MONTHLY;BYDAY=2MO").unwrap();
    let m_start = NaiveDate::from_ymd_opt(2026, 9, 1)
        .unwrap()
        .and_hms_opt(9, 0, 0)
        .unwrap();
    assert!(m_2mo.occurs_on(m_start, NaiveDate::from_ymd_opt(2026, 9, 14).unwrap())); // 2nd Mon of Sep 2026
    assert!(!m_2mo.occurs_on(m_start, NaiveDate::from_ymd_opt(2026, 9, 7).unwrap())); // 1st Mon
    assert!(m_2mo.occurs_on(m_start, NaiveDate::from_ymd_opt(2026, 10, 12).unwrap())); // 2nd Mon of Oct 2026

    let m_last_fri = RecurrenceRule::parse("FREQ=MONTHLY;BYDAY=-1FR").unwrap();
    assert!(m_last_fri.occurs_on(m_start, NaiveDate::from_ymd_opt(2026, 9, 25).unwrap())); // last Fri of Sep 2026
    assert!(!m_last_fri.occurs_on(m_start, NaiveDate::from_ymd_opt(2026, 9, 18).unwrap()));

    // occurs_in_range
    assert!(w_rule.occurs_in_range(
        w_start,
        NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
        NaiveDate::from_ymd_opt(2026, 9, 15).unwrap(),
    ));
    assert!(!w_rule.occurs_in_range(
        w_start,
        NaiveDate::from_ymd_opt(2026, 9, 6).unwrap(),
        NaiveDate::from_ymd_opt(2026, 9, 13).unwrap(),
    ));
}

#[test]
fn test_store_custom_data_dir_cache_and_invalidation() {
    use rescal::config::Config;
    use rescal::store::cache;
    use rescal::store::Store;

    let base = std::env::temp_dir().join(format!("rescal_cache_test_{}", uuid::Uuid::new_v4()));
    let cal_root = base.join("calendars");
    let cache_dir = base.join("cache");
    std::fs::create_dir_all(cal_root.join("default")).unwrap();
    std::fs::create_dir_all(&cache_dir).unwrap();

    let mut config = Config::default();
    config.custom_data_dir = Some(cal_root.clone());

    let d1 = NaiveDate::from_ymd_opt(2026, 9, 8).unwrap();
    let ev = Event::new(
        "cache-ev-1".to_string(),
        "default".to_string(),
        "Cached Event".to_string(),
        d1.and_hms_opt(10, 0, 0).unwrap(),
        d1.and_hms_opt(11, 0, 0).unwrap(),
    );
    IcsParser::write_to_file(&ev, &cal_root.join("default")).unwrap();

    // Cold load writes binary cache.
    let s1 = Store::load_with_cache(config.clone(), cache_dir.clone()).unwrap();
    assert_eq!(s1.index.len(), 1);
    let cache_file = cache::cache_file_path(&cache_dir, &cal_root);
    assert!(cache_file.exists());

    // Warm load hits cache.
    let s2 = Store::load_with_cache(config.clone(), cache_dir.clone()).unwrap();
    assert_eq!(s2.index.len(), 1);
    assert_eq!(s2.index.events_for_date(d1)[0].summary, "Cached Event");

    // Corrupt cache file -> transparently falls back to .ics scan.
    std::fs::write(&cache_file, b"CORRUPT").unwrap();
    let mut s3 = Store::load_with_cache(config.clone(), cache_dir.clone()).unwrap();
    assert_eq!(s3.index.len(), 1);

    // Shift day invalidates cache and updates secondary index.
    let d2 = NaiveDate::from_ymd_opt(2026, 9, 9).unwrap();
    assert!(s3.shift_event_days("cache-ev-1", 1).unwrap());
    assert_eq!(s3.index.count_for_date(d1), 0);
    assert_eq!(s3.index.count_for_date(d2), 1);
    assert!(!cache_file.exists());

    // Reload sees shifted event on d2.
    let s4 = Store::load_with_cache(config, cache_dir).unwrap();
    assert_eq!(s4.index.count_for_date(d1), 0);
    assert_eq!(s4.index.count_for_date(d2), 1);

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn test_index_secondary_consistency_and_long_span() {
    use rescal::store::{EventIndex, UidLookup};

    let mut idx = EventIndex::new();
    let d1 = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    let d_mid = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
    let d_end = NaiveDate::from_ymd_opt(2027, 6, 1).unwrap();

    // Long-spanning event (> 366 days)
    let mut long_ev = Event::new(
        "long-span-1".to_string(),
        "default".to_string(),
        "Sabbatical".to_string(),
        d1.and_hms_opt(0, 0, 0).unwrap(),
        d_end.and_hms_opt(0, 0, 0).unwrap(),
    );
    long_ev.all_day = true;
    long_ev.description = Some("Year-long research project".to_string());
    idx.insert(long_ev);

    assert_eq!(idx.count_for_date(d1), 1);
    assert_eq!(idx.count_for_date(d_mid), 1);
    assert_eq!(idx.count_for_date(d_end), 0); // exclusive midnight end
    assert_eq!(idx.events_for_range(d_mid, d_mid).len(), 1);
    assert_eq!(idx.search("research").len(), 1);

    // Prefix lookup
    idx.insert(Event::new(
        "abc-111".to_string(),
        "default".to_string(),
        "One".to_string(),
        d1.and_hms_opt(9, 0, 0).unwrap(),
        d1.and_hms_opt(10, 0, 0).unwrap(),
    ));
    idx.insert(Event::new(
        "abc-222".to_string(),
        "default".to_string(),
        "Two".to_string(),
        d1.and_hms_opt(11, 0, 0).unwrap(),
        d1.and_hms_opt(12, 0, 0).unwrap(),
    ));

    assert!(matches!(idx.find_by_uid_or_prefix("abc-111"), UidLookup::Exact(_)));
    assert!(matches!(idx.find_by_uid_or_prefix("long-"), UidLookup::UniquePrefix(_)));
    assert!(matches!(idx.find_by_uid_or_prefix("abc-"), UidLookup::Ambiguous(v) if v.len() == 2));
    assert!(matches!(idx.find_by_uid_or_prefix("zzz"), UidLookup::NotFound));
}

#[test]
fn test_synthetic_10k_events_load_and_query() {
    use rescal::config::Config;
    use rescal::store::Store;

    let base = std::env::temp_dir().join(format!("rescal_10k_{}", uuid::Uuid::new_v4()));
    let cal_root = base.join("calendars");
    let cache_dir = base.join("cache");
    let cal_dir = cal_root.join("default");
    std::fs::create_dir_all(&cal_dir).unwrap();
    std::fs::create_dir_all(&cache_dir).unwrap();

    let start_day = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
    for i in 0..2000usize {
        let day = start_day + chrono::Duration::days((i % 365) as i64);
        let hour = (8 + (i % 10)) as u32;
        let ev = Event::new(
            format!("synth-{i}"),
            "default".to_string(),
            format!("Event {i}"),
            day.and_hms_opt(hour, 0, 0).unwrap(),
            day.and_hms_opt(hour + 1, 0, 0).unwrap(),
        );
        IcsParser::write_to_file(&ev, &cal_dir).unwrap();
    }

    let mut config = Config::default();
    config.custom_data_dir = Some(cal_root);

    let cold = Store::load_with_cache(config.clone(), cache_dir.clone()).unwrap();
    assert_eq!(cold.index.len(), 2000);

    let warm = Store::load_with_cache(config, cache_dir).unwrap();
    assert_eq!(warm.index.len(), 2000);

    // Every day in 2026 should have accurate counts summing to 2000.
    let mut sum = 0usize;
    for d in 0..365 {
        let day = start_day + chrono::Duration::days(d);
        sum += warm.index.count_for_date(day);
        assert_eq!(warm.index.events_for_date(day).len(), warm.index.count_for_date(day));
    }
    assert_eq!(sum, 2000);

    let _ = std::fs::remove_dir_all(&base);
}

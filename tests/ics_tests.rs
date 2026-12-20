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

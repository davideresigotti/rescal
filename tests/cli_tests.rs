use calres::cli::parser::{parse_duration, parse_natural_event, parse_time};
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

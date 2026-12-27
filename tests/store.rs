//! Local store behaviour: persistence, recurrence overrides, calendar moves.

mod common;

use chrono::{NaiveDate, NaiveDateTime};
use common::TempRoot;
use rescal::config::{CalendarConfig, CalendarKind, Config};
use rescal::store::{Event, Store, ics};

fn at(s: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
}

fn day(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

fn store_with_work(tmp: &TempRoot, work_read_only: bool) -> Store {
    let mut config = Config::default();
    config.calendars.push(CalendarConfig {
        id: "work".into(),
        name: "Work".into(),
        color: "green".into(),
        kind: CalendarKind::Local,
        url: None,
        account: None,
        read_only: work_read_only,
    });
    config.save(&tmp.paths).unwrap();
    Store::open(tmp.paths.clone()).unwrap()
}

#[test]
fn events_persist_and_move_between_calendars() {
    let tmp = TempRoot::new("store-move");
    let mut store = store_with_work(&tmp, false);
    let id = store
        .add(Event::new(
            "default",
            "Gym",
            at("2026-09-08 07:00"),
            at("2026-09-08 08:00"),
        ))
        .unwrap();
    let mut ev = store.get(&id).unwrap().clone();
    ev.calendar_id = "work".into();
    store.update(&id, ev).unwrap();

    let reloaded = Store::open(tmp.paths.clone()).unwrap();
    assert!(reloaded.find_by_uid(&id.uid, Some("default")).is_err());
    let moved = reloaded.find_by_uid(&id.uid, Some("work")).unwrap();
    assert_eq!(reloaded.get(&moved).unwrap().summary, "Gym");
    assert!(
        !tmp.paths
            .calendar_dir("default")
            .join(format!("{}.ics", id.uid))
            .exists()
    );
}

#[test]
fn deleting_an_override_hides_that_occurrence() {
    let tmp = TempRoot::new("store-override");
    let dir = tmp.paths.calendar_dir("default");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("series.ics"),
        "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:series\r\nDTSTART:20260907T090000\r\nDTEND:20260907T091500\r\n\
SUMMARY:Standup\r\nRRULE:FREQ=DAILY;COUNT=5\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:series\r\n\
RECURRENCE-ID:20260909T090000\r\nDTSTART:20260909T110000\r\nDTEND:20260909T111500\r\nSUMMARY:Standup (late)\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n",
    )
    .unwrap();
    let mut store = Store::open(tmp.paths.clone()).unwrap();
    let on_9th = store.index().occurrences_on(day("2026-09-09"));
    assert_eq!(on_9th[0].event.summary, "Standup (late)");
    let override_id = on_9th[0].id();
    store.delete(&override_id).unwrap();

    let reloaded = Store::open(tmp.paths.clone()).unwrap();
    assert_eq!(reloaded.index().count_on(day("2026-09-09")), 0);
    assert_eq!(reloaded.index().count_on(day("2026-09-10")), 1);
    let text = std::fs::read_to_string(dir.join("series.ics")).unwrap();
    assert!(text.contains("EXDATE:20260909T090000"), "{}", text);
}

#[test]
fn read_only_calendars_reject_changes() {
    let tmp = TempRoot::new("store-ro");
    let mut store = store_with_work(&tmp, true);
    assert!(
        store
            .add(Event::new(
                "work",
                "x",
                at("2026-09-08 07:00"),
                at("2026-09-08 08:00")
            ))
            .is_err()
    );
    assert!(
        store
            .add(Event::new(
                "missing",
                "x",
                at("2026-09-08 07:00"),
                at("2026-09-08 08:00")
            ))
            .is_err()
    );
}

#[test]
fn imported_bundles_are_split_and_bad_files_skipped() {
    let tmp = TempRoot::new("store-bundle");
    let dir = tmp.paths.calendar_dir("default");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("export.ics"),
        "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a\nDTSTART:20260901T100000\nSUMMARY:A\nEND:VEVENT\n\
BEGIN:VEVENT\nUID:b\nDTSTART:20260902T100000\nSUMMARY:B\nEND:VEVENT\nEND:VCALENDAR\n",
    )
    .unwrap();
    std::fs::write(dir.join("broken.ics"), "not a calendar").unwrap();
    let store = Store::open(tmp.paths.clone()).unwrap();
    assert!(store.find_by_uid("a", None).is_ok());
    assert!(store.find_by_uid("b", None).is_ok());
    assert_eq!(store.skipped.len(), 1);
    assert!(!dir.join("export.ics").exists());
    assert!(dir.join("a.ics").exists() && dir.join("b.ics").exists());
}

#[test]
fn uid_prefixes_must_be_unique() {
    let tmp = TempRoot::new("store-prefix");
    let mut store = store_with_work(&tmp, false);
    for uid in ["abc-1", "abc-2"] {
        let mut e = Event::new(
            "default",
            uid,
            at("2026-09-08 07:00"),
            at("2026-09-08 08:00"),
        );
        e.uid = uid.into();
        store.add(e).unwrap();
    }
    assert!(
        store
            .find_by_uid("abc", None)
            .unwrap_err()
            .to_string()
            .contains("ambiguous")
    );
    assert_eq!(store.find_by_uid("abc-2", None).unwrap().uid, "abc-2");
}

#[test]
fn written_files_are_valid_icalendar() {
    let tmp = TempRoot::new("store-ics");
    let mut store = store_with_work(&tmp, false);
    let mut e = Event::new(
        "default",
        "Dinner, with; friends",
        at("2026-09-08 20:00"),
        at("2026-09-08 22:00"),
    );
    e.description = Some("Line one\nLine two".into());
    let id = store.add(e.clone()).unwrap();
    let text = std::fs::read_to_string(
        tmp.paths
            .calendar_dir("default")
            .join(format!("{}.ics", id.uid)),
    )
    .unwrap();
    assert!(text.starts_with("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n"));
    assert!(text.contains("SUMMARY:Dinner\\, with\\; friends\r\n"));
    assert!(text.contains("DESCRIPTION:Line one\\nLine two\r\n"));
    let back = ics::parse_object(&text, "default", None).unwrap();
    assert_eq!(back.events[0].start, e.start);
    assert_eq!(back.events[0].description, e.description);
}

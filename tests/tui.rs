//! TUI behaviour driven through the same key handler the terminal uses.

mod common;

use chrono::{Duration, NaiveDate, NaiveDateTime, NaiveTime};
use common::TempRoot;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use rescal::store::{Event, EventId, Store};
use rescal::tui::app::{App, Modal, ViewMode};
use rescal::tui::events::handle_key;
use rescal::tui::form::{CALENDAR, DURATION, END, START};

fn day() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 9, 8).unwrap()
}

fn at(h: u32, m: u32) -> NaiveDateTime {
    day().and_time(NaiveTime::from_hms_opt(h, m, 0).unwrap())
}

fn key(app: &mut App, code: KeyCode) {
    handle_key(app, KeyEvent::new(code, KeyModifiers::NONE));
}

fn ctrl(app: &mut App, c: char) {
    handle_key(app, KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL));
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        key(app, KeyCode::Char(c));
    }
}

/// An app on 2026-09-08 with a 09:00 and a 14:00 event.
fn app_with_events(tmp: &TempRoot) -> (App, EventId, EventId) {
    let mut store = Store::open(tmp.paths.clone()).unwrap();
    let first = store
        .add(Event::new("default", "First Event", at(9, 0), at(10, 0)))
        .unwrap();
    let second = store
        .add(Event::new("default", "Second Event", at(14, 0), at(15, 0)))
        .unwrap();
    let mut app = App::new(store);
    app.selected_date = day();
    app.selected = None;
    app.auto_select();
    (app, first, second)
}

#[test]
fn date_cursor_survives_view_switches_and_intervals() {
    let tmp = TempRoot::new("tui-views");
    let (mut app, ..) = app_with_events(&tmp);
    for (k, view) in [
        ('3', ViewMode::Month),
        ('2', ViewMode::Week),
        ('1', ViewMode::Day),
        ('4', ViewMode::Year),
    ] {
        key(&mut app, KeyCode::Char(k));
        assert_eq!(app.view, view);
        assert_eq!(app.selected_date, day());
    }
    key(&mut app, KeyCode::Char('2'));
    key(&mut app, KeyCode::Char('w'));
    assert_eq!(app.selected_date, day() + Duration::days(7));
    key(&mut app, KeyCode::Char('b'));
    key(&mut app, KeyCode::Char('3'));
    key(&mut app, KeyCode::Char('w'));
    assert_eq!(
        app.selected_date,
        NaiveDate::from_ymd_opt(2026, 10, 1).unwrap()
    );
    key(&mut app, KeyCode::Char('G'));
    assert_eq!(
        app.selected_date,
        NaiveDate::from_ymd_opt(2026, 10, 31).unwrap()
    );
    key(&mut app, KeyCode::Char('4'));
    key(&mut app, KeyCode::Char('w'));
    assert_eq!(
        app.selected_date,
        NaiveDate::from_ymd_opt(2027, 10, 1).unwrap()
    );
}

#[test]
fn j_k_move_between_events_without_wrapping() {
    let tmp = TempRoot::new("tui-jk");
    let (mut app, first, second) = app_with_events(&tmp);
    assert_eq!(app.selected, Some(first.clone()));
    key(&mut app, KeyCode::Char('j'));
    assert_eq!(app.selected, Some(second.clone()));
    key(&mut app, KeyCode::Char('j'));
    assert_eq!(app.selected, Some(second));
    key(&mut app, KeyCode::Char('k'));
    key(&mut app, KeyCode::Char('k'));
    assert_eq!(app.selected, Some(first));
}

#[test]
fn in_place_shift_and_resize_persist() {
    let tmp = TempRoot::new("tui-shift");
    let (mut app, first, _) = app_with_events(&tmp);
    key(&mut app, KeyCode::Char('J'));
    ctrl(&mut app, 'j');
    ctrl(&mut app, 'j');
    key(&mut app, KeyCode::Char('L'));
    let ev = app.store.get(&first).unwrap();
    assert_eq!(ev.start, at(9, 15) + Duration::days(1));
    assert_eq!(ev.duration_minutes(), 90);
    assert_eq!(app.selected_date, day() + Duration::days(1));
    for _ in 0..10 {
        ctrl(&mut app, 'k');
    }
    assert_eq!(
        app.store.get(&first).unwrap().duration_minutes(),
        15,
        "never below 15 minutes"
    );

    // Persisted on disk.
    let reloaded = Store::open(tmp.paths.clone()).unwrap();
    assert_eq!(
        reloaded.get(&first).unwrap().start,
        at(9, 15) + Duration::days(1)
    );
}

#[test]
fn edit_form_updates_event() {
    let tmp = TempRoot::new("tui-edit");
    let (mut app, first, _) = app_with_events(&tmp);
    key(&mut app, KeyCode::Char('e'));
    let Modal::Form(form) = &app.modal else {
        panic!("edit form expected")
    };
    assert_eq!(form.fields[START], "09:00");
    assert_eq!(form.fields[DURATION], "1h");
    type_text(&mut app, "Updated Title");
    for _ in 0..4 {
        key(&mut app, KeyCode::Tab);
    }
    type_text(&mut app, "1h30m");
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.modal, Modal::None);
    let ev = app.store.get(&first).unwrap();
    assert_eq!(ev.summary, "Updated Title");
    assert_eq!(ev.end, at(10, 30));
}

#[test]
fn add_form_defaults_validation_and_calendar_picker() {
    let tmp = TempRoot::new("tui-add");
    let (mut app, ..) = app_with_events(&tmp);
    key(&mut app, KeyCode::Char('a'));
    let Modal::Form(form) = &app.modal else {
        panic!("add form expected")
    };
    assert_eq!(form.fields[1], "2026-09-08");
    assert_eq!(form.fields[DURATION], "1h");
    assert_eq!(form.fields[CALENDAR], "default");
    let start = NaiveTime::parse_from_str(&form.fields[START], "%H:%M").unwrap();
    assert_eq!(
        form.fields[END],
        (start + Duration::hours(1)).format("%H:%M").to_string()
    );

    type_text(&mut app, "Lunch");
    key(&mut app, KeyCode::Tab);
    type_text(&mut app, "not a date");
    key(&mut app, KeyCode::Enter);
    let Modal::Form(form) = &app.modal else {
        panic!("form stays open on invalid input")
    };
    assert!(form.error.as_deref().unwrap().contains("Invalid date"));

    key(&mut app, KeyCode::Backspace); // still editing the date field
    for _ in 0..10 {
        key(&mut app, KeyCode::Backspace);
    }
    type_text(&mut app, "2026-09-09");
    key(&mut app, KeyCode::Tab);
    type_text(&mut app, "1230");
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.modal, Modal::None);
    let id = app.selected.clone().unwrap();
    let ev = app.store.get(&id).unwrap();
    assert_eq!(ev.summary, "Lunch");
    assert_eq!(ev.start, at(12, 30) + Duration::days(1));
    assert_eq!(ev.end, at(13, 30) + Duration::days(1));
}

#[test]
fn yank_move_and_paste() {
    let tmp = TempRoot::new("tui-yank");
    let (mut app, first, _) = app_with_events(&tmp);
    key(&mut app, KeyCode::Char('y'));
    assert!(app.is_yank_mode());
    key(&mut app, KeyCode::Char('j'));
    key(&mut app, KeyCode::Char('j'));
    key(&mut app, KeyCode::Char('l'));
    key(&mut app, KeyCode::Char('p'));
    assert!(!app.is_yank_mode());
    let pasted = app.selected.clone().unwrap();
    assert_ne!(pasted, first);
    let ev = app.store.get(&pasted).unwrap();
    assert_eq!(ev.summary, "First Event");
    assert_eq!(ev.start, at(11, 0) + Duration::days(1));
    assert_eq!(ev.duration_minutes(), 60);

    key(&mut app, KeyCode::Char('y'));
    key(&mut app, KeyCode::Esc);
    assert!(!app.is_yank_mode());
    assert!(app.running, "Esc in yank mode cancels instead of quitting");
}

#[test]
fn delete_asks_first_and_duplicate_copies() {
    let tmp = TempRoot::new("tui-del");
    let (mut app, first, _) = app_with_events(&tmp);
    key(&mut app, KeyCode::Char('d'));
    key(&mut app, KeyCode::Enter);
    let copy = app.selected.clone().unwrap();
    assert_ne!(copy, first);
    assert_eq!(app.store.get(&copy).unwrap().summary, "First Event");

    key(&mut app, KeyCode::Char('x'));
    assert!(matches!(app.modal, Modal::ConfirmDelete { .. }));
    key(&mut app, KeyCode::Char('n'));
    assert!(app.store.get(&copy).is_some());
    key(&mut app, KeyCode::Char('x'));
    key(&mut app, KeyCode::Char('y'));
    assert!(app.store.get(&copy).is_none());
    assert!(app.store.get(&first).is_some());
}

#[test]
fn search_jumps_to_event() {
    let tmp = TempRoot::new("tui-search");
    let (mut app, _, second) = app_with_events(&tmp);
    app.selected_date = day() + Duration::days(30);
    key(&mut app, KeyCode::Char('/'));
    type_text(&mut app, "second");
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.selected_date, day());
    assert_eq!(app.selected, Some(second));
}

#[test]
fn year_view_moves_by_exact_calendar_months() {
    let tmp = TempRoot::new("tui-year-months");
    let (mut app, ..) = app_with_events(&tmp);
    app.selected_date = NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();
    key(&mut app, KeyCode::Char('4'));
    key(&mut app, KeyCode::Char('l'));
    assert_eq!(
        app.selected_date,
        NaiveDate::from_ymd_opt(2026, 2, 1).unwrap()
    );
    key(&mut app, KeyCode::Char('l'));
    assert_eq!(
        app.selected_date,
        NaiveDate::from_ymd_opt(2026, 3, 1).unwrap()
    );
    key(&mut app, KeyCode::Char('j'));
    assert_eq!(
        app.selected_date,
        NaiveDate::from_ymd_opt(2026, 6, 1).unwrap()
    );
    key(&mut app, KeyCode::Char('k'));
    assert_eq!(
        app.selected_date,
        NaiveDate::from_ymd_opt(2026, 3, 1).unwrap()
    );
    key(&mut app, KeyCode::Char('h'));
    assert_eq!(
        app.selected_date,
        NaiveDate::from_ymd_opt(2026, 2, 1).unwrap()
    );
}

#[test]
fn search_selection_clamps_to_result_bounds() {
    let tmp = TempRoot::new("tui-search-bounds");
    let (mut app, ..) = app_with_events(&tmp);
    key(&mut app, KeyCode::Char('/'));
    type_text(&mut app, "Event"); // matches 2 events: indices 0..=1
    for _ in 0..5 {
        key(&mut app, KeyCode::Down);
    }
    assert!(matches!(app.modal, Modal::Search { selected: 1, .. }));
    for _ in 0..5 {
        key(&mut app, KeyCode::Up);
    }
    assert!(matches!(app.modal, Modal::Search { selected: 0, .. }));

    // Empty results clamp to 0
    for _ in 0..5 {
        key(&mut app, KeyCode::Backspace);
    }
    type_text(&mut app, "no-match-xyz");
    key(&mut app, KeyCode::Down);
    assert!(matches!(app.modal, Modal::Search { selected: 0, .. }));
}

#[test]
fn sync_key_without_accounts_reports_status() {
    let tmp = TempRoot::new("tui-sync");
    let (mut app, ..) = app_with_events(&tmp);
    key(&mut app, KeyCode::Char('r'));
    assert!(app.sync.busy());
    for _ in 0..200 {
        app.poll_sync();
        if !app.sync.busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!app.sync.busy());
    assert!(app.status().unwrap().contains("No remote calendars"));
}

#[test]
fn moving_between_days_keeps_the_time_of_the_selected_event() {
    let tmp = TempRoot::new("tui-anchor");
    let (mut app, _, second) = app_with_events(&tmp);
    let next = |h: u32, m: u32, days: i64| at(h, m) + Duration::days(days);
    let ids: Vec<EventId> = [
        ("Breakfast", next(8, 0, 1), next(9, 0, 1)),
        ("Review", next(14, 30, 1), next(15, 30, 1)),
        ("Dinner", next(20, 0, 1), next(21, 0, 1)),
        ("Lunch", next(13, 0, 3), next(14, 0, 3)),
        ("Call", next(15, 0, 3), next(15, 30, 3)),
    ]
    .into_iter()
    .map(|(title, start, end)| {
        app.store
            .add(Event::new("default", title, start, end))
            .unwrap()
    })
    .collect();

    key(&mut app, KeyCode::Char('j')); // select the 14:00 event
    assert_eq!(app.selected, Some(second.clone()));
    key(&mut app, KeyCode::Char('l'));
    assert_eq!(
        app.selected,
        Some(ids[1].clone()),
        "14:30 is closest to 14:00, not the day's first event"
    );
    key(&mut app, KeyCode::Char('l'));
    assert_eq!(app.selected, None, "empty day");
    key(&mut app, KeyCode::Char('l'));
    assert_eq!(
        app.selected,
        Some(ids[4].clone()),
        "the 14:30 anchor survives the empty day"
    );
    key(&mut app, KeyCode::Char('h'));
    key(&mut app, KeyCode::Char('h'));
    assert_eq!(app.selected, Some(ids[1].clone()));
    key(&mut app, KeyCode::Char('h'));
    assert_eq!(app.selected, Some(second));
}

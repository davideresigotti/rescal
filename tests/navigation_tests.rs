use calres::config::Config;
use calres::store::Store;
use calres::tui::app::{App, ViewMode};
use chrono::{NaiveDate, Timelike};

#[test]
fn test_unified_date_cursor_invariant() {
    let config = Config::default();
    let store = Store {
        index: calres::store::EventIndex::new(),
        config,
    };

    let mut app = App::new(store);
    let target_date = NaiveDate::from_ymd_opt(2026, 9, 8).unwrap();
    app.selected_date = target_date;

    // Switch across all 4 views
    app.switch_view(ViewMode::Month);
    assert_eq!(app.selected_date, target_date);

    app.switch_view(ViewMode::Week);
    assert_eq!(app.selected_date, target_date);

    app.switch_view(ViewMode::Day);
    assert_eq!(app.selected_date, target_date);

    app.switch_view(ViewMode::Year);
    assert_eq!(app.selected_date, target_date);
}

#[test]
fn test_day_navigation() {
    let config = Config::default();
    let store = Store {
        index: calres::store::EventIndex::new(),
        config,
    };

    let mut app = App::new(store);
    let start_date = NaiveDate::from_ymd_opt(2026, 9, 8).unwrap();
    app.selected_date = start_date;

    app.next_day();
    assert_eq!(app.selected_date, NaiveDate::from_ymd_opt(2026, 9, 9).unwrap());

    app.prev_day();
    assert_eq!(app.selected_date, start_date);
}

#[test]
fn test_interval_navigation() {
    let config = Config::default();
    let store = Store {
        index: calres::store::EventIndex::new(),
        config,
    };

    let mut app = App::new(store);
    let start_date = NaiveDate::from_ymd_opt(2026, 9, 8).unwrap();
    app.selected_date = start_date;
    app.view_mode = ViewMode::Week;

    app.next_interval();
    assert_eq!(app.selected_date, NaiveDate::from_ymd_opt(2026, 9, 15).unwrap());

    app.prev_interval();
    assert_eq!(app.selected_date, start_date);

    app.view_mode = ViewMode::Month;
    app.next_interval();
    assert_eq!(app.selected_date, NaiveDate::from_ymd_opt(2026, 10, 1).unwrap());

    app.prev_interval();
    assert_eq!(app.selected_date, NaiveDate::from_ymd_opt(2026, 9, 1).unwrap());
}

#[test]
fn test_event_navigation_jk() {
    use calres::store::ics::Event;
    use chrono::{NaiveDateTime, NaiveTime};

    let config = Config::default();
    let store = Store {
        index: calres::store::EventIndex::new(),
        config,
    };

    let mut app = App::new(store);
    let date = NaiveDate::from_ymd_opt(2026, 9, 8).unwrap();
    app.selected_date = date;

    let ev1 = Event::new(
        "ev-1".to_string(),
        "default".to_string(),
        "First Event".to_string(),
        NaiveDateTime::new(date, NaiveTime::from_hms_opt(9, 0, 0).unwrap()),
        NaiveDateTime::new(date, NaiveTime::from_hms_opt(10, 0, 0).unwrap()),
    );
    let ev2 = Event::new(
        "ev-2".to_string(),
        "default".to_string(),
        "Second Event".to_string(),
        NaiveDateTime::new(date, NaiveTime::from_hms_opt(14, 0, 0).unwrap()),
        NaiveDateTime::new(date, NaiveTime::from_hms_opt(15, 0, 0).unwrap()),
    );

    app.store.index.insert(ev1);
    app.store.index.insert(ev2);
    app.auto_select_event();

    assert_eq!(app.selected_event_uid, Some("ev-1".to_string()));

    // Press 'j' -> move to second event
    app.select_next_event();
    assert_eq!(app.selected_event_uid, Some("ev-2".to_string()));

    // Press 'j' again at last event -> stays on second event (no wrap-around)
    app.select_next_event();
    assert_eq!(app.selected_event_uid, Some("ev-2".to_string()));

    // Press 'k' -> moves to previous (first event)
    app.select_prev_event();
    assert_eq!(app.selected_event_uid, Some("ev-1".to_string()));

    // Press 'k' again at first event -> stays on first event (no wrap-around)
    app.select_prev_event();
    assert_eq!(app.selected_event_uid, Some("ev-1".to_string()));
}

#[test]
fn test_edit_modal_lifecycle() {
    use calres::store::ics::Event;
    use calres::tui::app::ModalState;
    use chrono::{NaiveDate, NaiveDateTime, NaiveTime};

    let tmp_dir = std::env::temp_dir().join(format!("calres_test_{}", uuid::Uuid::new_v4()));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let mut config = Config::default();
    config.custom_data_dir = Some(tmp_dir.clone());
    let store = Store {
        index: calres::store::EventIndex::new(),
        config,
    };

    let mut app = App::new(store);
    let date = NaiveDate::from_ymd_opt(2026, 9, 8).unwrap();
    let t_start = NaiveTime::from_hms_opt(10, 0, 0).unwrap();
    let t_end = NaiveTime::from_hms_opt(11, 0, 0).unwrap();
    let start = NaiveDateTime::new(date, t_start);
    let end = NaiveDateTime::new(date, t_end);

    let event = Event {
        uid: "edit-test-1".to_string(),
        calendar_id: "default".to_string(),
        summary: "Original Title".to_string(),
        description: None,
        location: None,
        start,
        end,
        all_day: false,
        rrule: None,
        last_modified: None,
        created: None,
    };
    app.store.index.insert(event);
    app.selected_date = date;
    app.selected_event_uid = Some("edit-test-1".to_string());

    app.open_edit_modal();
    if let ModalState::EditEvent { title, time_str, duration_str, .. } = &app.modal {
        assert_eq!(title, "Original Title");
        assert_eq!(time_str, "10:00");
        assert_eq!(duration_str, "1h");
    } else {
        panic!("Expected ModalState::EditEvent");
    }

    // Update modal inputs
    if let ModalState::EditEvent { title, duration_str, .. } = &mut app.modal {
        *title = "Updated Title".to_string();
        *duration_str = "1h30m".to_string();
    }

    app.save_edit_modal();

    let updated = app.store.index.get("edit-test-1").unwrap();
    assert_eq!(updated.summary, "Updated Title");
    assert_eq!(
        updated.end,
        NaiveDateTime::new(date, NaiveTime::from_hms_opt(11, 30, 0).unwrap())
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_jump_today_nearest_event() {
    use calres::store::ics::Event;
    use chrono::{Duration, Local, NaiveDateTime};

    let config = Config::default();
    let store = Store {
        index: calres::store::EventIndex::new(),
        config,
    };
    let mut app = App::new(store);

    let today = Local::now().date_naive();
    let now = Local::now().time();

    let (past_start, near_start, dur) = if now.hour() >= 23 {
        (now - Duration::hours(5), now - Duration::minutes(5), Duration::minutes(2))
    } else if now.hour() < 2 {
        (now + Duration::hours(5), now + Duration::minutes(5), Duration::minutes(30))
    } else {
        (now - Duration::hours(2), now + Duration::minutes(10), Duration::hours(1))
    };

    let past_ev = Event::new(
        "past".to_string(),
        "default".to_string(),
        "Past Event".to_string(),
        NaiveDateTime::new(today, past_start),
        NaiveDateTime::new(today, past_start + dur),
    );

    let near_ev = Event::new(
        "near".to_string(),
        "default".to_string(),
        "Nearest Event".to_string(),
        NaiveDateTime::new(today, near_start),
        NaiveDateTime::new(today, near_start + dur),
    );

    app.store.index.insert(past_ev);
    app.store.index.insert(near_ev);

    // Set selected date far in the future
    app.selected_date = today + Duration::days(30);
    app.selected_event_uid = None;

    // Jump today
    app.jump_today();

    assert_eq!(app.selected_date, today);
    assert_eq!(app.selected_event_uid, Some("near".to_string()));
}

#[test]
fn test_add_modal_defaults_and_time_sync() {
    use calres::tui::app::ModalState;
    use calres::tui::events::handle_key;
    use chrono::{Duration, NaiveTime};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    let config = Config::default();
    let store = Store {
        index: calres::store::EventIndex::new(),
        config,
    };
    let mut app = App::new(store);

    app.open_add_modal();

    if let ModalState::AddEvent {
        time_str,
        end_time_str,
        duration_str,
        active_field,
        field_pristine,
        ..
    } = &app.modal
    {
        assert_eq!(*active_field, 0);
        assert_eq!(*duration_str, "60m");
        assert!(*field_pristine);

        // Verify start time + 60m == end_time
        let start = NaiveTime::parse_from_str(time_str, "%H:%M").unwrap();
        let end = NaiveTime::parse_from_str(end_time_str, "%H:%M").unwrap();
        let expected_end = start + Duration::minutes(60);
        assert_eq!(end, expected_end);
    } else {
        panic!("Expected ModalState::AddEvent");
    }

    // Tab to Date (field 1)
    handle_key(
        &mut app,
        KeyEvent::new(KeyCode::Tab, KeyModifiers::empty()),
    );
    // Tab to Start Time (field 2)
    handle_key(
        &mut app,
        KeyEvent::new(KeyCode::Tab, KeyModifiers::empty()),
    );

    if let ModalState::AddEvent {
        active_field,
        field_pristine,
        ..
    } = &app.modal
    {
        assert_eq!(*active_field, 2);
        assert!(*field_pristine);
    }

    // Typing '1' replaces default time instead of appending!
    handle_key(
        &mut app,
        KeyEvent::new(KeyCode::Char('1'), KeyModifiers::empty()),
    );
    if let ModalState::AddEvent {
        time_str,
        field_pristine,
        ..
    } = &app.modal
    {
        assert_eq!(time_str, "1");
        assert!(!*field_pristine);
    }

    // Continue typing "4:00"
    for c in "4:00".chars() {
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Char(c), KeyModifiers::empty()),
        );
    }

    // Verify time_str is 14:00 and end_time_str is auto-populated to 15:00!
    if let ModalState::AddEvent {
        time_str,
        end_time_str,
        duration_str,
        ..
    } = &app.modal
    {
        assert_eq!(time_str, "14:00");
        assert_eq!(end_time_str, "15:00");
        assert_eq!(duration_str, "60m");
    }

    // Tab to End Time (field 3)
    handle_key(
        &mut app,
        KeyEvent::new(KeyCode::Tab, KeyModifiers::empty()),
    );

    // Type "16:30" (replacing 15:00)
    for c in "16:30".chars() {
        handle_key(
            &mut app,
            KeyEvent::new(KeyCode::Char(c), KeyModifiers::empty()),
        );
    }

    // Verify duration_str is auto-populated to 150m!
    if let ModalState::AddEvent {
        time_str,
        end_time_str,
        duration_str,
        ..
    } = &app.modal
    {
        assert_eq!(time_str, "14:00");
        assert_eq!(end_time_str, "16:30");
        assert_eq!(duration_str, "150m");
    }
}

#[test]
fn test_copy_event_modal_and_c_key() {
    use calres::store::ics::Event;
    use calres::tui::app::ModalState;
    use calres::tui::events::handle_key;
    use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    let tmp_dir = std::env::temp_dir().join(format!("calres_test_{}", uuid::Uuid::new_v4()));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let mut config = Config::default();
    config.custom_data_dir = Some(tmp_dir.clone());
    let store = Store {
        index: calres::store::EventIndex::new(),
        config,
    };

    let mut app = App::new(store);
    let date1 = NaiveDate::from_ymd_opt(2026, 9, 8).unwrap();
    let date2 = NaiveDate::from_ymd_opt(2026, 9, 9).unwrap();
    let t_start = NaiveTime::from_hms_opt(14, 0, 0).unwrap();
    let t_end = NaiveTime::from_hms_opt(15, 30, 0).unwrap();
    let start = NaiveDateTime::new(date1, t_start);
    let end = NaiveDateTime::new(date1, t_end);

    let original = Event {
        uid: "orig-1".to_string(),
        calendar_id: "default".to_string(),
        summary: "Sprint Planning".to_string(),
        description: None,
        location: Some("Meeting Room A".to_string()),
        start,
        end,
        all_day: false,
        rrule: None,
        last_modified: None,
        created: None,
    };
    app.store.index.insert(original);
    app.selected_date = date1;
    app.selected_event_uid = Some("orig-1".to_string());

    // Switch selected day to date2 (e.g. tomorrow)
    app.selected_date = date2;

    // Press 'c' or 'd' key in normal mode to duplicate the event
    handle_key(&mut app, KeyEvent::new(KeyCode::Char('d'), KeyModifiers::empty()));

    // Verify DuplicateEvent modal is opened
    if let ModalState::DuplicateEvent {
        calendar_id,
        title,
        date_str,
        time_str,
        end_time_str,
        duration_str,
        location_str,
        ..
    }
    | ModalState::CopyEvent {
        calendar_id,
        title,
        date_str,
        time_str,
        end_time_str,
        duration_str,
        location_str,
        ..
    } = &app.modal
    {
        assert_eq!(calendar_id, "default");
        assert_eq!(title, "Sprint Planning");
        assert_eq!(date_str, "2026-09-09");
        assert_eq!(time_str, "14:00");
        assert_eq!(end_time_str, "15:30");
        assert_eq!(duration_str, "1h30m");
        assert_eq!(location_str, "Meeting Room A");
    } else {
        panic!("Expected ModalState::DuplicateEvent or CopyEvent");
    }

    // Press Enter to confirm duplicate
    handle_key(&mut app, KeyEvent::new(KeyCode::Enter, KeyModifiers::empty()));

    // Verify modal is closed
    assert_eq!(app.modal, ModalState::None);

    // Verify two events exist now in store
    let events_day1 = app.store.index.events_for_date(date1);
    assert_eq!(events_day1.len(), 1);
    assert_eq!(events_day1[0].summary, "Sprint Planning");
    assert_eq!(events_day1[0].uid, "orig-1");

    let events_day2 = app.store.index.events_for_date(date2);
    assert_eq!(events_day2.len(), 1);
    assert_eq!(events_day2[0].summary, "Sprint Planning");
    assert_ne!(events_day2[0].uid, "orig-1"); // brand new UID
    assert_eq!(events_day2[0].start, NaiveDateTime::new(date2, t_start));
    assert_eq!(events_day2[0].end, NaiveDateTime::new(date2, t_end));
    assert_eq!(events_day2[0].location, Some("Meeting Room A".to_string()));

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_yank_and_paste_with_hourly_movement() {
    use calres::store::ics::Event;
    use calres::tui::events::handle_key;
    use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    let tmp_dir = std::env::temp_dir().join(format!("calres_test_{}", uuid::Uuid::new_v4()));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let mut config = Config::default();
    config.custom_data_dir = Some(tmp_dir.clone());
    let store = Store {
        index: calres::store::EventIndex::new(),
        config,
    };

    let mut app = App::new(store);
    let date_mon = NaiveDate::from_ymd_opt(2026, 9, 7).unwrap(); // Monday
    let t_start = NaiveTime::from_hms_opt(10, 0, 0).unwrap();
    let t_end = NaiveTime::from_hms_opt(11, 30, 0).unwrap(); // 1h30m
    let start = NaiveDateTime::new(date_mon, t_start);
    let end = NaiveDateTime::new(date_mon, t_end);

    let original = Event {
        uid: "architecture-review".to_string(),
        calendar_id: "default".to_string(),
        summary: "Architecture Review".to_string(),
        description: None,
        location: Some("Main Hall".to_string()),
        start,
        end,
        all_day: false,
        rrule: None,
        last_modified: None,
        created: None,
    };
    app.store.index.insert(original);
    app.selected_date = date_mon;
    app.selected_event_uid = Some("architecture-review".to_string());

    // 1. Press 'y' to Yank the event
    handle_key(&mut app, KeyEvent::new(KeyCode::Char('y'), KeyModifiers::empty()));
    assert!(app.is_yank_mode(), "App should be in Yank Mode after pressing 'y'");
    assert_eq!(app.paste_cursor_time, Some(t_start));
    assert_eq!(
        app.yanked_event.as_ref().map(|e| e.summary.as_str()),
        Some("Architecture Review")
    );

    // 2. Press 'j' twice: move down by 2 hours (10:00 -> 11:00 -> 12:00)
    handle_key(&mut app, KeyEvent::new(KeyCode::Char('j'), KeyModifiers::empty()));
    assert_eq!(app.paste_cursor_time, Some(NaiveTime::from_hms_opt(11, 0, 0).unwrap()));
    handle_key(&mut app, KeyEvent::new(KeyCode::Char('j'), KeyModifiers::empty()));
    assert_eq!(app.paste_cursor_time, Some(NaiveTime::from_hms_opt(12, 0, 0).unwrap()));

    // 3. Press 'k' once: move up by 1 hour (12:00 -> 11:00)
    handle_key(&mut app, KeyEvent::new(KeyCode::Char('k'), KeyModifiers::empty()));
    assert_eq!(app.paste_cursor_time, Some(NaiveTime::from_hms_opt(11, 0, 0).unwrap()));

    // 4. Press 'l' twice: move 2 days forward (Monday -> Tuesday -> Wednesday, 2026-09-09)
    handle_key(&mut app, KeyEvent::new(KeyCode::Char('l'), KeyModifiers::empty()));
    handle_key(&mut app, KeyEvent::new(KeyCode::Char('l'), KeyModifiers::empty()));
    let date_wed = NaiveDate::from_ymd_opt(2026, 9, 9).unwrap();
    assert_eq!(app.selected_date, date_wed);

    // 5. Press 'p' to Paste
    handle_key(&mut app, KeyEvent::new(KeyCode::Char('p'), KeyModifiers::empty()));
    assert!(!app.is_yank_mode(), "App should exit Yank Mode after pasting");

    // 6. Verify original event on Monday is still there
    let mon_events = app.store.index.events_for_date(date_mon);
    assert_eq!(mon_events.len(), 1);
    assert_eq!(mon_events[0].uid, "architecture-review");

    // 7. Verify pasted event on Wednesday from 11:00 to 12:30 (1h30m duration preserved)
    let wed_events = app.store.index.events_for_date(date_wed);
    assert_eq!(wed_events.len(), 1);
    let pasted = wed_events[0];
    assert_eq!(pasted.summary, "Architecture Review");
    assert_eq!(pasted.location, Some("Main Hall".to_string()));
    assert_ne!(pasted.uid, "architecture-review");
    assert_eq!(pasted.start, NaiveDateTime::new(date_wed, NaiveTime::from_hms_opt(11, 0, 0).unwrap()));
    assert_eq!(pasted.end, NaiveDateTime::new(date_wed, NaiveTime::from_hms_opt(12, 30, 0).unwrap()));

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_x_delete_and_d_duplicate_keys() {
    use calres::store::ics::Event;
    use calres::tui::app::ModalState;
    use calres::tui::events::handle_key;
    use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    let tmp_dir = std::env::temp_dir().join(format!("calres_test_{}", uuid::Uuid::new_v4()));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let mut config = Config::default();
    config.custom_data_dir = Some(tmp_dir.clone());
    let store = Store {
        index: calres::store::EventIndex::new(),
        config,
    };

    let mut app = App::new(store);
    let date = NaiveDate::from_ymd_opt(2026, 9, 8).unwrap();
    let start = NaiveDateTime::new(date, NaiveTime::from_hms_opt(9, 0, 0).unwrap());
    let end = NaiveDateTime::new(date, NaiveTime::from_hms_opt(10, 0, 0).unwrap());

    let ev = Event {
        uid: "test-delete".to_string(),
        calendar_id: "default".to_string(),
        summary: "Delete Target".to_string(),
        description: None,
        location: None,
        start,
        end,
        all_day: false,
        rrule: None,
        last_modified: None,
        created: None,
    };
    app.store.index.insert(ev);
    app.selected_date = date;
    app.selected_event_uid = Some("test-delete".to_string());

    // Press 'x' to trigger delete confirmation
    handle_key(&mut app, KeyEvent::new(KeyCode::Char('x'), KeyModifiers::empty()));
    assert!(matches!(app.modal, ModalState::DeleteConfirm { .. }));

    // Cancel deletion with Esc
    handle_key(&mut app, KeyEvent::new(KeyCode::Esc, KeyModifiers::empty()));
    assert_eq!(app.modal, ModalState::None);

    // Press 'd' to trigger duplicate modal
    handle_key(&mut app, KeyEvent::new(KeyCode::Char('d'), KeyModifiers::empty()));
    assert!(matches!(app.modal, ModalState::DuplicateEvent { .. } | ModalState::CopyEvent { .. }));

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_r_key_triggers_sync() {
    use calres::tui::events::handle_key;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    let tmp_dir = std::env::temp_dir().join(format!("calres_test_{}", uuid::Uuid::new_v4()));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let mut config = Config::default();
    config.custom_data_dir = Some(tmp_dir.clone());
    let store = Store {
        index: calres::store::EventIndex::new(),
        config,
    };

    let mut app = App::new(store);
    assert!(!app.is_syncing);

    // Press 'r' to trigger sync
    handle_key(&mut app, KeyEvent::new(KeyCode::Char('r'), KeyModifiers::empty()));
    assert!(app.is_syncing);
    assert!(app.sync_rx.is_some());

    let _ = std::fs::remove_dir_all(&tmp_dir);
}




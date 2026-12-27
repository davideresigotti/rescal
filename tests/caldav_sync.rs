//! End-to-end CalDAV sync against an in-process fake server.

mod common;

use chrono::{Duration, Local, NaiveDateTime};
use common::{Dav, PERSONAL, SHARED, TempRoot, dav_handler, ics, serve};
use rescal::config::{CaldavAccount, CalendarKind, Config};
use rescal::store::{Event, Store};
use rescal::sync::{self, caldav, http::Http, secrets};
use std::sync::{Arc, Mutex};

const USER: &str = "alex";
const PASS: &str = "app-password-1";

struct Fixture {
    tmp: TempRoot,
    dav: Arc<Mutex<Dav>>,
}

impl Fixture {
    /// A fake server plus a rescal config with the account registered the
    /// way `rescal login caldav` does it.
    fn new() -> Self {
        let dav = Arc::new(Mutex::new(Dav {
            username: USER.into(),
            password: PASS.into(),
            ..Default::default()
        }));
        let url = serve(dav_handler(dav.clone()));
        let tmp = TempRoot::new("caldav");
        let client = caldav::DavClient::new(Http::new(), USER, PASS);
        let found = caldav::discover(&client, &url).unwrap();
        let mut config = Config::load(&tmp.paths).unwrap();
        config.caldav_accounts.push(CaldavAccount {
            id: "home".into(),
            url,
            username: USER.into(),
        });
        config.merge_discovered(CalendarKind::Caldav, Some("home"), &found);
        config.save(&tmp.paths).unwrap();
        secrets::set_caldav_password(&tmp.paths, "home", PASS).unwrap();
        Self { tmp, dav }
    }

    fn store(&self) -> Store {
        Store::open(self.tmp.paths.clone()).unwrap()
    }

    fn sync(&self) -> sync::Outcome {
        let reports = sync::sync_all(&self.tmp.paths, |_| {}).unwrap();
        let mut total = sync::Outcome::default();
        for r in reports {
            let o = r
                .result
                .unwrap_or_else(|e| panic!("{} failed: {}", r.calendar_id, e));
            assert!(o.errors.is_empty(), "{:?}", o.errors);
            total.pulled += o.pulled;
            total.pushed += o.pushed;
            total.deleted_local += o.deleted_local;
            total.deleted_remote += o.deleted_remote;
            total.conflicts += o.conflicts;
        }
        total
    }

    fn server_body(&self, path_suffix: &str) -> Option<String> {
        let dav = self.dav.lock().unwrap();
        dav.resources
            .iter()
            .find(|(k, _)| k.ends_with(path_suffix))
            .map(|(_, (_, b))| b.clone())
    }
}

fn utc_stamp(offset_days: i64) -> String {
    (chrono::Utc::now() + Duration::days(offset_days))
        .format("%Y%m%dT%H%M%SZ")
        .to_string()
}

fn tomorrow_at(h: u32) -> NaiveDateTime {
    (Local::now().date_naive() + Duration::days(1))
        .and_hms_opt(h, 0, 0)
        .unwrap()
}

#[test]
fn discovery_follows_well_known_and_filters_calendars() {
    let fx = Fixture::new();
    let config = Config::load(&fx.tmp.paths).unwrap();
    let personal = config
        .calendar("personal")
        .expect("personal calendar registered");
    assert_eq!(personal.kind, CalendarKind::Caldav);
    assert_eq!(personal.account.as_deref(), Some("home"));
    assert!(personal.url.as_deref().unwrap().ends_with(PERSONAL));
    assert!(!personal.read_only);
    assert_eq!(personal.color, "#33aa55");
    let shared = config
        .calendar("team-friends")
        .expect("shared calendar registered");
    assert!(shared.read_only);
    assert_eq!(shared.name, "Team & Friends");
    assert!(
        config.calendar("tasks").is_none(),
        "VTODO-only collections are skipped"
    );
    assert_eq!(config.default_calendar, "personal");
}

#[test]
fn wrong_password_is_reported_clearly() {
    let dav = Arc::new(Mutex::new(Dav {
        username: USER.into(),
        password: PASS.into(),
        ..Default::default()
    }));
    let url = serve(dav_handler(dav));
    let client = caldav::DavClient::new(Http::new(), USER, "wrong");
    let err = caldav::discover(&client, &url).unwrap_err();
    assert!(
        format!("{:#}", err).contains("rejected the username or password"),
        "{:#}",
        err
    );
}

#[test]
fn two_way_sync_round_trip() {
    let fx = Fixture::new();
    let start = tomorrow_at(10).format("%Y%m%dT%H%M%S").to_string();
    let end = tomorrow_at(11).format("%Y%m%dT%H%M%S").to_string();
    fx.dav.lock().unwrap().put(
        &format!("{}remote-a.ics", PERSONAL),
        &ics(
            "a@example.com",
            "Team Standup",
            &start,
            &end,
            &utc_stamp(-2),
        ),
    );

    // 1. Pull a remote event; its alarm survives locally.
    assert_eq!(fx.sync().pulled, 1);
    let mut store = fx.store();
    let a = store
        .find_by_uid("a@example.com", Some("personal"))
        .unwrap();
    let event = store.get(&a).unwrap().clone();
    assert_eq!(event.summary, "Team Standup");
    assert!(event.extra.iter().any(|l| l == "BEGIN:VALARM"));

    // 2. A local addition is uploaded immediately by push.
    let b = store
        .add(Event::new(
            "personal",
            "Hangout with Alex",
            tomorrow_at(18),
            tomorrow_at(19),
        ))
        .unwrap();
    let pushed = sync::push_calendar(&fx.tmp.paths, "personal")
        .unwrap()
        .unwrap();
    assert_eq!(pushed.pushed, 1);
    assert!(
        fx.server_body(&format!("{}.ics", b.uid))
            .unwrap()
            .contains("SUMMARY:Hangout with Alex")
    );

    // 3. A local edit reaches the server without dropping the alarm.
    store
        .modify(&a, |e| {
            e.summary = "Team Standup (moved)".into();
            true
        })
        .unwrap();
    assert_eq!(fx.sync().pushed, 1);
    let body = fx.server_body("remote-a.ics").unwrap();
    assert!(body.contains("SUMMARY:Team Standup (moved)"));
    assert!(body.contains("BEGIN:VALARM"));

    // 4. A server-side edit is pulled.
    {
        let mut dav = fx.dav.lock().unwrap();
        let path = format!("{}{}.ics", PERSONAL, b.uid);
        let new_body = dav.resources[&path]
            .1
            .replace("Hangout with Alex", "Dinner with Alex");
        dav.put(&path, &new_body);
    }
    assert_eq!(fx.sync().pulled, 1);
    store.reload().unwrap();
    assert_eq!(store.get(&b).unwrap().summary, "Dinner with Alex");

    // 5. A server-side deletion removes the local copy.
    fx.dav
        .lock()
        .unwrap()
        .resources
        .retain(|k, _| !k.ends_with("remote-a.ics"));
    assert_eq!(fx.sync().deleted_local, 1);
    store.reload().unwrap();
    assert!(store.get(&a).is_none());

    // 6. A local deletion removes the server copy.
    store.delete(&b).unwrap();
    assert_eq!(
        sync::push_calendar(&fx.tmp.paths, "personal")
            .unwrap()
            .unwrap()
            .deleted_remote,
        1
    );
    assert!(fx.server_body(&format!("{}.ics", b.uid)).is_none());

    // 7. Nothing left to do.
    let idle = fx.sync();
    assert_eq!(
        (
            idle.pulled,
            idle.pushed,
            idle.deleted_local,
            idle.deleted_remote
        ),
        (0, 0, 0, 0)
    );
}

#[test]
fn conflicts_resolve_to_the_newest_change() {
    let fx = Fixture::new();
    let (start, end) = (
        tomorrow_at(9).format("%Y%m%dT%H%M%S").to_string(),
        tomorrow_at(10).format("%Y%m%dT%H%M%S").to_string(),
    );
    let path = format!("{}c.ics", PERSONAL);
    fx.dav.lock().unwrap().put(
        &path,
        &ics("c@example.com", "Original", &start, &end, &utc_stamp(-5)),
    );
    fx.sync();
    let mut store = fx.store();
    let id = store.find_by_uid("c@example.com", None).unwrap();

    // Local edit now vs. remote edit stamped in the past → local wins.
    store
        .modify(&id, |e| {
            e.summary = "Local wins".into();
            true
        })
        .unwrap();
    fx.dav.lock().unwrap().put(
        &path,
        &ics(
            "c@example.com",
            "Stale remote",
            &start,
            &end,
            &utc_stamp(-1),
        ),
    );
    let o = fx.sync();
    assert_eq!((o.conflicts, o.pushed), (1, 1));
    assert!(fx.server_body("c.ics").unwrap().contains("Local wins"));

    // Local edit now vs. remote edit stamped later → remote wins.
    store.reload().unwrap();
    store
        .modify(&id, |e| {
            e.summary = "Local loses".into();
            true
        })
        .unwrap();
    fx.dav.lock().unwrap().put(
        &path,
        &ics("c@example.com", "Remote wins", &start, &end, &utc_stamp(1)),
    );
    let o = fx.sync();
    assert_eq!((o.conflicts, o.pulled), (1, 1));
    store.reload().unwrap();
    assert_eq!(store.get(&id).unwrap().summary, "Remote wins");
}

#[test]
fn read_only_calendars_are_pulled_but_never_written() {
    let fx = Fixture::new();
    let (start, end) = (
        tomorrow_at(12).format("%Y%m%dT%H%M%S").to_string(),
        tomorrow_at(13).format("%Y%m%dT%H%M%S").to_string(),
    );
    fx.dav.lock().unwrap().put(
        &format!("{}s.ics", SHARED),
        &ics(
            "s@example.com",
            "Shared Lunch",
            &start,
            &end,
            &utc_stamp(-1),
        ),
    );
    fx.sync();
    let mut store = fx.store();
    let id = store
        .find_by_uid("s@example.com", Some("team-friends"))
        .unwrap();
    assert!(
        store
            .modify(&id, |e| {
                e.summary = "x".into();
                true
            })
            .is_err()
    );
    assert!(
        store
            .add(Event::new(
                "team-friends",
                "Nope",
                tomorrow_at(1),
                tomorrow_at(2)
            ))
            .is_err()
    );
    assert!(
        !fx.dav
            .lock()
            .unwrap()
            .requests
            .iter()
            .any(|r| r.starts_with("PUT"))
    );
}

#[test]
fn bad_stored_password_fails_cleanly() {
    let fx = Fixture::new();
    secrets::set_caldav_password(&fx.tmp.paths, "home", "revoked").unwrap();
    let reports = sync::sync_all(&fx.tmp.paths, |_| {}).unwrap();
    assert!(!reports.is_empty());
    for r in reports {
        let err = r.result.unwrap_err();
        assert!(err.contains("rescal login caldav"), "{}", err);
    }
}

#[test]
fn offline_changes_are_kept_and_uploaded_later() {
    let fx = Fixture::new();
    let mut config = Config::load(&fx.tmp.paths).unwrap();
    let real_url = config.calendar("personal").unwrap().url.clone().unwrap();
    // Point the calendar at a closed port to simulate being offline.
    config
        .calendars
        .iter_mut()
        .find(|c| c.id == "personal")
        .unwrap()
        .url = Some("http://127.0.0.1:9/cal/".into());
    config.save(&fx.tmp.paths).unwrap();

    let mut store = fx.store();
    let id = store
        .add(Event::new(
            "personal",
            "Offline idea",
            tomorrow_at(8),
            tomorrow_at(9),
        ))
        .unwrap();
    assert!(sync::push_calendar(&fx.tmp.paths, "personal").is_err());
    assert!(
        store.get(&id).is_some(),
        "local event is kept while offline"
    );

    config
        .calendars
        .iter_mut()
        .find(|c| c.id == "personal")
        .unwrap()
        .url = Some(real_url);
    config.save(&fx.tmp.paths).unwrap();
    assert_eq!(fx.sync().pushed, 1);
    assert!(fx.server_body(&format!("{}.ics", id.uid)).is_some());
}

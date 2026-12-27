//! Google Calendar provider + sync engine against an in-process fake API.

mod common;

use chrono::{Duration, Local, Utc};
use common::{Reply, Request, TempRoot, serve};
use rescal::config::{CalendarConfig, CalendarKind};
use rescal::error::CalendarError;
use rescal::store::{CalendarObject, Event, Store, write_object};
use rescal::sync::engine::{self, Outcome};
use rescal::sync::google::{GoogleApi, GoogleCalendar};
use rescal::sync::http::Http;
use rescal::sync::oauth::GoogleAuth;
use rescal::sync::secrets::GoogleCredentials;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Google {
    events: BTreeMap<String, Value>,
    counter: u64,
    token: String,
    refreshes: usize,
    requests: Vec<String>,
}

impl Google {
    fn insert(&mut self, id: &str, mut event: Value) -> Value {
        self.counter += 1;
        event["id"] = json!(id);
        event["etag"] = json!(format!("\"{}\"", self.counter));
        event["updated"] = json!(Utc::now().to_rfc3339());
        event["status"] = event.get("status").cloned().unwrap_or(json!("confirmed"));
        self.events.insert(id.to_string(), event.clone());
        event
    }
}

fn handler(state: Arc<Mutex<Google>>) -> common::Handler {
    Arc::new(move |req: &Request| {
        let mut g = state.lock().unwrap();
        g.requests.push(format!("{} {}", req.method, req.path()));
        if req.path() == "/token" {
            if req.body.contains("refresh_token=revoked") {
                return Reply::new(
                    400,
                    r#"{"error":"invalid_grant","error_description":"Token has been expired or revoked."}"#,
                );
            }
            g.refreshes += 1;
            g.token = format!("tok-{}", g.refreshes);
            return Reply::new(
                200,
                json!({"access_token": g.token, "expires_in": 3600}).to_string(),
            );
        }
        if req.header("authorization") != Some(format!("Bearer {}", g.token).as_str()) {
            return Reply::new(
                401,
                r#"{"error":{"code":401,"message":"Invalid Credentials"}}"#,
            );
        }
        let parts: Vec<&str> = req.path().trim_start_matches("/api/").split('/').collect();
        match (req.method.as_str(), parts.as_slice()) {
            ("GET", ["users", "me", "calendarList"]) => Reply::new(
                200,
                json!({"items": [{"id": "user@example.com", "summary": "user@example.com", "primary": true, "accessRole": "owner"}]})
                    .to_string(),
            ),
            ("GET", ["calendars", _, "events"]) => {
                Reply::new(200, json!({"items": g.events.values().cloned().collect::<Vec<_>>()}).to_string())
            }
            ("POST", ["calendars", _, "events"]) => {
                let id = format!("g{}", g.counter + 100);
                let body: Value = serde_json::from_str(&req.body).unwrap();
                let created = g.insert(&id, body);
                Reply::new(200, created.to_string())
            }
            ("PATCH", ["calendars", _, "events", id]) => {
                let Some(current) = g.events.get(*id).cloned() else {
                    return Reply::new(404, "{}");
                };
                if req.header("if-match").is_some_and(|m| Some(m) != current["etag"].as_str()) {
                    return Reply::new(412, "{}");
                }
                let mut merged = current;
                let patch: Value = serde_json::from_str(&req.body).unwrap();
                for (k, v) in patch.as_object().unwrap() {
                    merged[k] = v.clone();
                }
                let updated = g.insert(id, merged);
                Reply::new(200, updated.to_string())
            }
            ("DELETE", ["calendars", _, "events", id]) => match g.events.get(*id).cloned() {
                Some(mut ev) if ev["status"] != "cancelled" => {
                    ev["status"] = json!("cancelled");
                    g.insert(id, ev);
                    Reply::new(204, "")
                }
                _ => Reply::new(410, "{}"),
            },
            ("GET", ["calendars", _, "events", id]) => match g.events.get(*id) {
                Some(ev) => Reply::new(200, ev.to_string()),
                None => Reply::new(404, "{}"),
            },
            _ => Reply::new(404, "{}"),
        }
    })
}

struct Fixture {
    tmp: TempRoot,
    google: Arc<Mutex<Google>>,
    url: String,
    calendar: CalendarConfig,
    refresh_token: String,
}

impl Fixture {
    fn new() -> Self {
        let google = Arc::new(Mutex::new(Google {
            token: "valid-at-start".into(),
            ..Default::default()
        }));
        let url = serve(handler(google.clone()));
        let tmp = TempRoot::new("google");
        let calendar = CalendarConfig {
            id: "google".into(),
            name: "Google".into(),
            color: "green".into(),
            kind: CalendarKind::Google,
            url: Some("user@example.com".into()),
            account: None,
            read_only: false,
        };
        let mut config = rescal::config::Config::default();
        config.calendars.push(calendar.clone());
        config.save(&tmp.paths).unwrap();
        config.ensure_calendar_dirs(&tmp.paths).unwrap();
        Self {
            tmp,
            google,
            url,
            calendar,
            refresh_token: "refresh-1".into(),
        }
    }

    fn auth(&self, access_token: &str) -> GoogleAuth {
        let creds = GoogleCredentials {
            client_secret: Some("GOCSPX-test".into()),
            refresh_token: Some(self.refresh_token.clone()),
            access_token: Some(access_token.into()),
            expires_at: Some(Utc::now().timestamp() + 3600),
        };
        GoogleAuth::with_endpoint(
            self.tmp.paths.clone(),
            Http::new(),
            "client.apps.example.com".into(),
            creds,
            format!("{}/token", self.url),
        )
    }

    fn run(&self, push_only: bool) -> anyhow::Result<Outcome> {
        let token = self.google.lock().unwrap().token.clone();
        let mut auth = self.auth(&token);
        let http = Http::new();
        let api = GoogleApi::with_base(&http, &mut auth, &format!("{}/api", self.url));
        let mut remote = GoogleCalendar::new(api, "user@example.com");
        if push_only {
            engine::push_local(&self.tmp.paths, &self.calendar, &mut remote)
        } else {
            engine::reconcile(&self.tmp.paths, &self.calendar, &mut remote)
        }
    }

    fn store(&self) -> Store {
        Store::open(self.tmp.paths.clone()).unwrap()
    }
}

fn when(days: i64, hour: u32) -> String {
    (Local::now().date_naive() + Duration::days(days))
        .and_hms_opt(hour, 0, 0)
        .unwrap()
        .and_local_timezone(Local)
        .unwrap()
        .to_rfc3339()
}

#[test]
fn pulls_events_and_refreshes_a_rejected_token() {
    let fx = Fixture::new();
    {
        let mut g = fx.google.lock().unwrap();
        g.insert("evt1", json!({"summary": "Team Standup", "start": {"dateTime": when(1, 10)}, "end": {"dateTime": when(1, 11)}}));
        g.insert("holiday", json!({"summary": "Holiday", "start": {"date": "2026-12-25"}, "end": {"date": "2026-12-26"}}));
        g.insert("gone", json!({"status": "cancelled"}));
    }
    // The cached token is stale on the server: one 401, one silent refresh.
    let token_before = "stale-token";
    let mut auth = fx.auth(token_before);
    let http = Http::new();
    let api = GoogleApi::with_base(&http, &mut auth, &format!("{}/api", fx.url));
    let outcome = engine::reconcile(
        &fx.tmp.paths,
        &fx.calendar,
        &mut GoogleCalendar::new(api, "user@example.com"),
    )
    .unwrap();
    assert_eq!(outcome.pulled, 2);
    assert_eq!(fx.google.lock().unwrap().refreshes, 1);

    let store = fx.store();
    let standup = store.find_by_uid("evt1", Some("google")).unwrap();
    assert_eq!(store.get(&standup).unwrap().summary, "Team Standup");
    let holiday = store.find_by_uid("holiday", None).unwrap();
    assert!(store.get(&holiday).unwrap().all_day);
    assert!(store.find_by_uid("gone", None).is_err());
}

#[test]
fn local_changes_are_pushed_with_preconditions() {
    let fx = Fixture::new();
    let start = Local::now().naive_local() + Duration::days(2);
    let mut store = fx.store();
    let id = store
        .add(Event::new(
            "google",
            "Hangout with Alex",
            start,
            start + Duration::hours(1),
        ))
        .unwrap();

    let o = fx.run(true).unwrap();
    assert_eq!(o.pushed, 1);
    let remote_id = {
        let g = fx.google.lock().unwrap();
        let (rid, ev) = g.events.iter().next().unwrap();
        assert_eq!(ev["summary"], "Hangout with Alex");
        rid.clone()
    };
    // The local UID stays stable; the mapping lives in the sync state.
    assert!(store.get(&id).is_some());
    assert_eq!(fx.run(false).unwrap().changes(), 0);

    store
        .modify(&id, |e| {
            e.location = Some("Main St".into());
            true
        })
        .unwrap();
    assert_eq!(fx.run(true).unwrap().pushed, 1);
    assert_eq!(
        fx.google.lock().unwrap().events[&remote_id]["location"],
        "Main St"
    );
    assert!(
        fx.google
            .lock()
            .unwrap()
            .requests
            .iter()
            .any(|r| r.starts_with("PATCH"))
    );

    // Losing the sync state must not duplicate rescal-created events.
    std::fs::remove_dir_all(fx.tmp.paths.sync_state_dir()).unwrap();
    let o = fx.run(false).unwrap();
    assert_eq!((o.pushed, o.pulled), (0, 0), "{:?}", o);
    assert_eq!(fx.google.lock().unwrap().events.len(), 1);

    store.delete(&id).unwrap();
    assert_eq!(fx.run(true).unwrap().deleted_remote, 1);
    assert_eq!(
        fx.google.lock().unwrap().events[&remote_id]["status"],
        "cancelled"
    );
}

#[test]
fn remote_cancellation_removes_local_copy() {
    let fx = Fixture::new();
    fx.google
        .lock()
        .unwrap()
        .insert("evt9", json!({"summary": "Gym", "start": {"dateTime": when(3, 17)}, "end": {"dateTime": when(3, 18)}}));
    fx.run(false).unwrap();
    assert!(fx.store().find_by_uid("evt9", None).is_ok());
    {
        let mut g = fx.google.lock().unwrap();
        let mut ev = g.events["evt9"].clone();
        ev["status"] = json!("cancelled");
        g.insert("evt9", ev);
    }
    assert_eq!(fx.run(false).unwrap().deleted_local, 1);
    assert!(fx.store().find_by_uid("evt9", None).is_err());
}

#[test]
fn data_from_older_versions_is_adopted_without_duplicates() {
    let fx = Fixture::new();
    let start = Local::now()
        .naive_local()
        .date()
        .and_hms_opt(9, 0, 0)
        .unwrap()
        + Duration::days(5);
    fx.google.lock().unwrap().insert(
        "legacy1",
        json!({"summary": "Dentist", "start": {"dateTime": when(5, 9)}, "end": {"dateTime": when(5, 10)}}),
    );
    // Files written by rescal < 0.2: UID = Google ID, no sync state.
    let mut known = Event::new("google", "Dentist", start, start + Duration::hours(1));
    known.uid = "legacy1".into();
    known.status = Some("CONFIRMED".into());
    write_object(&fx.tmp.paths, &CalendarObject::new(known)).unwrap();
    let mut old = Event::new(
        "google",
        "Two years ago",
        start - Duration::days(730),
        start - Duration::days(730),
    );
    old.uid = "old-google-id".into();
    write_object(&fx.tmp.paths, &CalendarObject::new(old)).unwrap();

    let o = fx.run(false).unwrap();
    assert_eq!((o.pushed, o.pulled), (0, 0), "{:?}", o);
    assert!(
        !fx.google
            .lock()
            .unwrap()
            .requests
            .iter()
            .any(|r| r.starts_with("POST"))
    );
    assert!(
        fx.store().find_by_uid("old-google-id", None).is_ok(),
        "out-of-window history is kept"
    );
}

#[test]
fn revoked_refresh_token_reports_auth_expired() {
    let mut fx = Fixture::new();
    fx.refresh_token = "revoked".into();
    let err = {
        let mut auth = fx.auth("stale");
        auth.refresh().unwrap_err()
    };
    assert!(matches!(
        err.downcast_ref(),
        Some(CalendarError::AuthExpired(_))
    ));
    assert!(err.to_string().contains("rescal login google"));
}

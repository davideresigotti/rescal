//! Google Calendar API v3 provider.
//!
//! Events are listed with `singleEvents=true` over a window (180 days back,
//! 365 days ahead), so recurring series arrive as individual instances that
//! can be edited one by one. Requests carry the bearer token in a header only;
//! a 401 triggers one silent refresh and retry.

use super::engine::{Listing, RemoteCalendar, RemoteItem};
use super::http::{Http, Response, url_encode};
use super::oauth::GoogleAuth;
use crate::config::DiscoveredCalendar;
use crate::error::{CalendarError, Provider};
use crate::paths::Paths;
use crate::store::ics::{local_to_utc, utc_to_local};
use crate::store::{CalendarObject, Event};
use anyhow::{Context, Result};
use chrono::{DateTime, Duration, Local, NaiveDate, NaiveTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};

pub const API_BASE: &str = "https://www.googleapis.com/calendar/v3";
const WINDOW_PAST_DAYS: i64 = 180;
const WINDOW_FUTURE_DAYS: i64 = 365;
const EVENT_FIELDS: &str = "nextPageToken,items(id,iCalUID,recurringEventId,etag,status,summary,description,location,start,end,created,updated,recurrence)";

/// Authenticated access to the Calendar API.
pub struct GoogleApi<'a> {
    http: &'a Http,
    auth: &'a mut GoogleAuth,
    base: String,
}

impl<'a> GoogleApi<'a> {
    pub fn new(http: &'a Http, auth: &'a mut GoogleAuth) -> Self {
        Self::with_base(http, auth, API_BASE)
    }

    pub fn with_base(http: &'a Http, auth: &'a mut GoogleAuth, base: &str) -> Self {
        Self {
            http,
            auth,
            base: base.trim_end_matches('/').to_string(),
        }
    }

    fn send(
        &mut self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        if_match: Option<&str>,
    ) -> Result<Response> {
        let url = format!("{}{}", self.base, path);
        let payload = body.map(|b| b.to_string());
        let mut retried = false;
        loop {
            let token = self.auth.access_token()?;
            let bearer = format!("Bearer {}", token);
            let mut headers = vec![
                ("Authorization", bearer.as_str()),
                ("Accept", "application/json"),
            ];
            if payload.is_some() {
                headers.push(("Content-Type", "application/json"));
            }
            if let Some(etag) = if_match.filter(|e| !e.is_empty()) {
                headers.push(("If-Match", etag));
            }
            let resp = self.http.send(
                method,
                &url,
                &headers,
                payload.as_deref().map(str::as_bytes),
            )?;
            match resp.status {
                401 if !retried => {
                    retried = true;
                    self.auth.refresh()?;
                }
                401 => return Err(CalendarError::AuthExpired(Provider::Google).into()),
                404 | 410 => return Err(CalendarError::RemoteNotFound.into()),
                412 => return Err(CalendarError::RemoteChanged.into()),
                s if (200..300).contains(&s) => return Ok(resp),
                s => {
                    return Err(CalendarError::Http {
                        status: s,
                        url: super::http::redact_query(&url),
                        detail: api_error_message(&resp.body),
                    }
                    .into());
                }
            }
        }
    }

    /// Calendars of the signed-in account.
    pub fn calendar_list(&mut self) -> Result<Vec<DiscoveredCalendar>> {
        #[derive(Deserialize)]
        struct List {
            #[serde(default)]
            items: Vec<Entry>,
            #[serde(rename = "nextPageToken")]
            next: Option<String>,
        }
        #[derive(Deserialize)]
        struct Entry {
            id: String,
            summary: Option<String>,
            #[serde(rename = "summaryOverride")]
            summary_override: Option<String>,
            #[serde(default)]
            primary: bool,
            #[serde(rename = "accessRole")]
            access_role: Option<String>,
            #[serde(rename = "backgroundColor")]
            background_color: Option<String>,
        }
        let mut out = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let mut path = "/users/me/calendarList?maxResults=250".to_string();
            if let Some(token) = &page {
                path.push_str(&format!("&pageToken={}", url_encode(token)));
            }
            let list: List = serde_json::from_str(&self.send("GET", &path, None, None)?.body)
                .context("Malformed calendar list from Google")?;
            for e in list.items {
                out.push(DiscoveredCalendar {
                    name: e
                        .summary_override
                        .or(e.summary)
                        .unwrap_or_else(|| e.id.clone()),
                    read_only: matches!(
                        e.access_role.as_deref(),
                        Some("reader" | "freeBusyReader")
                    ),
                    color: e.background_color,
                    primary: e.primary,
                    remote: e.id,
                });
            }
            match list.next {
                Some(token) if !token.is_empty() => page = Some(token),
                _ => return Ok(out),
            }
        }
    }

    /// Deletes events queued by rescal versions before 0.2 (which kept an
    /// offline deletion queue instead of sync state), then removes the queue.
    pub fn flush_legacy_deletions(&mut self, paths: &Paths) -> Result<()> {
        #[derive(Deserialize)]
        struct Pending {
            #[serde(default)]
            deletions: Vec<(String, String)>,
        }
        let path = paths.state_dir.join("pending_deletions.json");
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Ok(());
        };
        let pending: Pending = serde_json::from_str(&text).unwrap_or(Pending {
            deletions: Vec::new(),
        });
        for (calendar, event) in pending.deletions {
            let target = format!(
                "/calendars/{}/events/{}",
                url_encode(&calendar),
                url_encode(&event)
            );
            match self.send("DELETE", &target, None, None) {
                Ok(_) => {}
                Err(e) if matches!(e.downcast_ref(), Some(CalendarError::RemoteNotFound)) => {}
                Err(e) => return Err(e),
            }
        }
        std::fs::remove_file(&path).ok();
        Ok(())
    }
}

/// Extracts `error.message` from a Google error body.
fn api_error_message(body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
        .unwrap_or_else(|| "request failed".to_string())
}

/// One Google calendar as a sync target.
pub struct GoogleCalendar<'a> {
    api: GoogleApi<'a>,
    calendar: String,
}

impl<'a> GoogleCalendar<'a> {
    pub fn new(api: GoogleApi<'a>, google_calendar_id: &str) -> Self {
        Self {
            api,
            calendar: google_calendar_id.to_string(),
        }
    }

    fn events_path(&self) -> String {
        format!("/calendars/{}/events", url_encode(&self.calendar))
    }
}

/// Local UID for a Google event ID (kept compatible with earlier rescal files).
pub fn local_uid_for(google_id: &str) -> String {
    google_id.replace('/', "_")
}

/// Local UID of an API event: the rescal UUID it was created with (sent as
/// `iCalUID`), so the mapping survives a lost sync state; otherwise the
/// Google ID. Instances of recurring series share their master's `iCalUID`
/// and always use their own ID.
fn local_uid_of(v: &Value, id: &str) -> String {
    match v["iCalUID"].as_str() {
        Some(ical) if v["recurringEventId"].is_null() && uuid::Uuid::parse_str(ical).is_ok() => {
            ical.to_string()
        }
        _ => local_uid_for(id),
    }
}

fn parse_time(value: &Value) -> Option<(chrono::NaiveDateTime, bool)> {
    if let Some(dt) = value["dateTime"].as_str() {
        let parsed = DateTime::parse_from_rfc3339(dt).ok()?;
        return Some((utc_to_local(parsed.with_timezone(&Utc)), false));
    }
    let date = NaiveDate::parse_from_str(value["date"].as_str()?, "%Y-%m-%d").ok()?;
    Some((date.and_time(NaiveTime::MIN), true))
}

fn parse_stamp(value: &Value) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value.as_str()?)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(|s| s.replace("\r\n", "\n").replace('\r', "\n"))
}

/// Converts one API event into a remote item.
pub fn item_from_json(v: &Value) -> Option<RemoteItem> {
    let id = v["id"].as_str()?.to_string();
    let deleted = v["status"].as_str() == Some("cancelled");
    let updated = parse_stamp(&v["updated"]);
    let object = if deleted {
        None
    } else {
        parse_time(&v["start"]).map(|(start, all_day)| {
            let end = parse_time(&v["end"]).map_or_else(
                || {
                    if all_day {
                        start + Duration::days(1)
                    } else {
                        start + Duration::hours(1)
                    }
                },
                |(e, _)| e,
            );
            let rrule = v["recurrence"].as_array().and_then(|rules| {
                rules
                    .iter()
                    .filter_map(Value::as_str)
                    .find_map(|r| r.strip_prefix("RRULE:").map(str::to_string))
            });
            let uid = local_uid_of(v, &id);
            CalendarObject::new(Event {
                uid,
                calendar_id: String::new(),
                recurrence_id: None,
                summary: text(&v["summary"])
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "(No title)".to_string()),
                description: text(&v["description"]).filter(|s| !s.is_empty()),
                location: text(&v["location"]).filter(|s| !s.is_empty()),
                start,
                end: end.max(start),
                all_day,
                rrule,
                exdates: Vec::new(),
                status: v["status"].as_str().map(str::to_ascii_uppercase),
                tzid: None,
                last_modified: updated,
                created: parse_stamp(&v["created"]),
                extra: Vec::new(),
            })
        })
    };
    Some(RemoteItem {
        remote_id: id,
        etag: v["etag"].as_str().unwrap_or_default().to_string(),
        deleted,
        updated,
        object,
    })
}

/// API representation of a local object (its master/primary component).
pub fn event_json(object: &CalendarObject, for_update: bool) -> Value {
    let e = object.primary();
    let when = |dt: chrono::NaiveDateTime| {
        if e.all_day {
            json!({ "date": dt.format("%Y-%m-%d").to_string() })
        } else {
            json!({ "dateTime": local_to_utc(dt).with_timezone(&Local).to_rfc3339() })
        }
    };
    let mut body = json!({
        "summary": e.summary,
        "start": when(e.start),
        "end": when(e.end),
    });
    // On PATCH, empty strings clear fields that were removed locally.
    for (key, value) in [("description", &e.description), ("location", &e.location)] {
        match value {
            Some(v) => body[key] = json!(v),
            None if for_update => body[key] = json!(""),
            None => {}
        }
    }
    if let Some(rule) = &e.rrule {
        body["recurrence"] = json!([format!("RRULE:{}", rule)]);
    }
    if !for_update && uuid::Uuid::parse_str(&object.uid).is_ok() {
        body["iCalUID"] = json!(object.uid);
    }
    body
}

#[derive(Deserialize)]
struct Written {
    id: String,
    #[serde(default)]
    etag: String,
}

impl RemoteCalendar for GoogleCalendar<'_> {
    fn list(&mut self) -> Result<Listing> {
        let now = Utc::now();
        let (min, max) = (
            now - Duration::days(WINDOW_PAST_DAYS),
            now + Duration::days(WINDOW_FUTURE_DAYS),
        );
        let mut items = Vec::new();
        let mut page: Option<String> = None;
        loop {
            let mut path = format!(
                "{}?singleEvents=true&showDeleted=true&maxResults=2500&timeMin={}&timeMax={}&fields={}",
                self.events_path(),
                url_encode(&min.to_rfc3339()),
                url_encode(&max.to_rfc3339()),
                url_encode(EVENT_FIELDS)
            );
            if let Some(token) = &page {
                path.push_str(&format!("&pageToken={}", url_encode(token)));
            }
            let body: Value = serde_json::from_str(&self.api.send("GET", &path, None, None)?.body)
                .context("Malformed event list from Google")?;
            if let Some(list) = body["items"].as_array() {
                items.extend(list.iter().filter_map(item_from_json));
            }
            match body["nextPageToken"].as_str() {
                Some(token) if !token.is_empty() => page = Some(token.to_string()),
                _ => break,
            }
        }
        Ok(Listing {
            items,
            window: Some((utc_to_local(min), utc_to_local(max))),
        })
    }

    fn fetch(&mut self, remote_ids: &[String]) -> Result<Vec<RemoteItem>> {
        let mut out = Vec::new();
        for id in remote_ids {
            let path = format!("{}/{}", self.events_path(), url_encode(id));
            match self.api.send("GET", &path, None, None) {
                Ok(resp) => {
                    let v: Value =
                        serde_json::from_str(&resp.body).context("Malformed event from Google")?;
                    out.extend(item_from_json(&v));
                }
                Err(e) if matches!(e.downcast_ref(), Some(CalendarError::RemoteNotFound)) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(out)
    }

    fn create(&mut self, object: &CalendarObject) -> Result<(String, String)> {
        let mut body = event_json(object, false);
        let resp = match self
            .api
            .send("POST", &self.events_path(), Some(&body), None)
        {
            // The iCalUID is still taken (e.g. by a cancelled copy): create without it.
            Err(e)
                if matches!(
                    e.downcast_ref(),
                    Some(CalendarError::Http { status: 409, .. })
                ) =>
            {
                body.as_object_mut().map(|o| o.remove("iCalUID"));
                self.api
                    .send("POST", &self.events_path(), Some(&body), None)?
            }
            other => other?,
        };
        let w: Written =
            serde_json::from_str(&resp.body).context("Malformed create response from Google")?;
        Ok((w.id, w.etag))
    }

    fn update(&mut self, remote_id: &str, etag: &str, object: &CalendarObject) -> Result<String> {
        let path = format!("{}/{}", self.events_path(), url_encode(remote_id));
        let resp = self
            .api
            .send("PATCH", &path, Some(&event_json(object, true)), Some(etag))?;
        let w: Written =
            serde_json::from_str(&resp.body).context("Malformed update response from Google")?;
        Ok(w.etag)
    }

    fn delete(&mut self, remote_id: &str, etag: &str) -> Result<()> {
        let path = format!("{}/{}", self.events_path(), url_encode(remote_id));
        self.api.send("DELETE", &path, None, Some(etag)).map(|_| ())
    }

    fn local_uid(&self, item: &RemoteItem) -> String {
        item.object
            .as_ref()
            .map_or_else(|| local_uid_for(&item.remote_id), |o| o.uid.clone())
    }

    /// Only events created by rescal (UUID UIDs) are uploaded. Files named
    /// after Google event IDs were downloaded by older versions that kept no
    /// sync state; uploading them would duplicate events outside the window.
    fn should_create_unsynced(&self, object: &CalendarObject) -> bool {
        uuid::Uuid::parse_str(&object.uid).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_event_conversion() {
        let v = json!({
            "id": "abc123_20260907T080000Z",
            "etag": "\"3\"",
            "status": "confirmed",
            "summary": "Team Standup",
            "description": "Notes\r\nline 2",
            "start": {"dateTime": "2026-09-07T10:00:00+02:00"},
            "end": {"dateTime": "2026-09-07T10:30:00+02:00"},
            "updated": "2026-09-01T10:00:00.000Z"
        });
        let item = item_from_json(&v).unwrap();
        assert_eq!(item.etag, "\"3\"");
        assert!(!item.deleted);
        let obj = item.object.unwrap();
        let e = &obj.events[0];
        assert_eq!(e.uid, "abc123_20260907T080000Z");
        assert_eq!(e.description.as_deref(), Some("Notes\nline 2"));
        assert_eq!(e.duration_minutes(), 30);
        assert_eq!(e.status.as_deref(), Some("CONFIRMED"));
        let expected = DateTime::parse_from_rfc3339("2026-09-07T10:00:00+02:00")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(local_to_utc(e.start), expected);
    }

    #[test]
    fn cancelled_and_all_day() {
        let item = item_from_json(&json!({"id": "x", "status": "cancelled"})).unwrap();
        assert!(item.deleted && item.object.is_none());
        let item = item_from_json(
            &json!({"id": "h", "start": {"date": "2026-12-25"}, "end": {"date": "2026-12-26"}}),
        )
        .unwrap();
        let obj = item.object.unwrap();
        assert!(obj.events[0].all_day);
        assert_eq!(obj.events[0].summary, "(No title)");
    }

    #[test]
    fn request_body_clears_fields_on_update() {
        let start = NaiveDate::from_ymd_opt(2026, 9, 7)
            .unwrap()
            .and_hms_opt(10, 0, 0)
            .unwrap();
        let obj = CalendarObject::new(Event::new("c", "Gym", start, start + Duration::hours(1)));
        let create = event_json(&obj, false);
        assert!(create.get("description").is_none());
        assert_eq!(event_json(&obj, true)["description"], "");
        let parsed =
            DateTime::parse_from_rfc3339(create["start"]["dateTime"].as_str().unwrap()).unwrap();
        assert_eq!(parsed.with_timezone(&Utc), local_to_utc(start));
    }
}

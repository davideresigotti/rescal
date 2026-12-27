//! Remote synchronization (AGENTS.md §3.8).
//!
//! - [`engine`]: provider-agnostic reconciliation against per-calendar state.
//! - [`google`] + [`oauth`]: Google Calendar API and browser login.
//! - [`caldav`]: self-hosted CalDAV servers.
//! - [`secrets`]: `0600` credential files; [`state`]: sync state and lock.
//!
//! Everything here is blocking and meant to run either in a headless command
//! or on a TUI worker thread — never on the render loop.

pub mod caldav;
pub mod engine;
pub mod google;
pub mod http;
pub mod oauth;
pub mod secrets;
pub mod state;

pub use engine::Outcome;

use crate::config::{CalendarConfig, CalendarKind, Config};
use crate::error::{CalendarError, Provider};
use crate::paths::Paths;
use anyhow::{Result, bail};
use http::Http;
use state::SyncLock;

/// Result of syncing one calendar.
#[derive(Debug, Clone)]
pub struct CalendarReport {
    pub calendar_id: String,
    pub name: String,
    pub result: Result<Outcome, String>,
}

fn report(cal: &CalendarConfig, result: Result<Outcome>) -> CalendarReport {
    CalendarReport {
        calendar_id: cal.id.clone(),
        name: cal.name.clone(),
        result: result.map_err(|e| format!("{:#}", e)),
    }
}

fn is_auth_error(e: &anyhow::Error) -> bool {
    matches!(
        e.downcast_ref::<CalendarError>(),
        Some(CalendarError::AuthExpired(_) | CalendarError::NotLoggedIn(_))
    )
}

fn calendars_of(config: &Config, kind: CalendarKind, account: Option<&str>) -> Vec<CalendarConfig> {
    config
        .calendars
        .iter()
        .filter(|c| {
            c.kind == kind && (kind != CalendarKind::Caldav || c.account.as_deref() == account)
        })
        .cloned()
        .collect()
}

/// Syncs every remote calendar. Calendar lists are refreshed from each
/// provider first, so calendars created on the server appear automatically.
/// `on_report` is called as each calendar finishes.
pub fn sync_all(
    paths: &Paths,
    mut on_report: impl FnMut(&CalendarReport),
) -> Result<Vec<CalendarReport>> {
    let _lock = SyncLock::acquire(paths)?;
    let mut config = Config::load(paths)?;
    let original = config.clone();
    let http = Http::new();
    let mut reports = Vec::new();
    let mut emit = |r: CalendarReport, reports: &mut Vec<CalendarReport>| {
        on_report(&r);
        reports.push(r);
    };

    // Google
    let has_google = secrets::has_google(paths)
        || config
            .calendars
            .iter()
            .any(|c| c.kind == CalendarKind::Google);
    if has_google {
        match oauth::GoogleAuth::load(paths, &mut config, http.clone()) {
            Ok(mut auth) => {
                let mut api = google::GoogleApi::new(&http, &mut auth);
                let listed = api.calendar_list();
                if listed.is_ok() {
                    api.flush_legacy_deletions(paths).ok();
                }
                match listed {
                    Ok(found) => {
                        config.merge_discovered(CalendarKind::Google, None, &found);
                    }
                    Err(e) if is_auth_error(&e) => {
                        for cal in calendars_of(&config, CalendarKind::Google, None) {
                            emit(report(&cal, Err(anyhow::anyhow!("{:#}", e))), &mut reports);
                        }
                    }
                    Err(_) => {} // Keep the configured list; per-calendar errors are reported below.
                }
                if reports.is_empty() {
                    config.ensure_calendar_dirs(paths)?;
                    let mut fatal: Option<String> = None;
                    for cal in calendars_of(&config, CalendarKind::Google, None) {
                        let result = match &fatal {
                            Some(msg) => Err(anyhow::anyhow!("{}", msg)),
                            None => {
                                let api = google::GoogleApi::new(&http, &mut auth);
                                let mut remote = google::GoogleCalendar::new(
                                    api,
                                    cal.url.as_deref().unwrap_or("primary"),
                                );
                                engine::reconcile(paths, &cal, &mut remote)
                            }
                        };
                        if let Err(e) = &result
                            && is_auth_error(e)
                        {
                            fatal = Some(format!("{:#}", e));
                        }
                        emit(report(&cal, result), &mut reports);
                    }
                }
            }
            Err(e) => {
                for cal in calendars_of(&config, CalendarKind::Google, None) {
                    emit(report(&cal, Err(anyhow::anyhow!("{:#}", e))), &mut reports);
                }
            }
        }
    }

    // CalDAV
    for account in config.caldav_accounts.clone() {
        let client = match caldav::client_for(paths, http.clone(), &account) {
            Ok(c) => c,
            Err(e) => {
                for cal in calendars_of(&config, CalendarKind::Caldav, Some(&account.id)) {
                    emit(report(&cal, Err(anyhow::anyhow!("{:#}", e))), &mut reports);
                }
                continue;
            }
        };
        if let Ok(found) = caldav::discover(&client, &account.url) {
            config.merge_discovered(CalendarKind::Caldav, Some(&account.id), &found);
            config.ensure_calendar_dirs(paths)?;
        }
        let mut fatal: Option<String> = None;
        for cal in calendars_of(&config, CalendarKind::Caldav, Some(&account.id)) {
            let result = match (&fatal, cal.url.as_deref()) {
                (Some(msg), _) => Err(anyhow::anyhow!("{}", msg)),
                (None, None) => Err(anyhow::anyhow!("calendar has no CalDAV URL in config.toml")),
                (None, Some(url)) => {
                    engine::reconcile(paths, &cal, &mut caldav::CaldavCalendar::new(&client, url))
                }
            };
            if let Err(e) = &result
                && is_auth_error(e)
            {
                fatal = Some(format!("{:#}", e));
            }
            emit(report(&cal, result), &mut reports);
        }
    }
    for cal in config.calendars.iter().filter(|c| {
        c.kind == CalendarKind::Caldav
            && c.account
                .as_deref()
                .is_none_or(|a| config.caldav_account(a).is_none())
    }) {
        emit(
            report(
                cal,
                Err(anyhow::anyhow!(
                    "no CalDAV account '{}' in config.toml",
                    cal.account.as_deref().unwrap_or("?")
                )),
            ),
            &mut reports,
        );
    }

    if config != original {
        config.save(paths)?;
    }
    Ok(reports)
}

/// Uploads pending local changes of one calendar without a full listing.
/// Returns `Ok(None)` for local calendars.
pub fn push_calendar(paths: &Paths, calendar_id: &str) -> Result<Option<Outcome>> {
    let mut config = Config::load(paths)?;
    let Some(cal) = config.calendar(calendar_id).cloned() else {
        bail!("Unknown calendar '{}'", calendar_id);
    };
    if !cal.is_remote() {
        return Ok(None);
    }
    let _lock = SyncLock::acquire(paths)?;
    let http = Http::new();
    let outcome = match cal.kind {
        CalendarKind::Local => return Ok(None),
        CalendarKind::Google => {
            let mut auth = oauth::GoogleAuth::load(paths, &mut config, http.clone())?;
            let api = google::GoogleApi::new(&http, &mut auth);
            let mut remote =
                google::GoogleCalendar::new(api, cal.url.as_deref().unwrap_or("primary"));
            engine::push_local(paths, &cal, &mut remote)?
        }
        CalendarKind::Caldav => {
            let account = cal
                .account
                .as_deref()
                .and_then(|a| config.caldav_account(a))
                .ok_or(CalendarError::NotLoggedIn(Provider::Caldav))?;
            let url = cal
                .url
                .as_deref()
                .ok_or_else(|| anyhow::anyhow!("calendar has no CalDAV URL"))?;
            let client = caldav::client_for(paths, http, account)?;
            engine::push_local(paths, &cal, &mut caldav::CaldavCalendar::new(&client, url))?
        }
    };
    Ok(Some(outcome))
}

/// True if any remote provider has stored credentials.
pub fn has_credentials(paths: &Paths) -> bool {
    secrets::has_google(paths) || secrets::load_caldav(paths).is_ok_and(|c| !c.accounts.is_empty())
}

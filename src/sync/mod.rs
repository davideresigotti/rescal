pub mod caldav;
pub mod google;

pub use caldav::CaldavClient;
pub use google::GoogleCalendarClient;

use crate::config::{CalendarConfig, CalendarType, Config};
use anyhow::Result;
use std::sync::atomic::{AtomicUsize, Ordering};

pub struct SyncEngine;

impl SyncEngine {
    pub fn sync_all(config: &mut Config) -> Result<usize> {
        Self::sync_all_impl(config, true)
    }

    /// Synchronizes all configured remote calendars without printing to stdout/stderr.
    /// Intended for background TUI sync threads.
    pub fn sync_all_quiet(config: &mut Config) -> Result<usize> {
        Self::sync_all_impl(config, false)
    }

    fn sync_all_impl(config: &mut Config, verbose: bool) -> Result<usize> {
        let has_google = config
            .calendars
            .iter()
            .any(|c| c.calendar_type == CalendarType::Google);

        if has_google
            && let Ok(google_cals) = google::fetch_calendar_list()
        {
            config.ensure_google_calendars(&google_cals);
        }

        let remote_cals: Vec<&CalendarConfig> = config
            .calendars
            .iter()
            .filter(|c| c.calendar_type != CalendarType::Local)
            .collect();

        let total = if remote_cals.is_empty() {
            0
        } else if remote_cals.len() == 1 {
            Self::sync_calendar_impl(remote_cals[0], verbose)?
        } else {
            let workers = remote_cals.len().min(4);
            let next_idx = AtomicUsize::new(0);
            let results: Vec<Result<usize>> = std::thread::scope(|s| {
                let handles: Vec<_> = (0..workers)
                    .map(|_| {
                        let next_idx = &next_idx;
                        let remote_cals = &remote_cals;
                        s.spawn(move || {
                            let mut sum = 0usize;
                            loop {
                                let i = next_idx.fetch_add(1, Ordering::Relaxed);
                                if i >= remote_cals.len() {
                                    break;
                                }
                                sum += Self::sync_calendar_impl(remote_cals[i], verbose)?;
                            }
                            Ok(sum)
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|h| {
                        h.join()
                            .unwrap_or_else(|_| Err(anyhow::anyhow!("Sync worker panicked")))
                    })
                    .collect()
            });

            let mut sum = 0usize;
            let mut first_err: Option<anyhow::Error> = None;
            for res in results {
                match res {
                    Ok(c) => sum += c,
                    Err(e) => {
                        if first_err.is_none() {
                            first_err = Some(e);
                        }
                    }
                }
            }
            if let Some(err) = first_err {
                crate::store::cache::invalidate_default_cache();
                return Err(err);
            }
            sum
        };

        crate::store::cache::invalidate_default_cache();
        Ok(total)
    }

    pub fn sync_calendar(cal: &CalendarConfig) -> Result<usize> {
        let count = Self::sync_calendar_impl(cal, true)?;
        crate::store::cache::invalidate_default_cache();
        Ok(count)
    }

    fn sync_calendar_impl(cal: &CalendarConfig, verbose: bool) -> Result<usize> {
        match cal.calendar_type {
            CalendarType::Local => Ok(0),
            CalendarType::Google => {
                let client = GoogleCalendarClient::new(cal.id.clone(), cal.auth_service.clone());
                let remote_cal_id = cal.url.as_deref().unwrap_or("primary");
                let count = client.sync_with_verbosity(remote_cal_id, cal.read_only, verbose)?;
                if verbose {
                    println!(
                        "  [✓] Calendar '{}' ({}): synchronized {} events.",
                        cal.name, cal.id, count
                    );
                }
                Ok(count)
            }
            CalendarType::Caldav => {
                let client = CaldavClient::from_config(cal)?;
                let count = client.sync_with_verbosity(cal.read_only, verbose)?;
                if verbose {
                    println!(
                        "  [✓] Calendar '{}' ({}): synchronized {} events.",
                        cal.name, cal.id, count
                    );
                }
                Ok(count)
            }
        }
    }
}

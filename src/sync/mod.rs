pub mod caldav;
pub mod google;

pub use caldav::CalDavClient;
pub use google::GoogleCalendarClient;

use crate::config::{CalendarConfig, CalendarType, Config};
use anyhow::Result;

pub struct SyncEngine;

impl SyncEngine {
    pub fn sync_all(config: &mut Config) -> Result<usize> {
        let has_google = config
            .calendars
            .iter()
            .any(|c| c.calendar_type == CalendarType::Google);

        if has_google
            && let Ok(google_cals) = google::fetch_calendar_list()
        {
            config.ensure_google_calendars(&google_cals);
        }

        let mut total = 0;
        for cal in &config.calendars {
            total += Self::sync_calendar(cal)?;
        }
        Ok(total)
    }

    pub fn sync_calendar(cal: &CalendarConfig) -> Result<usize> {
        match cal.calendar_type {
            CalendarType::Local => Ok(0),
            CalendarType::Caldav => {
                if let Some(url) = &cal.url {
                    let client = CalDavClient::new(
                        url.clone(),
                        cal.user.clone(),
                        cal.auth_service.clone(),
                    );
                    client.sync()?;
                }
                Ok(0)
            }
            CalendarType::Google => {
                let client =
                    GoogleCalendarClient::new(cal.id.clone(), cal.auth_service.clone());
                let remote_cal_id = cal.url.as_deref().unwrap_or("primary");
                let count = client.sync(remote_cal_id, cal.read_only)?;
                println!("  [✓] Calendar '{}' ({}): synchronized {} events.", cal.name, cal.id, count);
                Ok(count)
            }
        }
    }
}

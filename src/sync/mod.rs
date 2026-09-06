pub mod caldav;
pub mod google;

pub use caldav::CalDavClient;
pub use google::GoogleCalendarClient;

use crate::config::{CalendarConfig, CalendarType, Config};
use anyhow::Result;

pub struct SyncEngine;

impl SyncEngine {
    pub fn sync_all(config: &Config) -> Result<()> {
        for cal in &config.calendars {
            Self::sync_calendar(cal)?;
        }
        Ok(())
    }

    pub fn sync_calendar(cal: &CalendarConfig) -> Result<()> {
        match cal.calendar_type {
            CalendarType::Local => Ok(()),
            CalendarType::Caldav => {
                if let Some(url) = &cal.url {
                    let client = CalDavClient::new(
                        url.clone(),
                        cal.user.clone(),
                        cal.auth_service.clone(),
                    );
                    client.sync()?;
                }
                Ok(())
            }
            CalendarType::Google => {
                let client =
                    GoogleCalendarClient::new(cal.id.clone(), cal.auth_service.clone());
                let count = client.sync()?;
                println!("  [✓] Calendar '{}': synchronized {} events.", cal.name, count);
                Ok(())
            }
        }
    }
}

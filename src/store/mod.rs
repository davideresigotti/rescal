pub mod ics;
pub mod index;
pub mod query;
pub mod recurrence;

pub use ics::{Event, IcsParser};
pub use index::EventIndex;
pub use query::EventQuery;
pub use recurrence::RecurrenceRule;

use crate::config::Config;
use anyhow::{Context, Result};
use std::fs;

#[derive(Debug)]
pub struct Store {
    pub index: EventIndex,
    pub config: Config,
}

impl Store {
    pub fn load(config: Config) -> Result<Self> {
        let mut index = EventIndex::new();
        let cal_dir = Config::calendars_dir()?;

        if cal_dir.exists() {
            for entry in fs::read_dir(&cal_dir)
                .with_context(|| format!("Failed to read directory {:?}", cal_dir))?
            {
                let entry = entry?;
                let path = entry.path();
                if path.is_dir() {
                    let cal_id = entry.file_name().to_string_lossy().to_string();
                    for file_entry in fs::read_dir(&path)
                        .with_context(|| format!("Failed to read calendar directory {:?}", path))?
                    {
                        let file_entry = file_entry?;
                        let file_path = file_entry.path();
                        if file_path.extension().map(|e| e == "ics").unwrap_or(false)
                            && let Ok(event) = IcsParser::parse_file(&file_path, &cal_id)
                        {
                            index.insert(event);
                        }
                    }
                }
            }
        }

        Ok(Self { index, config })
    }

    /// Add a new event, write to disk, and insert into in-memory index.
    /// If target calendar is remote, pushes it to the provider first.
    pub fn add_event(&mut self, mut event: Event) -> Result<String> {
        let remote_cal = self
            .config
            .calendars
            .iter()
            .find(|c| c.id == event.calendar_id && c.calendar_type != crate::config::CalendarType::Local)
            .cloned();

        if let Some(cal) = remote_cal {
            match cal.calendar_type {
                crate::config::CalendarType::Google => {
                    let remote_cal_id = cal.url.as_deref().unwrap_or("primary");
                    match crate::sync::google::create_remote_event(remote_cal_id, &event) {
                        Ok((remote_id, remote_updated)) => {
                            event.uid = remote_id;
                            event.last_modified = Some(remote_updated);
                        }
                        Err(e) => {
                            eprintln!("Warning: Failed to sync event to Google Calendar: {}", e);
                        }
                    }
                }
                crate::config::CalendarType::Caldav => {
                    match crate::sync::caldav::CaldavClient::from_config(&cal)
                        .and_then(|client| client.create_event(&event))
                    {
                        Ok((_resource, remote_updated)) => {
                            event.last_modified = Some(remote_updated);
                        }
                        Err(e) => {
                            eprintln!("Warning: Failed to sync event to CalDAV: {}", e);
                        }
                    }
                }
                crate::config::CalendarType::Local => {}
            }
        }

        let cal_dir = self.config.calendar_dir(&event.calendar_id)?;
        IcsParser::write_to_file(&event, &cal_dir)?;
        let uid = event.uid.clone();
        self.index.insert(event);
        Ok(uid)
    }

    /// Update an existing event, rewrite .ics file, and update in-memory index.
    pub fn update_event(&mut self, mut event: Event) -> Result<()> {
        event.touch();
        let remote_cal = self
            .config
            .calendars
            .iter()
            .find(|c| c.id == event.calendar_id && c.calendar_type != crate::config::CalendarType::Local)
            .cloned();

        if let Some(cal) = remote_cal {
            match cal.calendar_type {
                crate::config::CalendarType::Google => {
                    let remote_cal_id = cal.url.as_deref().unwrap_or("primary");
                    if let Ok(updated_time) =
                        crate::sync::google::update_remote_event(remote_cal_id, &event)
                    {
                        event.last_modified = Some(updated_time);
                    }
                }
                crate::config::CalendarType::Caldav => {
                    if let Err(e) = crate::sync::caldav::CaldavClient::from_config(&cal)
                        .and_then(|client| client.update_event(&event))
                    {
                        eprintln!("Warning: Failed to update event on CalDAV: {}", e);
                    }
                }
                crate::config::CalendarType::Local => {}
            }
        }

        let cal_dir = self.config.calendar_dir(&event.calendar_id)?;
        IcsParser::write_to_file(&event, &cal_dir)?;
        self.index.insert(event);
        Ok(())
    }

    /// Delete an event by UID and calendar_id.
    pub fn delete_event(&mut self, uid: &str, calendar_id: &str) -> Result<Option<Event>> {
        let remote_cal = self
            .config
            .calendars
            .iter()
            .find(|c| c.id == calendar_id && c.calendar_type != crate::config::CalendarType::Local)
            .cloned();

        if let Some(cal) = remote_cal {
            match cal.calendar_type {
                crate::config::CalendarType::Google => {
                    let remote_cal_id = cal.url.as_deref().unwrap_or("primary");
                    if let Err(_e) = crate::sync::google::delete_remote_event(remote_cal_id, uid) {
                        let _ = crate::sync::google::record_pending_deletion(remote_cal_id, uid);
                    }
                }
                crate::config::CalendarType::Caldav => {
                    if let Err(e) = crate::sync::caldav::CaldavClient::from_config(&cal)
                        .and_then(|client| client.delete_event(uid))
                    {
                        eprintln!("Warning: Failed to delete event on CalDAV: {}", e);
                        crate::sync::caldav::queue_pending_deletion(calendar_id, uid);
                    }
                }
                crate::config::CalendarType::Local => {}
            }
        }

        let cal_dir = self.config.calendar_dir(calendar_id)?;
        IcsParser::delete_file(uid, &cal_dir)?;
        Ok(self.index.remove(uid))
    }

    /// In-place duration resize: changes DTEND by delta_minutes, writes to disk, updates index.
    /// Minimum duration 15m.
    pub fn resize_event_duration(&mut self, uid: &str, delta_minutes: i64) -> Result<bool> {
        if let Some(event) = self.index.get_mut(uid)
            && event.resize_duration(delta_minutes)
        {
            let updated = event.clone();
            let cal_dir = self.config.calendar_dir(&updated.calendar_id)?;
            IcsParser::write_to_file(&updated, &cal_dir)?;
            spawn_remote_update(&self.config, &updated);
            return Ok(true);
        }
        Ok(false)
    }

    /// In-place event shift: changes DTSTART & DTEND by delta_minutes, writes to disk, updates index.
    pub fn shift_event_time(&mut self, uid: &str, delta_minutes: i64) -> Result<bool> {
        if let Some(event) = self.index.get_mut(uid) {
            event.shift_time(delta_minutes);
            let updated = event.clone();
            let cal_dir = self.config.calendar_dir(&updated.calendar_id)?;
            IcsParser::write_to_file(&updated, &cal_dir)?;
            spawn_remote_update(&self.config, &updated);
            return Ok(true);
        }
        Ok(false)
    }

    /// In-place day shift: changes date by delta_days, writes to disk, updates index.
    pub fn shift_event_days(&mut self, uid: &str, delta_days: i64) -> Result<bool> {
        if let Some(event) = self.index.get_mut(uid) {
            event.shift_days(delta_days);
            let updated = event.clone();
            let cal_dir = self.config.calendar_dir(&updated.calendar_id)?;
            IcsParser::write_to_file(&updated, &cal_dir)?;
            spawn_remote_update(&self.config, &updated);
            return Ok(true);
        }
        Ok(false)
    }
}

fn spawn_remote_update(config: &Config, updated: &Event) {
    let Some(cal) = config
        .calendars
        .iter()
        .find(|c| c.id == updated.calendar_id && c.calendar_type != crate::config::CalendarType::Local)
        .cloned()
    else {
        return;
    };
    let ev_clone = updated.clone();
    std::thread::spawn(move || match cal.calendar_type {
        crate::config::CalendarType::Google => {
            let remote_cal_id = cal.url.clone().unwrap_or_else(|| "primary".to_string());
            let _ = crate::sync::google::update_remote_event(&remote_cal_id, &ev_clone);
        }
        crate::config::CalendarType::Caldav => {
            if let Ok(client) = crate::sync::caldav::CaldavClient::from_config(&cal) {
                let _ = client.update_event(&ev_clone);
            }
        }
        crate::config::CalendarType::Local => {}
    });
}

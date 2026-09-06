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
    pub fn add_event(&mut self, event: Event) -> Result<()> {
        let cal_dir = self.config.calendar_dir(&event.calendar_id)?;
        IcsParser::write_to_file(&event, &cal_dir)?;
        self.index.insert(event);
        Ok(())
    }

    /// Update an existing event, rewrite .ics file, and update in-memory index.
    pub fn update_event(&mut self, event: Event) -> Result<()> {
        let cal_dir = self.config.calendar_dir(&event.calendar_id)?;
        IcsParser::write_to_file(&event, &cal_dir)?;
        self.index.insert(event);
        Ok(())
    }

    /// Delete an event by UID and calendar_id.
    pub fn delete_event(&mut self, uid: &str, calendar_id: &str) -> Result<Option<Event>> {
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
            return Ok(true);
        }
        Ok(false)
    }
}

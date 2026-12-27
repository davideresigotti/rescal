pub mod cache;
pub mod ics;
pub mod index;
pub mod query;
pub mod recurrence;

pub use ics::{Event, IcsParser};
pub use index::{EventIndex, UidLookup};
pub use query::EventQuery;
pub use recurrence::RecurrenceRule;

use crate::config::Config;
use anyhow::{Context, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

const PARALLEL_LOAD_THRESHOLD: usize = 64;

#[derive(Debug)]
pub struct Store {
    pub index: EventIndex,
    pub config: Config,
    cache_dir: Option<PathBuf>,
}

impl Store {
    pub fn load(config: Config) -> Result<Self> {
        let cache_dir = if config.custom_data_dir.is_none() {
            Config::cache_dir().ok()
        } else {
            None
        };
        Self::load_internal(config, cache_dir)
    }

    /// Loads the store using an explicit cache directory (useful for isolated tests).
    pub fn load_with_cache(config: Config, cache_dir: PathBuf) -> Result<Self> {
        Self::load_internal(config, Some(cache_dir))
    }

    /// Creates a store wrapping an existing index (used in unit tests).
    pub fn from_parts(index: EventIndex, config: Config) -> Self {
        Self {
            index,
            config,
            cache_dir: None,
        }
    }

    fn load_internal(config: Config, cache_dir: Option<PathBuf>) -> Result<Self> {
        let cal_dir = config.calendars_root()?;

        if let Some(ref cdir) = cache_dir
            && let Some(cached) = cache::load_cached_index(cdir, &cal_dir)
        {
            return Ok(Self {
                index: cached,
                config,
                cache_dir,
            });
        }

        let index = load_index_from_disk(&cal_dir)?;

        if let Some(ref cdir) = cache_dir {
            cache::save_cached_index(cdir, &cal_dir, &index);
        }

        Ok(Self {
            index,
            config,
            cache_dir,
        })
    }

    fn invalidate_cache(&self) {
        if let Some(ref cdir) = self.cache_dir
            && let Ok(cal_dir) = self.config.calendars_root()
        {
            cache::invalidate_cache(cdir, &cal_dir);
        }
    }

    /// Add a new event, write to disk, and insert into in-memory index.
    /// If target calendar is remote, pushes it to the provider first.
    pub fn add_event(&mut self, mut event: Event) -> Result<String> {
        let remote_cal = self
            .config
            .calendars
            .iter()
            .find(|c| {
                c.id == event.calendar_id
                    && c.calendar_type != crate::config::CalendarType::Local
            })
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
        self.invalidate_cache();
        Ok(uid)
    }

    /// Non-blocking add for TUI mode: persists locally immediately and pushes remotely on a worker thread.
    pub fn add_event_async(
        &mut self,
        event: Event,
        google_id_tx: Option<mpsc::Sender<(String, Event)>>,
    ) -> Result<String> {
        let cal_dir = self.config.calendar_dir(&event.calendar_id)?;
        IcsParser::write_to_file(&event, &cal_dir)?;
        let uid = event.uid.clone();
        let ev_clone = event.clone();
        self.index.insert(event);
        self.invalidate_cache();

        if let Some(cal) = self.find_remote_calendar(&ev_clone.calendar_id) {
            let cache_dir = self.cache_dir.clone();
            let cal_root = self.config.calendars_root().ok();
            std::thread::spawn(move || match cal.calendar_type {
                crate::config::CalendarType::Google => {
                    let remote_cal_id = cal.url.clone().unwrap_or_else(|| "primary".to_string());
                    if let Ok((remote_id, remote_updated)) =
                        crate::sync::google::create_remote_event(&remote_cal_id, &ev_clone)
                    {
                        let old_uid = ev_clone.uid.clone();
                        let mut updated = ev_clone;
                        updated.uid = remote_id;
                        updated.last_modified = Some(remote_updated);
                        if updated.uid != old_uid {
                            let _ = IcsParser::delete_file(&old_uid, &cal_dir);
                        }
                        let _ = IcsParser::write_to_file(&updated, &cal_dir);
                        if let (Some(cdir), Some(root)) = (cache_dir, cal_root) {
                            cache::invalidate_cache(&cdir, &root);
                        }
                        if let Some(tx) = google_id_tx {
                            let _ = tx.send((old_uid, updated));
                        }
                    }
                }
                crate::config::CalendarType::Caldav => {
                    if let Ok(client) = crate::sync::caldav::CaldavClient::from_config(&cal) {
                        let _ = client.create_event(&ev_clone);
                    }
                }
                crate::config::CalendarType::Local => {}
            });
        }
        Ok(uid)
    }

    /// Update an existing event, rewrite .ics file, and update in-memory index.
    pub fn update_event(&mut self, mut event: Event) -> Result<()> {
        event.touch();
        let remote_cal = self.find_remote_calendar(&event.calendar_id);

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
        self.invalidate_cache();
        Ok(())
    }

    /// Non-blocking update for TUI mode: writes locally immediately and syncs remotely in background.
    pub fn update_event_async(&mut self, mut event: Event) -> Result<()> {
        event.touch();
        let cal_dir = self.config.calendar_dir(&event.calendar_id)?;
        IcsParser::write_to_file(&event, &cal_dir)?;
        let updated = event.clone();
        self.index.insert(event);
        self.invalidate_cache();
        spawn_remote_update(&self.config, &updated);
        Ok(())
    }

    /// Delete an event by UID and calendar_id.
    pub fn delete_event(&mut self, uid: &str, calendar_id: &str) -> Result<Option<Event>> {
        let remote_cal = self.find_remote_calendar(calendar_id);

        if let Some(cal) = remote_cal {
            match cal.calendar_type {
                crate::config::CalendarType::Google => {
                    let remote_cal_id = cal.url.as_deref().unwrap_or("primary");
                    if let Err(_e) = crate::sync::google::delete_remote_event(remote_cal_id, uid) {
                        let _ = crate::sync::google::record_pending_deletion(remote_cal_id, uid);
                    }
                }
                crate::config::CalendarType::Caldav => {
                    match crate::sync::caldav::CaldavClient::from_config(&cal) {
                        Ok(client) => {
                            if let Err(e) = client.delete_event(uid) {
                                // CaldavClient::delete_event already queued the pending deletion.
                                eprintln!("Warning: Failed to delete event on CalDAV: {}", e);
                            }
                        }
                        Err(e) => {
                            eprintln!("Warning: Failed to load CalDAV client for delete: {}", e);
                            crate::sync::caldav::queue_pending_deletion(calendar_id, uid);
                        }
                    }
                }
                crate::config::CalendarType::Local => {}
            }
        }

        let cal_dir = self.config.calendar_dir(calendar_id)?;
        IcsParser::delete_file(uid, &cal_dir)?;
        let removed = self.index.remove(uid);
        self.invalidate_cache();
        Ok(removed)
    }

    /// Non-blocking delete for TUI mode: deletes locally immediately and removes remotely in background.
    pub fn delete_event_async(&mut self, uid: &str, calendar_id: &str) -> Result<Option<Event>> {
        let cal_dir = self.config.calendar_dir(calendar_id)?;
        IcsParser::delete_file(uid, &cal_dir)?;
        let removed = self.index.remove(uid);
        self.invalidate_cache();

        if let Some(cal) = self.find_remote_calendar(calendar_id) {
            let uid_owned = uid.to_string();
            let cal_id_owned = calendar_id.to_string();
            std::thread::spawn(move || match cal.calendar_type {
                crate::config::CalendarType::Google => {
                    let remote_cal_id = cal.url.clone().unwrap_or_else(|| "primary".to_string());
                    if crate::sync::google::delete_remote_event(&remote_cal_id, &uid_owned).is_err()
                    {
                        let _ = crate::sync::google::record_pending_deletion(
                            &remote_cal_id,
                            &uid_owned,
                        );
                    }
                }
                crate::config::CalendarType::Caldav => {
                    match crate::sync::caldav::CaldavClient::from_config(&cal) {
                        Ok(client) => {
                            let _ = client.delete_event(&uid_owned);
                        }
                        Err(_) => {
                            crate::sync::caldav::queue_pending_deletion(
                                &cal_id_owned,
                                &uid_owned,
                            );
                        }
                    }
                }
                crate::config::CalendarType::Local => {}
            });
        }
        Ok(removed)
    }

    /// In-place duration resize: changes DTEND by delta_minutes, writes to disk, updates index.
    /// Minimum duration 15m.
    pub fn resize_event_duration(&mut self, uid: &str, delta_minutes: i64) -> Result<bool> {
        let updated = self.index.mutate_event(uid, |event| {
            if event.resize_duration(delta_minutes) {
                Some(event.clone())
            } else {
                None
            }
        });
        if let Some(Some(ev)) = updated {
            let cal_dir = self.config.calendar_dir(&ev.calendar_id)?;
            IcsParser::write_to_file(&ev, &cal_dir)?;
            self.invalidate_cache();
            spawn_remote_update(&self.config, &ev);
            return Ok(true);
        }
        Ok(false)
    }

    /// In-place event shift: changes DTSTART & DTEND by delta_minutes, writes to disk, updates index.
    pub fn shift_event_time(&mut self, uid: &str, delta_minutes: i64) -> Result<bool> {
        let updated = self.index.mutate_event(uid, |event| {
            event.shift_time(delta_minutes);
            event.clone()
        });
        if let Some(ev) = updated {
            let cal_dir = self.config.calendar_dir(&ev.calendar_id)?;
            IcsParser::write_to_file(&ev, &cal_dir)?;
            self.invalidate_cache();
            spawn_remote_update(&self.config, &ev);
            return Ok(true);
        }
        Ok(false)
    }

    /// In-place day shift: changes date by delta_days, writes to disk, updates index.
    pub fn shift_event_days(&mut self, uid: &str, delta_days: i64) -> Result<bool> {
        let updated = self.index.mutate_event(uid, |event| {
            event.shift_days(delta_days);
            event.clone()
        });
        if let Some(ev) = updated {
            let cal_dir = self.config.calendar_dir(&ev.calendar_id)?;
            IcsParser::write_to_file(&ev, &cal_dir)?;
            self.invalidate_cache();
            spawn_remote_update(&self.config, &ev);
            return Ok(true);
        }
        Ok(false)
    }

    fn find_remote_calendar(&self, calendar_id: &str) -> Option<crate::config::CalendarConfig> {
        self.config
            .calendars
            .iter()
            .find(|c| {
                c.id == calendar_id && c.calendar_type != crate::config::CalendarType::Local
            })
            .cloned()
    }
}

fn load_index_from_disk(cal_dir: &Path) -> Result<EventIndex> {
    if !cal_dir.exists() {
        return Ok(EventIndex::new());
    }

    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for entry in fs::read_dir(cal_dir)
        .with_context(|| format!("Failed to read directory {:?}", cal_dir))?
    {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            let cal_id = entry.file_name().to_string_lossy().into_owned();
            for file_entry in fs::read_dir(&path)
                .with_context(|| format!("Failed to read calendar directory {:?}", path))?
            {
                let file_entry = file_entry?;
                let file_path = file_entry.path();
                if file_path.extension().is_some_and(|e| e == "ics") {
                    files.push((cal_id.clone(), file_path));
                }
            }
        }
    }

    let total = files.len();
    if total == 0 {
        return Ok(EventIndex::new());
    }

    let mut index = EventIndex::with_capacity(total);
    if total < PARALLEL_LOAD_THRESHOLD {
        for (cal_id, path) in &files {
            if let Ok(event) = IcsParser::parse_file(path, cal_id) {
                index.insert(event);
            }
        }
        return Ok(index);
    }

    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
        .clamp(2, 8)
        .min(total);
    let chunk_size = total.div_ceil(workers);

    let parsed_chunks: Vec<Vec<Event>> = std::thread::scope(|s| {
        let handles: Vec<_> = files
            .chunks(chunk_size)
            .map(|chunk| {
                s.spawn(move || {
                    let mut out = Vec::with_capacity(chunk.len());
                    for (cal_id, path) in chunk {
                        if let Ok(event) = IcsParser::parse_file(path, cal_id) {
                            out.push(event);
                        }
                    }
                    out
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|h| h.join().ok())
            .collect()
    });

    for chunk in parsed_chunks {
        for ev in chunk {
            index.insert(ev);
        }
    }
    Ok(index)
}

fn spawn_remote_update(config: &Config, updated: &Event) {
    let Some(cal) = config
        .calendars
        .iter()
        .find(|c| {
            c.id == updated.calendar_id && c.calendar_type != crate::config::CalendarType::Local
        })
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

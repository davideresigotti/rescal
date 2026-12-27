//! Local, offline-first event storage (AGENTS.md §3.7).
//!
//! The store owns the `.ics` files under `$XDG_DATA_HOME/rescal/calendars/`
//! and an in-memory index over them. It never talks to the network: remote
//! providers reconcile with these files through `sync`, which detects local
//! edits by content fingerprint.

pub mod event;
pub mod ics;
pub mod index;
pub mod query;
pub mod recurrence;

pub use event::{CalendarObject, Event, EventId, Occurrence};
pub use index::EventIndex;

use crate::config::Config;
use crate::paths::{Paths, write_atomic};
use anyhow::{Context, Result, bail};
use chrono::NaiveDateTime;
use std::path::Path;

/// `(path, reason)` of calendar files that could not be parsed.
pub type Skipped = Vec<(String, String)>;

#[derive(Debug)]
pub struct Store {
    pub paths: Paths,
    pub config: Config,
    index: EventIndex,
    /// Files that could not be parsed on the last load.
    pub skipped: Skipped,
}

impl Store {
    /// Loads the configuration and every calendar from disk.
    pub fn open(paths: Paths) -> Result<Self> {
        let config = Config::load(&paths)?;
        Self::load(paths, config)
    }

    pub fn load(paths: Paths, config: Config) -> Result<Self> {
        let mut objects = Vec::new();
        let mut skipped = Vec::new();
        let root = paths.calendars_dir();
        let mut dirs = Vec::new();
        if root.exists() {
            for entry in std::fs::read_dir(&root)
                .with_context(|| format!("Failed to read {}", root.display()))?
            {
                let entry = entry?;
                if entry.file_type()?.is_dir() {
                    dirs.push((
                        entry.path(),
                        entry.file_name().to_string_lossy().to_string(),
                    ));
                }
            }
        }
        // Calendars are independent: read and parse them in parallel to keep
        // headless startup fast with many events.
        let loaded = std::thread::scope(|s| {
            let handles: Vec<_> = dirs
                .iter()
                .map(|(dir, id)| s.spawn(move || load_calendar_dir(dir, id)))
                .collect();
            handles
                .into_iter()
                .map(|h| {
                    h.join()
                        .unwrap_or_else(|_| Err(anyhow::anyhow!("calendar loader panicked")))
                })
                .collect::<Vec<_>>()
        });
        for result in loaded {
            let (found, errors) = result?;
            objects.extend(found);
            skipped.extend(errors);
        }
        Ok(Self {
            paths,
            config,
            index: EventIndex::from_objects(objects),
            skipped,
        })
    }

    /// Re-reads configuration and calendars (e.g. after a background sync).
    pub fn reload(&mut self) -> Result<()> {
        *self = Self::open(self.paths.clone())?;
        Ok(())
    }

    pub fn index(&self) -> &EventIndex {
        &self.index
    }

    pub fn get(&self, id: &EventId) -> Option<&Event> {
        self.index.get(id)
    }

    /// Fails if the calendar is unknown or read-only.
    pub fn ensure_writable(&self, calendar_id: &str) -> Result<()> {
        match self.config.calendar(calendar_id) {
            None => bail!("Unknown calendar '{}'", calendar_id),
            Some(c) if c.read_only => bail!("Calendar '{}' is read-only", c.name),
            Some(_) => Ok(()),
        }
    }

    /// Stores a new event as its own calendar object.
    pub fn add(&mut self, event: Event) -> Result<EventId> {
        self.ensure_writable(&event.calendar_id)?;
        let id = event.id();
        let object = CalendarObject::new(event);
        write_object(&self.paths, &object)?;
        self.index.insert(object);
        Ok(id)
    }

    /// Replaces the event identified by `id` with `event`. When the calendar
    /// changes, the whole object moves to the new calendar.
    pub fn update(&mut self, id: &EventId, mut event: Event) -> Result<()> {
        self.ensure_writable(&id.calendar_id)?;
        let mut object = self
            .index
            .object(&id.calendar_id, &id.uid)
            .cloned()
            .with_context(|| format!("Event '{}' not found", id.uid))?;
        event.uid = id.uid.clone();
        event.recurrence_id = id.recurrence_id;
        event.touch();

        let moving = event.calendar_id != id.calendar_id;
        if moving {
            if id.recurrence_id.is_some() {
                bail!("A single occurrence of a recurring event cannot change calendar");
            }
            self.ensure_writable(&event.calendar_id)?;
        }
        let new_calendar = event.calendar_id.clone();
        let slot = object
            .events
            .iter_mut()
            .find(|e| e.recurrence_id == id.recurrence_id)
            .context("Event component not found")?;
        *slot = event;

        if moving {
            for e in &mut object.events {
                e.calendar_id = new_calendar.clone();
            }
            let old_file = self
                .paths
                .calendar_dir(&id.calendar_id)
                .join(&object.file_name);
            object.calendar_id = new_calendar;
            write_object(&self.paths, &object)?;
            remove_file_if_exists(&old_file)?;
            self.index.remove(&id.calendar_id, &id.uid);
        } else {
            write_object(&self.paths, &object)?;
        }
        self.index.insert(object);
        Ok(())
    }

    /// Applies `change` to a stored event and persists it if `change`
    /// returns `true`. Returns the updated event.
    pub fn modify(
        &mut self,
        id: &EventId,
        change: impl FnOnce(&mut Event) -> bool,
    ) -> Result<Option<Event>> {
        let Some(mut event) = self.get(id).cloned() else {
            return Ok(None);
        };
        if !change(&mut event) {
            return Ok(None);
        }
        self.update(id, event.clone())?;
        Ok(self.get(id).cloned())
    }

    /// Applies `change` to a single occurrence. For a recurring master this
    /// detaches the occurrence at `occurrence_start` into a `RECURRENCE-ID`
    /// override so past and future occurrences stay untouched; for standalone
    /// events and existing overrides it delegates to [`Self::modify`].
    pub fn modify_occurrence(
        &mut self,
        id: &EventId,
        occurrence_start: NaiveDateTime,
        change: impl FnOnce(&mut Event) -> bool,
    ) -> Result<Option<Event>> {
        let Some(event) = self.get(id).cloned() else {
            return Ok(None);
        };
        if id.recurrence_id.is_none() && event.rrule.is_some() {
            self.ensure_writable(&id.calendar_id)?;
            let mut object = self
                .index
                .object(&id.calendar_id, &id.uid)
                .cloned()
                .with_context(|| format!("Event '{}' not found", id.uid))?;
            let mut ov = event.clone();
            ov.rrule = None;
            ov.exdates.clear();
            ov.recurrence_id = Some(occurrence_start);
            ov.start = occurrence_start;
            ov.end = occurrence_start + event.duration();
            if !change(&mut ov) {
                return Ok(None);
            }
            ov.touch();
            if let Some(slot) = object
                .events
                .iter_mut()
                .find(|e| e.recurrence_id == Some(occurrence_start))
            {
                *slot = ov.clone();
            } else {
                object.events.push(ov.clone());
                object.events.sort_by_key(|e| e.recurrence_id);
            }
            write_object(&self.paths, &object)?;
            self.index.insert(object);
            return Ok(Some(ov));
        }
        self.modify(id, change)
    }

    /// Deletes an event. Deleting a recurring master removes the whole series;
    /// deleting an override hides that single occurrence (EXDATE).
    pub fn delete(&mut self, id: &EventId) -> Result<Option<Event>> {
        self.ensure_writable(&id.calendar_id)?;
        let Some(mut object) = self.index.object(&id.calendar_id, &id.uid).cloned() else {
            return Ok(None);
        };
        let Some(pos) = object
            .events
            .iter()
            .position(|e| e.recurrence_id == id.recurrence_id)
        else {
            return Ok(None);
        };
        let removed = object.events.remove(pos);
        match (removed.recurrence_id, object.events.is_empty()) {
            (Some(rid), false) => {
                if let Some(master) = object.events.iter_mut().find(|e| e.recurrence_id.is_none()) {
                    master.exdates.push(rid);
                    master.touch();
                }
                write_object(&self.paths, &object)?;
                self.index.insert(object);
            }
            _ => {
                let file = self
                    .paths
                    .calendar_dir(&id.calendar_id)
                    .join(&object.file_name);
                remove_file_if_exists(&file)?;
                self.index.remove(&id.calendar_id, &id.uid);
            }
        }
        Ok(Some(removed))
    }

    /// Deletes a single occurrence. For a recurring master this records an
    /// `EXDATE` for `occurrence_start` so past and future occurrences stay
    /// intact; for standalone events and overrides it delegates to
    /// [`Self::delete`].
    pub fn delete_occurrence(
        &mut self,
        id: &EventId,
        occurrence_start: NaiveDateTime,
    ) -> Result<Option<Event>> {
        let Some(event) = self.get(id).cloned() else {
            return Ok(None);
        };
        if id.recurrence_id.is_none() && event.rrule.is_some() {
            self.ensure_writable(&id.calendar_id)?;
            let mut object = self
                .index
                .object(&id.calendar_id, &id.uid)
                .cloned()
                .with_context(|| format!("Event '{}' not found", id.uid))?;
            if let Some(master) = object.events.iter_mut().find(|e| e.recurrence_id.is_none()) {
                if !master.exdates.contains(&occurrence_start) {
                    master.exdates.push(occurrence_start);
                }
                master.touch();
            }
            write_object(&self.paths, &object)?;
            self.index.insert(object);
            return Ok(Some(event));
        }
        self.delete(id)
    }

    /// Resolves a full UID or a unique UID prefix, optionally within one calendar.
    pub fn find_by_uid(&self, query: &str, calendar_id: Option<&str>) -> Result<EventId> {
        let query = query.trim();
        if query.is_empty() {
            bail!("Empty UID");
        }
        let candidates: Vec<&Event> = self
            .index
            .all_events()
            .into_iter()
            .filter(|e| e.recurrence_id.is_none())
            .filter(|e| calendar_id.is_none_or(|c| e.calendar_id == c))
            .filter(|e| e.uid.starts_with(query))
            .collect();
        if let Some(exact) = candidates.iter().find(|e| e.uid == query) {
            return Ok(exact.id());
        }
        match candidates.as_slice() {
            [] => bail!("No event found with UID matching '{}'", query),
            [one] => Ok(one.id()),
            many => bail!(
                "UID prefix '{}' is ambiguous ({} matches); use more characters or -c <calendar>",
                query,
                many.len()
            ),
        }
    }

    /// Deletes every local `.ics` file in every calendar (and the sync state,
    /// so the next sync re-downloads instead of propagating deletions).
    /// Local-only: nothing is deleted on any server. Returns the file count.
    pub fn remove_all_local(paths: &Paths) -> Result<usize> {
        let files = Self::all_event_files(paths)?;
        for file in &files {
            remove_file_if_exists(file)?;
        }
        let state = paths.sync_state_dir();
        if state.exists() {
            std::fs::remove_dir_all(&state)
                .with_context(|| format!("Failed to remove {}", state.display()))?;
        }
        Ok(files.len())
    }

    pub fn all_event_files(paths: &Paths) -> Result<Vec<std::path::PathBuf>> {
        let mut files = Vec::new();
        let root = paths.calendars_dir();
        if !root.exists() {
            return Ok(files);
        }
        for cal in std::fs::read_dir(&root)? {
            let cal = cal?.path();
            if !cal.is_dir() {
                continue;
            }
            for file in std::fs::read_dir(&cal)? {
                let path = file?.path();
                if path.extension().is_some_and(|e| e == "ics") {
                    files.push(path);
                }
            }
        }
        Ok(files)
    }
}

/// Reads every calendar object of one calendar directory. Files bundling
/// several UIDs (e.g. an imported export) are split into one file per UID.
pub fn load_calendar_dir(dir: &Path, calendar_id: &str) -> Result<(Vec<CalendarObject>, Skipped)> {
    let mut objects: Vec<CalendarObject> = Vec::new();
    let mut skipped = Vec::new();
    if !dir.exists() {
        return Ok((objects, skipped));
    }
    let mut seen = std::collections::HashSet::new();
    for entry in
        std::fs::read_dir(dir).with_context(|| format!("Failed to read {}", dir.display()))?
    {
        let path = entry?.path();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if name.starts_with('.') || !name.ends_with(".ics") {
            continue;
        }
        let parsed = std::fs::read_to_string(&path)
            .map_err(anyhow::Error::from)
            .and_then(|text| ics::parse_objects(&text, calendar_id, Some(&name)));
        match parsed {
            Ok(found) => {
                let bundle = found.len() > 1;
                for obj in found {
                    if !seen.insert(obj.uid.clone()) {
                        continue;
                    }
                    if bundle {
                        write_object_to(dir, &obj)?;
                    }
                    objects.push(obj);
                }
                if bundle {
                    remove_file_if_exists(&path)?;
                }
            }
            Err(e) => skipped.push((path.display().to_string(), format!("{:#}", e))),
        }
    }
    Ok((objects, skipped))
}

/// Writes a calendar object to its file (atomically).
pub fn write_object(paths: &Paths, object: &CalendarObject) -> Result<()> {
    write_object_to(&paths.calendar_dir(&object.calendar_id), object)
}

fn write_object_to(dir: &Path, object: &CalendarObject) -> Result<()> {
    write_atomic(
        &dir.join(&object.file_name),
        ics::serialize(object).as_bytes(),
    )
}

pub fn remove_file_if_exists(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e).with_context(|| format!("Failed to delete {}", path.display())),
    }
}

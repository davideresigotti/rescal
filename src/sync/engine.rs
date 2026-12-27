//! Provider-agnostic two-way reconciliation.
//!
//! A provider exposes a calendar as a set of remote items (ID + ETag, and the
//! event content once fetched). The engine compares three things per object:
//! the local file, the remote item, and the [`SyncState`] entry recorded at
//! the last sync. That tells it, for each side independently, whether the
//! object was created, changed, deleted, or left alone:
//!
//! | local      | remote      | action                                     |
//! |------------|-------------|--------------------------------------------|
//! | changed    | unchanged   | push update                                |
//! | unchanged  | changed     | pull                                       |
//! | changed    | changed     | conflict → newest LAST-MODIFIED wins       |
//! | deleted    | unchanged   | delete remotely                            |
//! | deleted    | changed     | pull back (remote edit wins over deletion) |
//! | unchanged  | deleted     | delete locally                             |
//! | changed    | deleted     | re-create remotely (local edit wins)       |
//! | new        | —           | create remotely                            |
//! | —          | new         | pull                                       |
//!
//! Read-only calendars never push: local changes are reverted on pull.

use super::state::{Entry, SyncState};
use crate::config::CalendarConfig;
use crate::error::CalendarError;
use crate::paths::Paths;
use crate::store::event::file_name_for_uid;
use crate::store::{CalendarObject, ics, load_calendar_dir, remove_file_if_exists, write_object};
use anyhow::Result;
use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use std::collections::HashMap;

/// One remote calendar entry.
#[derive(Debug, Clone)]
pub struct RemoteItem {
    /// Google event ID or CalDAV href.
    pub remote_id: String,
    pub etag: String,
    /// Reported as deleted/cancelled by the server.
    pub deleted: bool,
    pub updated: Option<DateTime<Utc>>,
    /// Event content; `None` until fetched (CalDAV listings carry ETags only).
    pub object: Option<CalendarObject>,
}

#[derive(Debug, Clone)]
pub struct Listing {
    pub items: Vec<RemoteItem>,
    /// Time range the listing covers; `None` means the listing is complete.
    pub window: Option<(NaiveDateTime, NaiveDateTime)>,
}

/// What a sync provider must implement for one remote calendar.
pub trait RemoteCalendar {
    fn list(&mut self) -> Result<Listing>;
    /// Returns items (with content) for the given remote IDs.
    fn fetch(&mut self, remote_ids: &[String]) -> Result<Vec<RemoteItem>>;
    /// Creates the object remotely; returns `(remote_id, etag)`.
    fn create(&mut self, object: &CalendarObject) -> Result<(String, String)>;
    /// Overwrites the remote object, conditional on `etag` where supported.
    /// Returns the new ETag.
    fn update(&mut self, remote_id: &str, etag: &str, object: &CalendarObject) -> Result<String>;
    fn delete(&mut self, remote_id: &str, etag: &str) -> Result<()>;
    /// Local UID for an item seen remotely for the first time.
    fn local_uid(&self, item: &RemoteItem) -> String;
    /// Whether a local object with no sync history should be uploaded.
    fn should_create_unsynced(&self, _object: &CalendarObject) -> bool {
        true
    }
}

/// Result of syncing one calendar.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub pulled: usize,
    pub pushed: usize,
    pub deleted_local: usize,
    pub deleted_remote: usize,
    pub conflicts: usize,
    /// Local changes not uploaded because the calendar is read-only.
    pub skipped: usize,
    /// Per-event failures that did not abort the calendar.
    pub errors: Vec<String>,
}

impl Outcome {
    pub fn changes(&self) -> usize {
        self.pulled + self.pushed + self.deleted_local + self.deleted_remote
    }

    pub fn summary(&self) -> String {
        let mut parts = vec![format!("↓{} ↑{}", self.pulled, self.pushed)];
        let deleted = self.deleted_local + self.deleted_remote;
        if deleted > 0 {
            parts.push(format!("✗{}", deleted));
        }
        if self.conflicts > 0 {
            parts.push(format!("{} conflict(s) resolved", self.conflicts));
        }
        if self.skipped > 0 {
            parts.push(format!("{} read-only change(s) not uploaded", self.skipped));
        }
        if !self.errors.is_empty() {
            parts.push(format!("{} error(s)", self.errors.len()));
        }
        parts.join(", ")
    }
}

fn kind(e: &anyhow::Error) -> Option<&CalendarError> {
    e.downcast_ref::<CalendarError>()
}

fn is_not_found(e: &anyhow::Error) -> bool {
    matches!(kind(e), Some(CalendarError::RemoteNotFound))
}

fn is_remote_changed(e: &anyhow::Error) -> bool {
    matches!(kind(e), Some(CalendarError::RemoteChanged))
}

/// Errors that make the rest of the calendar pointless (bad credentials,
/// network down) abort; anything else is recorded and the sync continues.
fn soft(e: anyhow::Error, outcome: &mut Outcome) -> Result<()> {
    match kind(&e) {
        Some(
            CalendarError::AuthExpired(_)
            | CalendarError::NotLoggedIn(_)
            | CalendarError::Network { .. },
        ) => Err(e),
        _ => {
            outcome.errors.push(format!("{:#}", e));
            Ok(())
        }
    }
}

/// True if the (Google) listing window reliably covers this object, so its
/// absence from the listing means it was deleted.
fn covered(window: Option<(NaiveDateTime, NaiveDateTime)>, object: &CalendarObject) -> bool {
    match window {
        None => true,
        Some((min, max)) => {
            let start = object.primary().start;
            start > min + Duration::days(1) && start < max - Duration::days(1)
        }
    }
}

struct Ctx<'a> {
    paths: &'a Paths,
    calendar: &'a CalendarConfig,
}

impl Ctx<'_> {
    /// Writes a remote object locally under `uid`. If `expected` is given, the
    /// file is only overwritten while it still has that fingerprint, so an
    /// edit made (e.g. in the TUI) during the sync is never clobbered.
    fn pull(
        &self,
        uid: &str,
        file_name: Option<&str>,
        item: &RemoteItem,
        expected: Option<&str>,
    ) -> Result<Option<Entry>> {
        let Some(remote) = &item.object else {
            return Ok(None);
        };
        let mut object = remote.clone();
        object.calendar_id = self.calendar.id.clone();
        object.uid = uid.to_string();
        object.file_name = file_name.map_or_else(|| file_name_for_uid(uid), str::to_string);
        for e in &mut object.events {
            e.calendar_id = self.calendar.id.clone();
            e.uid = uid.to_string();
        }

        let path = self
            .paths
            .calendar_dir(&self.calendar.id)
            .join(&object.file_name);
        if let Some(expected) = expected {
            let current = std::fs::read_to_string(&path)
                .ok()
                .and_then(|t| ics::parse_object(&t, &self.calendar.id, None).ok())
                .map(|o| o.fingerprint());
            if current.as_deref() != Some(expected) {
                return Ok(None);
            }
        }
        write_object(self.paths, &object)?;
        // Fingerprint what a later read of the file will produce.
        let text = ics::serialize(&object);
        let hash = ics::parse_object(&text, &self.calendar.id, None)?.fingerprint();
        Ok(Some(Entry {
            remote_id: item.remote_id.clone(),
            etag: item.etag.clone(),
            hash,
        }))
    }

    fn delete_local(&self, object: &CalendarObject) -> Result<()> {
        remove_file_if_exists(
            &self
                .paths
                .calendar_dir(&self.calendar.id)
                .join(&object.file_name),
        )
    }
}

fn normalized(remote: &CalendarObject, local: &CalendarObject) -> CalendarObject {
    let mut o = remote.clone();
    o.uid = local.uid.clone();
    o.calendar_id = local.calendar_id.clone();
    for e in &mut o.events {
        e.uid = local.uid.clone();
        e.calendar_id = local.calendar_id.clone();
    }
    o
}

/// Local copy wins a conflict only when it is clearly newer (2s tolerance
/// for servers that round timestamps).
fn local_is_newer(local: &CalendarObject, item: &RemoteItem) -> bool {
    let remote_time = item
        .updated
        .or_else(|| item.object.as_ref().and_then(|o| o.latest_modification()));
    match (local.latest_modification(), remote_time) {
        (Some(l), Some(r)) => l > r + Duration::seconds(2),
        (Some(_), None) => true,
        _ => false,
    }
}

fn create(
    provider: &mut dyn RemoteCalendar,
    object: &CalendarObject,
    state: &mut SyncState,
    outcome: &mut Outcome,
    ctx: &Ctx,
) -> Result<()> {
    match provider.create(object) {
        Ok((remote_id, etag)) => {
            state.entries.insert(
                object.uid.clone(),
                Entry {
                    remote_id,
                    etag,
                    hash: object.fingerprint(),
                },
            );
            outcome.pushed += 1;
            // Persist immediately: losing this entry would re-upload a duplicate.
            state.save(ctx.paths, &ctx.calendar.id)
        }
        Err(e) if is_remote_changed(&e) => Ok(()), // Already exists remotely; adopted on full sync.
        Err(e) => soft(e, outcome),
    }
}

#[allow(clippy::too_many_arguments)]
fn update(
    provider: &mut dyn RemoteCalendar,
    entry: &Entry,
    etag: &str,
    object: &CalendarObject,
    state: &mut SyncState,
    outcome: &mut Outcome,
    ctx: &Ctx,
    recreate_if_missing: bool,
) -> Result<()> {
    match provider.update(&entry.remote_id, etag, object) {
        Ok(new_etag) => {
            state.entries.insert(
                object.uid.clone(),
                Entry {
                    remote_id: entry.remote_id.clone(),
                    etag: new_etag,
                    hash: object.fingerprint(),
                },
            );
            outcome.pushed += 1;
            Ok(())
        }
        Err(e) if is_not_found(&e) && recreate_if_missing => {
            create(provider, object, state, outcome, ctx)
        }
        Err(e) if is_not_found(&e) || is_remote_changed(&e) => {
            state.entries.insert(object.uid.clone(), entry.clone());
            Ok(())
        }
        Err(e) => {
            state.entries.insert(object.uid.clone(), entry.clone());
            soft(e, outcome)
        }
    }
}

/// Full two-way sync of one calendar.
pub fn reconcile(
    paths: &Paths,
    calendar: &CalendarConfig,
    provider: &mut dyn RemoteCalendar,
) -> Result<Outcome> {
    let ctx = Ctx { paths, calendar };
    let read_only = calendar.read_only;
    let mut outcome = Outcome::default();
    let (objects, _) = load_calendar_dir(&paths.calendar_dir(&calendar.id), &calendar.id)?;
    let mut local: HashMap<String, CalendarObject> =
        objects.into_iter().map(|o| (o.uid.clone(), o)).collect();
    let mut state = SyncState::load(paths, &calendar.id)?;

    let listing = provider.list()?;
    let window = listing.window;
    let mut remote: HashMap<String, RemoteItem> = listing
        .items
        .into_iter()
        .map(|i| (i.remote_id.clone(), i))
        .collect();

    // Fetch content only for items we may need to read.
    let by_remote: HashMap<&str, &str> = state
        .entries
        .iter()
        .map(|(uid, e)| (e.remote_id.as_str(), uid.as_str()))
        .collect();
    let need: Vec<String> = remote
        .values()
        .filter(|item| !item.deleted && item.object.is_none())
        .filter(|item| match by_remote.get(item.remote_id.as_str()) {
            Some(uid) => {
                let entry = &state.entries[*uid];
                item.etag != entry.etag
                    || local
                        .get(*uid)
                        .is_none_or(|o| o.fingerprint() != entry.hash)
            }
            None => true,
        })
        .map(|item| item.remote_id.clone())
        .collect();
    if !need.is_empty() {
        for fetched in provider.fetch(&need)? {
            if let Some(slot) = remote.get_mut(&fetched.remote_id) {
                if !fetched.etag.is_empty() {
                    slot.etag = fetched.etag;
                }
                slot.updated = fetched.updated.or(slot.updated);
                slot.object = fetched.object;
            }
        }
    }

    // A. Objects with sync history.
    for (uid, entry) in std::mem::take(&mut state.entries) {
        let loc = local.remove(&uid);
        let rem = remote.remove(&entry.remote_id);
        match (loc, rem) {
            (None, None) => outcome.deleted_local += 0,
            (None, Some(item)) if item.deleted => {}
            (None, Some(item)) => {
                if item.etag != entry.etag || read_only {
                    if let Some(e) = ctx.pull(&uid, None, &item, None)? {
                        state.entries.insert(uid, e);
                        outcome.pulled += 1;
                    }
                    continue;
                }
                match provider.delete(&entry.remote_id, &entry.etag) {
                    Ok(()) => outcome.deleted_remote += 1,
                    Err(e) if is_not_found(&e) => {}
                    Err(e) if is_remote_changed(&e) => {
                        state.entries.insert(uid, entry);
                    }
                    Err(e) => {
                        state.entries.insert(uid, entry);
                        soft(e, &mut outcome)?;
                    }
                }
            }
            (Some(obj), rem) => {
                let local_changed = obj.fingerprint() != entry.hash;
                let gone = match &rem {
                    Some(item) => item.deleted,
                    None => covered(window, &obj),
                };
                if gone {
                    if local_changed && !read_only {
                        create(provider, &obj, &mut state, &mut outcome, &ctx)?;
                    } else {
                        ctx.delete_local(&obj)?;
                        outcome.deleted_local += 1;
                    }
                    continue;
                }
                let Some(item) = rem else {
                    // Outside the listing window: push edits blindly by ID.
                    if local_changed && !read_only {
                        let etag = entry.etag.clone();
                        update(
                            provider,
                            &entry,
                            &etag,
                            &obj,
                            &mut state,
                            &mut outcome,
                            &ctx,
                            true,
                        )?;
                    } else {
                        state.entries.insert(uid, entry);
                    }
                    continue;
                };
                let remote_changed = item.etag != entry.etag;
                let pull_over = |state: &mut SyncState, outcome: &mut Outcome| -> Result<()> {
                    match ctx.pull(&uid, Some(&obj.file_name), &item, Some(&obj.fingerprint()))? {
                        Some(e) => {
                            state.entries.insert(uid.clone(), e);
                            outcome.pulled += 1;
                        }
                        None => {
                            state.entries.insert(uid.clone(), entry.clone());
                        }
                    }
                    Ok(())
                };
                match (local_changed, remote_changed) {
                    (false, false) => {
                        state.entries.insert(uid, entry);
                    }
                    (true, false) if read_only => {
                        outcome.skipped += 1;
                        pull_over(&mut state, &mut outcome)?;
                    }
                    (true, false) => {
                        update(
                            provider,
                            &entry,
                            &item.etag,
                            &obj,
                            &mut state,
                            &mut outcome,
                            &ctx,
                            true,
                        )?;
                    }
                    (false, true) => pull_over(&mut state, &mut outcome)?,
                    (true, true) => {
                        outcome.conflicts += 1;
                        if !read_only && local_is_newer(&obj, &item) {
                            update(
                                provider,
                                &entry,
                                &item.etag,
                                &obj,
                                &mut state,
                                &mut outcome,
                                &ctx,
                                true,
                            )?;
                        } else {
                            pull_over(&mut state, &mut outcome)?;
                        }
                    }
                }
            }
        }
    }

    // B. Remote items without sync history.
    for (_, item) in remote {
        let uid = provider.local_uid(&item);
        if item.deleted {
            // Left over by an older rescal that tracked no state.
            if let Some(obj) = local.remove(&uid)
                && !local_is_newer(&obj, &item)
            {
                ctx.delete_local(&obj)?;
                outcome.deleted_local += 1;
            }
            continue;
        }
        match local.remove(&uid) {
            Some(obj) => {
                let Some(remote_obj) = &item.object else {
                    continue;
                };
                if normalized(remote_obj, &obj).fingerprint() == obj.fingerprint() {
                    state.entries.insert(
                        uid,
                        Entry {
                            remote_id: item.remote_id.clone(),
                            etag: item.etag.clone(),
                            hash: obj.fingerprint(),
                        },
                    );
                } else if !read_only && local_is_newer(&obj, &item) {
                    outcome.conflicts += 1;
                    let entry = Entry {
                        remote_id: item.remote_id.clone(),
                        etag: item.etag.clone(),
                        hash: String::new(),
                    };
                    update(
                        provider,
                        &entry,
                        &item.etag,
                        &obj,
                        &mut state,
                        &mut outcome,
                        &ctx,
                        false,
                    )?;
                } else if let Some(e) =
                    ctx.pull(&uid, Some(&obj.file_name), &item, Some(&obj.fingerprint()))?
                {
                    state.entries.insert(uid, e);
                    outcome.pulled += 1;
                }
            }
            None => {
                if let Some(e) = ctx.pull(&uid, None, &item, None)? {
                    state.entries.insert(uid, e);
                    outcome.pulled += 1;
                }
            }
        }
    }

    // C. Local objects never synced.
    for (_, obj) in local {
        if read_only {
            outcome.skipped += 1;
        } else if provider.should_create_unsynced(&obj) {
            create(provider, &obj, &mut state, &mut outcome, &ctx)?;
        }
    }

    state.save(paths, &calendar.id)?;
    Ok(outcome)
}

/// Uploads local changes only, without listing the remote calendar. Used
/// right after an edit so it reaches the server immediately; anything that
/// needs a decision (remote changed too, missing remotely) is left for the
/// next full [`reconcile`].
pub fn push_local(
    paths: &Paths,
    calendar: &CalendarConfig,
    provider: &mut dyn RemoteCalendar,
) -> Result<Outcome> {
    let ctx = Ctx { paths, calendar };
    let mut outcome = Outcome::default();
    if calendar.read_only {
        return Ok(outcome);
    }
    let (objects, _) = load_calendar_dir(&paths.calendar_dir(&calendar.id), &calendar.id)?;
    let mut local: HashMap<String, CalendarObject> =
        objects.into_iter().map(|o| (o.uid.clone(), o)).collect();
    let mut state = SyncState::load(paths, &calendar.id)?;

    for (uid, entry) in std::mem::take(&mut state.entries) {
        match local.remove(&uid) {
            None => match provider.delete(&entry.remote_id, &entry.etag) {
                Ok(()) => outcome.deleted_remote += 1,
                Err(e) if is_not_found(&e) => {}
                Err(e) if is_remote_changed(&e) => {
                    state.entries.insert(uid, entry);
                }
                Err(e) => {
                    state.entries.insert(uid, entry);
                    soft(e, &mut outcome)?;
                }
            },
            Some(obj) if obj.fingerprint() != entry.hash => {
                let etag = entry.etag.clone();
                update(
                    provider,
                    &entry,
                    &etag,
                    &obj,
                    &mut state,
                    &mut outcome,
                    &ctx,
                    false,
                )?;
            }
            Some(_) => {
                state.entries.insert(uid, entry);
            }
        }
    }
    for (_, obj) in local {
        if provider.should_create_unsynced(&obj) {
            create(provider, &obj, &mut state, &mut outcome, &ctx)?;
        }
    }
    state.save(paths, &calendar.id)?;
    Ok(outcome)
}

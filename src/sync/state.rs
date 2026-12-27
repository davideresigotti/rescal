//! Per-calendar sync state and the global sync lock.
//!
//! For every calendar object that has been synchronized, the state records
//! its remote identity (Google event ID or CalDAV href), the remote ETag seen
//! at that time, and the local content fingerprint. Comparing against these
//! tells the engine, without any timestamps, whether the local copy, the
//! remote copy, or both changed since the last sync — including deletions on
//! either side.

use crate::paths::{Paths, write_atomic};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::File;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct SyncState {
    /// Keyed by local UID.
    #[serde(default)]
    pub entries: BTreeMap<String, Entry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Entry {
    pub remote_id: String,
    #[serde(default)]
    pub etag: String,
    /// `CalendarObject::fingerprint()` of the local file after the last sync.
    pub hash: String,
}

fn state_path(paths: &Paths, calendar_id: &str) -> PathBuf {
    paths.sync_state_dir().join(format!("{}.json", calendar_id))
}

impl SyncState {
    pub fn load(paths: &Paths, calendar_id: &str) -> Result<Self> {
        let path = state_path(paths, calendar_id);
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text)
                .with_context(|| format!("Corrupt sync state {}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("Failed to read {}", path.display())),
        }
    }

    pub fn save(&self, paths: &Paths, calendar_id: &str) -> Result<()> {
        let json = serde_json::to_vec_pretty(self).context("Failed to serialize sync state")?;
        write_atomic(&state_path(paths, calendar_id), &json)
    }

    pub fn uid_for_remote(&self, remote_id: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(_, e)| e.remote_id == remote_id)
            .map(|(uid, _)| uid.as_str())
    }
}

/// Exclusive, process-wide sync lock (`$XDG_STATE_HOME/rescal/sync.lock`).
/// Held for the duration of a sync so a CLI command and a running TUI never
/// reconcile the same calendar concurrently. Released on drop.
pub struct SyncLock {
    _file: File,
}

impl SyncLock {
    pub fn acquire(paths: &Paths) -> Result<Self> {
        std::fs::create_dir_all(&paths.state_dir)
            .with_context(|| format!("Failed to create {}", paths.state_dir.display()))?;
        let path = paths.state_dir.join("sync.lock");
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .with_context(|| format!("Failed to open {}", path.display()))?;
        file.lock()
            .with_context(|| format!("Failed to lock {}", path.display()))?;
        Ok(Self { _file: file })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_roundtrip_and_lookup() {
        let root = std::env::temp_dir().join(format!("rescal-state-{}", uuid::Uuid::new_v4()));
        let paths = Paths::under(&root);
        assert_eq!(
            SyncState::load(&paths, "work").unwrap(),
            SyncState::default()
        );
        let mut state = SyncState::default();
        state.entries.insert(
            "uid-1".into(),
            Entry {
                remote_id: "/cal/uid-1.ics".into(),
                etag: "\"1\"".into(),
                hash: "abc".into(),
            },
        );
        state.save(&paths, "work").unwrap();
        let back = SyncState::load(&paths, "work").unwrap();
        assert_eq!(back, state);
        assert_eq!(back.uid_for_remote("/cal/uid-1.ics"), Some("uid-1"));
        let _lock = SyncLock::acquire(&paths).unwrap();
        std::fs::remove_dir_all(root).ok();
    }
}

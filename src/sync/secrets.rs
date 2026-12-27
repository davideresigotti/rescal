//! Credential storage (AGENTS.md §3.5).
//!
//! Secrets live in `0600` JSON files under `$XDG_DATA_HOME/rescal/`, never in
//! `config.toml` and never in logs:
//! - `google_credentials.json`: OAuth client secret, refresh/access token.
//! - `caldav_credentials.json`: one password (or app password) per account.

use crate::paths::{Paths, write_private};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const GOOGLE_FILE: &str = "google_credentials.json";
pub const CALDAV_FILE: &str = "caldav_credentials.json";
/// Pre-loopback Google credentials file, migrated on first use.
pub const LEGACY_GOOGLE_FILE: &str = "google_tokens.json";

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct GoogleCredentials {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access_token: Option<String>,
    /// Unix timestamp (seconds) when `access_token` expires.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct CaldavCredentials {
    #[serde(default)]
    pub accounts: BTreeMap<String, CaldavSecret>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CaldavSecret {
    pub password: String,
}

impl std::fmt::Debug for CaldavSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CaldavSecret { password: <redacted> }")
    }
}

pub fn google_path(paths: &Paths) -> PathBuf {
    paths.data_dir.join(GOOGLE_FILE)
}

pub fn legacy_google_path(paths: &Paths) -> PathBuf {
    paths.data_dir.join(LEGACY_GOOGLE_FILE)
}

pub fn caldav_path(paths: &Paths) -> PathBuf {
    paths.data_dir.join(CALDAV_FILE)
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .map(Some)
            .with_context(|| format!("Failed to parse {}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("Failed to read {}", path.display())),
    }
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let json = serde_json::to_vec_pretty(value).context("Failed to serialize credentials")?;
    write_private(path, &json)
}

fn remove(path: &Path) -> Result<bool> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e).with_context(|| format!("Failed to remove {}", path.display())),
    }
}

pub fn load_google(paths: &Paths) -> Result<Option<GoogleCredentials>> {
    read_json(&google_path(paths))
}

pub fn save_google(paths: &Paths, creds: &GoogleCredentials) -> Result<()> {
    write_json(&google_path(paths), creds)
}

/// Deletes the Google credentials (and any legacy file). Returns whether
/// anything was removed.
pub fn clear_google(paths: &Paths) -> Result<bool> {
    let current = remove(&google_path(paths))?;
    let legacy = remove(&legacy_google_path(paths))?;
    Ok(current || legacy)
}

pub fn has_google(paths: &Paths) -> bool {
    google_path(paths).exists() || legacy_google_path(paths).exists()
}

pub fn load_caldav(paths: &Paths) -> Result<CaldavCredentials> {
    Ok(read_json(&caldav_path(paths))?.unwrap_or_default())
}

pub fn caldav_password(paths: &Paths, account: &str) -> Result<Option<String>> {
    Ok(load_caldav(paths)?
        .accounts
        .remove(account)
        .map(|s| s.password))
}

pub fn set_caldav_password(paths: &Paths, account: &str, password: &str) -> Result<()> {
    let mut creds = load_caldav(paths)?;
    creds.accounts.insert(
        account.to_string(),
        CaldavSecret {
            password: password.to_string(),
        },
    );
    write_json(&caldav_path(paths), &creds)
}

/// Removes one account's password, or every CalDAV password when `account`
/// is `None`. Returns the ids that were removed.
pub fn clear_caldav(paths: &Paths, account: Option<&str>) -> Result<Vec<String>> {
    let mut creds = load_caldav(paths)?;
    let removed: Vec<String> = match account {
        Some(id) => creds
            .accounts
            .remove(id)
            .map(|_| id.to_string())
            .into_iter()
            .collect(),
        None => std::mem::take(&mut creds.accounts).into_keys().collect(),
    };
    if creds.accounts.is_empty() {
        remove(&caldav_path(paths))?;
    } else {
        write_json(&caldav_path(paths), &creds)?;
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_paths() -> (PathBuf, Paths) {
        let root = std::env::temp_dir().join(format!("rescal-secrets-{}", uuid::Uuid::new_v4()));
        let paths = Paths::under(&root);
        (root, paths)
    }

    #[test]
    fn caldav_passwords_roundtrip_and_clear() {
        let (root, paths) = temp_paths();
        set_caldav_password(&paths, "home", "app-password-1").unwrap();
        set_caldav_password(&paths, "work", "app-password-2").unwrap();
        assert_eq!(
            caldav_password(&paths, "home").unwrap().as_deref(),
            Some("app-password-1")
        );
        assert_eq!(clear_caldav(&paths, Some("home")).unwrap(), vec!["home"]);
        assert!(caldav_password(&paths, "home").unwrap().is_none());
        assert_eq!(clear_caldav(&paths, None).unwrap(), vec!["work"]);
        assert!(!caldav_path(&paths).exists());
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn google_clear_is_idempotent() {
        let (root, paths) = temp_paths();
        save_google(&paths, &GoogleCredentials::default()).unwrap();
        std::fs::write(legacy_google_path(&paths), "{}").unwrap();
        assert!(has_google(&paths));
        assert!(clear_google(&paths).unwrap());
        assert!(!clear_google(&paths).unwrap());
        assert!(!has_google(&paths));
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn debug_never_prints_passwords() {
        let secret = CaldavSecret {
            password: "hunter2".into(),
        };
        assert!(!format!("{:?}", secret).contains("hunter2"));
    }
}

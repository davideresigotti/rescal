//! XDG Base Directory resolution (AGENTS.md §3.4).
//!
//! Every on-disk location rescal touches is derived from a single [`Paths`]
//! value, so tests can point the whole application at a temporary directory
//! without mutating process-wide environment variables.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

/// Resolved XDG locations for rescal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    /// `$XDG_CONFIG_HOME/rescal/config.toml`
    pub config_file: PathBuf,
    /// `$XDG_DATA_HOME/rescal/` — calendars and `0600` credential files.
    pub data_dir: PathBuf,
    /// `$XDG_STATE_HOME/rescal/` — sync state, lock file.
    pub state_dir: PathBuf,
    /// `$XDG_CACHE_HOME/rescal/`
    pub cache_dir: PathBuf,
}

impl Paths {
    /// Resolves the real XDG directories from the environment.
    pub fn from_env() -> Result<Self> {
        let home = std::env::var_os("HOME")
            .filter(|h| !h.is_empty())
            .map(PathBuf::from)
            .context("Could not determine user home directory ($HOME is unset)")?;
        let xdg = |var: &str, fallback: &[&str]| -> PathBuf {
            let base = match std::env::var_os(var).filter(|v| !v.is_empty()) {
                Some(dir) => PathBuf::from(dir),
                None => fallback.iter().fold(home.clone(), |p, part| p.join(part)),
            };
            migrate_legacy_dir(&base);
            base.join("rescal")
        };
        Ok(Self {
            config_file: xdg("XDG_CONFIG_HOME", &[".config"]).join("config.toml"),
            data_dir: xdg("XDG_DATA_HOME", &[".local", "share"]),
            state_dir: xdg("XDG_STATE_HOME", &[".local", "state"]),
            cache_dir: xdg("XDG_CACHE_HOME", &[".cache"]),
        })
    }

    /// Lays every directory out under one root. Used by tests.
    pub fn under(root: &Path) -> Self {
        Self {
            config_file: root.join("config").join("config.toml"),
            data_dir: root.join("data"),
            state_dir: root.join("state"),
            cache_dir: root.join("cache"),
        }
    }

    /// `$XDG_DATA_HOME/rescal/calendars/`
    pub fn calendars_dir(&self) -> PathBuf {
        self.data_dir.join("calendars")
    }

    /// `$XDG_DATA_HOME/rescal/calendars/<calendar_id>/`
    pub fn calendar_dir(&self, calendar_id: &str) -> PathBuf {
        self.calendars_dir().join(calendar_id)
    }

    /// `$XDG_STATE_HOME/rescal/sync/` — per-calendar sync state.
    pub fn sync_state_dir(&self) -> PathBuf {
        self.state_dir.join("sync")
    }

    /// Creates every directory rescal writes into.
    pub fn ensure(&self) -> Result<()> {
        let config_dir = self
            .config_file
            .parent()
            .context("config path has no parent")?;
        for dir in [
            config_dir,
            &self.calendars_dir(),
            &self.state_dir,
            &self.cache_dir,
        ] {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("Failed to create directory {}", dir.display()))?;
        }
        Ok(())
    }
}

/// Directory name used before the project was renamed to rescal.
const LEGACY_DIR: &str = "calres";

/// One-time move of `<base>/calres` to `<base>/rescal`, so data, credentials
/// and sync state survive the rename. Does nothing once `rescal` exists.
fn migrate_legacy_dir(base: &Path) {
    let (old, new) = (base.join(LEGACY_DIR), base.join("rescal"));
    if old.is_dir() && !new.exists() {
        // Best effort: on failure the new directory simply starts empty.
        std::fs::rename(&old, &new).ok();
    }
}

/// Atomically writes `contents` to `path` (write to a sibling temp file, then rename).
pub fn write_atomic(path: &Path, contents: &[u8]) -> Result<()> {
    write_atomic_with_mode(path, contents, None)
}

/// Atomically writes a file that must only be readable by the owner (`0600`).
///
/// The temp file is created with the restrictive mode from the start, so the
/// secret is never briefly world-readable (AGENTS.md §3.5).
pub fn write_private(path: &Path, contents: &[u8]) -> Result<()> {
    write_atomic_with_mode(path, contents, Some(0o600))
}

fn write_atomic_with_mode(path: &Path, contents: &[u8], mode: Option<u32>) -> Result<()> {
    use std::io::Write;

    let dir = path
        .parent()
        .context("target path has no parent directory")?;
    std::fs::create_dir_all(dir)
        .with_context(|| format!("Failed to create directory {}", dir.display()))?;
    let file_name = path
        .file_name()
        .context("target path has no file name")?
        .to_string_lossy();
    let tmp = dir.join(format!(".{}.tmp-{}", file_name, std::process::id()));

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    if let Some(mode) = mode {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode);
    }
    #[cfg(not(unix))]
    let _ = mode;

    let mut file = options
        .open(&tmp)
        .with_context(|| format!("Failed to create {}", tmp.display()))?;
    file.write_all(contents)
        .and_then(|()| file.sync_all())
        .with_context(|| format!("Failed to write {}", tmp.display()))?;
    std::fs::rename(&tmp, path)
        .with_context(|| format!("Failed to move {} into place", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn under_root_lays_out_all_dirs() {
        let paths = Paths::under(Path::new("/tmp/x"));
        assert_eq!(
            paths.calendar_dir("work"),
            Path::new("/tmp/x/data/calendars/work")
        );
        assert_eq!(paths.sync_state_dir(), Path::new("/tmp/x/state/sync"));
    }

    #[test]
    fn legacy_directory_is_moved_once() {
        let base = std::env::temp_dir().join(format!("rescal-migrate-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(base.join(LEGACY_DIR)).unwrap();
        std::fs::write(base.join(LEGACY_DIR).join("config.toml"), "x").unwrap();
        migrate_legacy_dir(&base);
        assert!(base.join("rescal/config.toml").exists());
        assert!(!base.join(LEGACY_DIR).exists());
        // An existing rescal directory is never overwritten.
        std::fs::create_dir_all(base.join(LEGACY_DIR)).unwrap();
        migrate_legacy_dir(&base);
        assert!(base.join(LEGACY_DIR).exists());
        assert!(base.join("rescal/config.toml").exists());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn write_private_sets_0600() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("rescal-paths-{}", uuid::Uuid::new_v4()));
        let file = dir.join("secret.json");
        write_private(&file, b"{}").unwrap();
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

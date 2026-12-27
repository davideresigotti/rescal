use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

/// Rescal main configuration struct.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_default_calendar")]
    pub default_calendar: String,

    #[serde(default = "default_time_format")]
    pub time_format_24h: bool,

    #[serde(default = "default_week_start_monday")]
    pub week_start_monday: bool,

    #[serde(default = "default_timeline_start_hour")]
    pub timeline_start_hour: u32,

    #[serde(default = "default_timeline_end_hour")]
    pub timeline_end_hour: u32,

    #[serde(default)]
    pub calendars: Vec<CalendarConfig>,

    #[serde(skip)]
    pub custom_data_dir: Option<PathBuf>,
}

fn default_default_calendar() -> String {
    "default".to_string()
}

fn default_time_format() -> bool {
    true
}

fn default_week_start_monday() -> bool {
    true
}

fn default_timeline_start_hour() -> u32 {
    8
}

fn default_timeline_end_hour() -> u32 {
    22
}

impl Default for Config {
    fn default() -> Self {
        Self {
            default_calendar: default_default_calendar(),
            time_format_24h: default_time_format(),
            week_start_monday: default_week_start_monday(),
            timeline_start_hour: default_timeline_start_hour(),
            timeline_end_hour: default_timeline_end_hour(),
            calendars: vec![CalendarConfig {
                id: "default".to_string(),
                name: "Personal".to_string(),
                color: "blue".to_string(),
                calendar_type: CalendarType::Local,
                url: None,
                user: None,
                auth_service: None,
                client_id: None,
                read_only: false,
            }],
            custom_data_dir: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CalendarConfig {
    pub id: String,
    pub name: String,
    #[serde(default = "default_calendar_color")]
    pub color: String,
    #[serde(default = "default_calendar_type", rename = "type")]
    pub calendar_type: CalendarType,
    pub url: Option<String>,
    pub user: Option<String>,
    pub auth_service: Option<String>,
    #[serde(default)]
    pub client_id: Option<String>,
    #[serde(default)]
    pub read_only: bool,
}

fn default_calendar_color() -> String {
    "blue".to_string()
}

fn default_calendar_type() -> CalendarType {
    CalendarType::Local
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CalendarType {
    Local,
    Google,
    Caldav,
}

impl Config {
    /// Strict XDG compliant configuration path:
    /// `$XDG_CONFIG_HOME/rescal/config.toml` (or `~/.config/rescal/config.toml`)
    pub fn config_path() -> Result<PathBuf> {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
            && !xdg.trim().is_empty()
        {
            return Ok(PathBuf::from(xdg).join("rescal").join("config.toml"));
        }
        let home = dirs::home_dir().context("Could not determine user home directory")?;
        Ok(home.join(".config").join("rescal").join("config.toml"))
    }

    /// Strict XDG compliant data directory:
    /// `$XDG_DATA_HOME/rescal/calendars/` (or `~/.local/share/rescal/calendars/`)
    pub fn calendars_dir() -> Result<PathBuf> {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
            && !xdg.trim().is_empty()
        {
            return Ok(PathBuf::from(xdg).join("rescal").join("calendars"));
        }
        let home = dirs::home_dir().context("Could not determine user home directory")?;
        Ok(home
            .join(".local")
            .join("share")
            .join("rescal")
            .join("calendars"))
    }

    /// Strict XDG compliant cache directory:
    /// `$XDG_CACHE_HOME/rescal/` (or `~/.cache/rescal/`)
    pub fn cache_dir() -> Result<PathBuf> {
        if let Ok(xdg) = std::env::var("XDG_CACHE_HOME")
            && !xdg.trim().is_empty()
        {
            return Ok(PathBuf::from(xdg).join("rescal"));
        }
        let home = dirs::home_dir().context("Could not determine user home directory")?;
        Ok(home.join(".cache").join("rescal"))
    }

    /// Strict XDG compliant state directory:
    /// `$XDG_STATE_HOME/rescal/` (or `~/.local/state/rescal/`)
    pub fn state_dir() -> Result<PathBuf> {
        if let Ok(xdg) = std::env::var("XDG_STATE_HOME")
            && !xdg.trim().is_empty()
        {
            return Ok(PathBuf::from(xdg).join("rescal"));
        }
        let home = dirs::home_dir().context("Could not determine user home directory")?;
        Ok(home.join(".local").join("state").join("rescal"))
    }

    /// Load config from disk, creating default config and data directories if they don't exist.
    pub fn load() -> Result<Self> {
        let path = Self::config_path()?;
        if path.exists() {
            let content = fs::read_to_string(&path)
                .with_context(|| format!("Failed to read config from {:?}", path))?;
            let config: Config = toml::from_str(&content)
                .with_context(|| format!("Failed to parse TOML configuration from {:?}", path))?;
            config.ensure_missing_dirs()?;
            Ok(config)
        } else {
            let config = Config::default();
            config.save()?;
            config.ensure_dirs()?;
            Ok(config)
        }
    }

    /// Save config to disk.
    pub fn save(&self) -> Result<()> {
        let path = Self::config_path()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("Failed to create config directory {:?}", parent))?;
        }
        let serialized =
            toml::to_string_pretty(self).context("Failed to serialize configuration to TOML")?;
        fs::write(&path, serialized)
            .with_context(|| format!("Failed to write configuration file {:?}", path))?;
        Ok(())
    }

    /// Returns the root directory containing calendar subdirectories.
    pub fn calendars_root(&self) -> Result<PathBuf> {
        match &self.custom_data_dir {
            Some(dir) => Ok(dir.clone()),
            None => Self::calendars_dir(),
        }
    }

    /// Ensure required data and state directories exist.
    pub fn ensure_dirs(&self) -> Result<()> {
        let cal_dir = self.calendars_root()?;
        fs::create_dir_all(&cal_dir)
            .with_context(|| format!("Failed to create calendar directory {:?}", cal_dir))?;

        for cal in &self.calendars {
            let dir = cal_dir.join(&cal.id);
            fs::create_dir_all(&dir)
                .with_context(|| format!("Failed to create directory for calendar {:?}", dir))?;
        }

        if self.custom_data_dir.is_none() {
            let state_dir = Self::state_dir()?;
            fs::create_dir_all(&state_dir)
                .with_context(|| format!("Failed to create state directory {:?}", state_dir))?;

            let cache_dir = Self::cache_dir()?;
            fs::create_dir_all(&cache_dir)
                .with_context(|| format!("Failed to create cache directory {:?}", cache_dir))?;
        }

        Ok(())
    }

    /// Only invoke `create_dir_all` for directories that do not already exist.
    fn ensure_missing_dirs(&self) -> Result<()> {
        let cal_dir = self.calendars_root()?;
        if !cal_dir.exists() {
            fs::create_dir_all(&cal_dir)
                .with_context(|| format!("Failed to create calendar directory {:?}", cal_dir))?;
        }

        for cal in &self.calendars {
            let dir = cal_dir.join(&cal.id);
            if !dir.exists() {
                fs::create_dir_all(&dir)
                    .with_context(|| format!("Failed to create directory for calendar {:?}", dir))?;
            }
        }

        if self.custom_data_dir.is_none() {
            let state_dir = Self::state_dir()?;
            if !state_dir.exists() {
                fs::create_dir_all(&state_dir)
                    .with_context(|| format!("Failed to create state directory {:?}", state_dir))?;
            }

            let cache_dir = Self::cache_dir()?;
            if !cache_dir.exists() {
                fs::create_dir_all(&cache_dir)
                    .with_context(|| format!("Failed to create cache directory {:?}", cache_dir))?;
            }
        }

        Ok(())
    }

    /// Get directory for a specific calendar ID
    pub fn calendar_dir(&self, calendar_id: &str) -> Result<PathBuf> {
        Ok(self.calendars_root()?.join(calendar_id))
    }

    /// Automatically register discovered Google calendars in config, assigning colors and slugs.
    pub fn ensure_google_calendars(
        &mut self,
        google_calendars: &[crate::sync::google::GoogleCalendarInfo],
    ) -> bool {
        let mut changed = false;
        let mut used_colors: Vec<String> =
            self.calendars.iter().map(|c| c.color.clone()).collect();
        let palette = ["blue", "green", "yellow", "magenta", "cyan", "red", "white"];

        for (i, gcal) in google_calendars.iter().enumerate() {
            let gcal_id = &gcal.id;
            let summary = gcal.summary.as_deref().unwrap_or("Calendar");
            let is_primary = gcal.primary.unwrap_or(false);

            // Check if already in config by url or id
            let exists = self.calendars.iter().any(|c| {
                c.url.as_deref() == Some(gcal_id)
                    || (is_primary && (c.id == "google" || c.id == "personal" || c.url.as_deref() == Some("primary")))
            });

            if !exists {
                let mut slug = crate::sync::google::slugify_name(summary);
                if self.calendars.iter().any(|c| c.id == slug) {
                    slug = format!("{}-{}", slug, i + 1);
                }

                // Pick an unused color if possible
                let color = palette
                    .iter()
                    .find(|col| !used_colors.iter().any(|u| u == **col))
                    .copied()
                    .unwrap_or_else(|| palette[i % palette.len()]);
                used_colors.push(color.to_string());

                let is_read_only = gcal
                    .access_role
                    .as_deref()
                    .map(|r| r == "reader" || r == "freeBusyReader")
                    .unwrap_or(false);

                self.calendars.push(CalendarConfig {
                    id: slug,
                    name: summary.to_string(),
                    color: color.to_string(),
                    calendar_type: CalendarType::Google,
                    url: Some(gcal_id.clone()),
                    user: None,
                    auth_service: Some("rescal_google_oauth".to_string()),
                    client_id: None,
                    read_only: is_read_only,
                });
                changed = true;
            } else if is_primary
                && let Some(c) = self
                    .calendars
                    .iter_mut()
                    .find(|c| c.id == "google" || c.id == "personal")
                && c.url.is_none()
            {
                c.url = Some(gcal_id.clone());
                changed = true;
            }
        }

        // If default_calendar is "default" and we have Google calendars, set default_calendar to personal/google
        if self.default_calendar == "default"
            && let Some(primary_cal) = self
                .calendars
                .iter()
                .find(|c| c.calendar_type == CalendarType::Google)
        {
            self.default_calendar = primary_cal.id.clone();
            changed = true;
        }

        if changed {
            let _ = self.save();
            let _ = self.ensure_dirs();
        }
        changed
    }
}

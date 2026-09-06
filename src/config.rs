use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

/// Calres main configuration struct.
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
    Caldav,
    Google,
}

impl Config {
    /// Strict XDG compliant configuration path:
    /// `$XDG_CONFIG_HOME/calres/config.toml` (or `~/.config/calres/config.toml`)
    pub fn config_path() -> Result<PathBuf> {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
            && !xdg.trim().is_empty()
        {
            return Ok(PathBuf::from(xdg).join("calres").join("config.toml"));
        }
        let home = dirs::home_dir().context("Could not determine user home directory")?;
        Ok(home.join(".config").join("calres").join("config.toml"))
    }

    /// Strict XDG compliant data directory:
    /// `$XDG_DATA_HOME/calres/calendars/` (or `~/.local/share/calres/calendars/`)
    pub fn calendars_dir() -> Result<PathBuf> {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
            && !xdg.trim().is_empty()
        {
            return Ok(PathBuf::from(xdg).join("calres").join("calendars"));
        }
        let home = dirs::home_dir().context("Could not determine user home directory")?;
        Ok(home
            .join(".local")
            .join("share")
            .join("calres")
            .join("calendars"))
    }

    /// Strict XDG compliant cache directory:
    /// `$XDG_CACHE_HOME/calres/` (or `~/.cache/calres/`)
    pub fn cache_dir() -> Result<PathBuf> {
        if let Ok(xdg) = std::env::var("XDG_CACHE_HOME")
            && !xdg.trim().is_empty()
        {
            return Ok(PathBuf::from(xdg).join("calres"));
        }
        let home = dirs::home_dir().context("Could not determine user home directory")?;
        Ok(home.join(".cache").join("calres"))
    }

    /// Strict XDG compliant state directory:
    /// `$XDG_STATE_HOME/calres/` (or `~/.local/state/calres/`)
    pub fn state_dir() -> Result<PathBuf> {
        if let Ok(xdg) = std::env::var("XDG_STATE_HOME")
            && !xdg.trim().is_empty()
        {
            return Ok(PathBuf::from(xdg).join("calres"));
        }
        let home = dirs::home_dir().context("Could not determine user home directory")?;
        Ok(home.join(".local").join("state").join("calres"))
    }

    /// Load config from disk, creating default config and data directories if they don't exist.
    pub fn load() -> Result<Self> {
        let path = Self::config_path()?;
        if path.exists() {
            let content = fs::read_to_string(&path)
                .with_context(|| format!("Failed to read config from {:?}", path))?;
            let config: Config = toml::from_str(&content)
                .with_context(|| format!("Failed to parse TOML configuration from {:?}", path))?;
            config.ensure_dirs()?;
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

    /// Ensure required data and state directories exist.
    pub fn ensure_dirs(&self) -> Result<()> {
        let cal_dir = Self::calendars_dir()?;
        fs::create_dir_all(&cal_dir)
            .with_context(|| format!("Failed to create calendar directory {:?}", cal_dir))?;

        for cal in &self.calendars {
            let dir = cal_dir.join(&cal.id);
            fs::create_dir_all(&dir)
                .with_context(|| format!("Failed to create directory for calendar {:?}", dir))?;
        }

        let state_dir = Self::state_dir()?;
        fs::create_dir_all(&state_dir)
            .with_context(|| format!("Failed to create state directory {:?}", state_dir))?;

        let cache_dir = Self::cache_dir()?;
        fs::create_dir_all(&cache_dir)
            .with_context(|| format!("Failed to create cache directory {:?}", cache_dir))?;

        Ok(())
    }

    /// Get directory for a specific calendar ID
    pub fn calendar_dir(&self, calendar_id: &str) -> Result<PathBuf> {
        let root = Self::calendars_dir()?;
        Ok(root.join(calendar_id))
    }
}

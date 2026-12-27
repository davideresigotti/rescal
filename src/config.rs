//! `config.toml` schema and calendar registry.
//!
//! Only non-secret settings live here (AGENTS.md §3.5): calendar metadata,
//! the public Google OAuth client ID, and CalDAV server URLs / usernames.
//! Passwords, client secrets and tokens are stored by `sync::secrets`.

use crate::paths::{Paths, write_atomic};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Config {
    /// Calendar that new events go to when none is given.
    #[serde(default = "default_calendar_id")]
    pub default_calendar: String,

    /// Hour the TUI timeline scrolls to when there is nothing to focus.
    #[serde(default = "default_timeline_start_hour")]
    pub timeline_start_hour: u32,

    /// Start a background sync when the TUI opens.
    #[serde(default = "default_true")]
    pub sync_on_startup: bool,

    #[serde(default)]
    pub calendars: Vec<CalendarConfig>,

    /// Non-secret Google OAuth settings.
    #[serde(default, skip_serializing_if = "GoogleConfig::is_empty")]
    pub google: GoogleConfig,

    /// CalDAV accounts (server + username). Passwords live in the `0600`
    /// credentials file, keyed by account `id`.
    #[serde(default, rename = "caldav", skip_serializing_if = "Vec::is_empty")]
    pub caldav_accounts: Vec<CaldavAccount>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct GoogleConfig {
    /// Public OAuth client ID (visible in the browser address bar, not a secret).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
}

impl GoogleConfig {
    fn is_empty(&self) -> bool {
        self.client_id.is_none()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CaldavAccount {
    /// Short identifier, referenced by `CalendarConfig::account`.
    pub id: String,
    /// URL the user logged in with (server root or principal/home URL).
    pub url: String,
    pub username: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CalendarConfig {
    /// Local identifier; also the directory name under `calendars/`.
    pub id: String,
    pub name: String,
    /// Named terminal color (`blue`, `green`, ...) or `#rrggbb`.
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default, rename = "type")]
    pub kind: CalendarKind,
    /// Remote identity: the Google calendar ID, or the CalDAV collection URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// CalDAV account this calendar belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(default)]
    pub read_only: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum CalendarKind {
    #[default]
    Local,
    Google,
    Caldav,
}

impl CalendarConfig {
    pub fn is_remote(&self) -> bool {
        self.kind != CalendarKind::Local
    }
}

/// A calendar reported by a remote provider during login or sync.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredCalendar {
    /// Google calendar ID or CalDAV collection URL.
    pub remote: String,
    pub name: String,
    pub color: Option<String>,
    pub read_only: bool,
    /// Google's primary calendar (preferred as the default calendar).
    pub primary: bool,
}

const PALETTE: [&str; 7] = ["blue", "green", "yellow", "magenta", "cyan", "red", "white"];

fn default_calendar_id() -> String {
    "default".to_string()
}

fn default_timeline_start_hour() -> u32 {
    8
}

fn default_true() -> bool {
    true
}

fn default_color() -> String {
    "blue".to_string()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            default_calendar: default_calendar_id(),
            timeline_start_hour: default_timeline_start_hour(),
            sync_on_startup: true,
            calendars: vec![CalendarConfig {
                id: default_calendar_id(),
                name: "Personal".to_string(),
                color: default_color(),
                kind: CalendarKind::Local,
                url: None,
                account: None,
                read_only: false,
            }],
            google: GoogleConfig::default(),
            caldav_accounts: Vec::new(),
        }
    }
}

impl Config {
    /// Loads `config.toml`, writing the default one on first run, and makes
    /// sure every calendar directory exists.
    pub fn load(paths: &Paths) -> Result<Self> {
        paths.ensure()?;
        let config = match std::fs::read_to_string(&paths.config_file) {
            Ok(content) => toml::from_str(&content)
                .with_context(|| format!("Failed to parse {}", paths.config_file.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let config = Config::default();
                config.save(paths)?;
                config
            }
            Err(e) => {
                return Err(e)
                    .with_context(|| format!("Failed to read {}", paths.config_file.display()));
            }
        };
        config.ensure_calendar_dirs(paths)?;
        Ok(config)
    }

    pub fn save(&self, paths: &Paths) -> Result<()> {
        let serialized =
            toml::to_string_pretty(self).context("Failed to serialize configuration")?;
        write_atomic(&paths.config_file, serialized.as_bytes())
    }

    pub fn ensure_calendar_dirs(&self, paths: &Paths) -> Result<()> {
        for cal in &self.calendars {
            let dir = paths.calendar_dir(&cal.id);
            std::fs::create_dir_all(&dir)
                .with_context(|| format!("Failed to create {}", dir.display()))?;
        }
        Ok(())
    }

    pub fn calendar(&self, id: &str) -> Option<&CalendarConfig> {
        self.calendars.iter().find(|c| c.id == id)
    }

    pub fn caldav_account(&self, id: &str) -> Option<&CaldavAccount> {
        self.caldav_accounts.iter().find(|a| a.id == id)
    }

    /// Fuzzy calendar lookup used by `-<calendar>` shortcuts and `-c` flags:
    /// exact id, then exact name (spaces may be written as `-` or `_`), then
    /// an id or name prefix of at least two characters. Case-insensitive.
    pub fn find_calendar(&self, candidate: &str) -> Option<&CalendarConfig> {
        let cand = candidate.trim().to_lowercase();
        if cand.is_empty() {
            return None;
        }
        let names = |c: &CalendarConfig| {
            let n = c.name.to_lowercase();
            [n.clone(), n.replace(' ', "-"), n.replace(' ', "_")]
        };
        self.calendars
            .iter()
            .find(|c| c.id.to_lowercase() == cand)
            .or_else(|| self.calendars.iter().find(|c| names(c).contains(&cand)))
            .or_else(|| {
                if cand.chars().count() < 2 {
                    return None;
                }
                self.calendars
                    .iter()
                    .find(|c| c.id.to_lowercase().starts_with(&cand))
                    .or_else(|| {
                        self.calendars
                            .iter()
                            .find(|c| names(c).iter().any(|n| n.starts_with(&cand)))
                    })
            })
    }

    /// Resolves an optional user-supplied calendar name to a configured
    /// calendar ID, defaulting to `default_calendar`.
    pub fn resolve_calendar(&self, input: Option<&str>) -> Result<String> {
        match input {
            Some(name) => match self.find_calendar(name) {
                Some(cal) => Ok(cal.id.clone()),
                None => bail!(
                    "Unknown calendar '{}'. Configured calendars: {}",
                    name,
                    self.calendars
                        .iter()
                        .map(|c| c.id.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            },
            None => Ok(self.default_calendar.clone()),
        }
    }

    /// Registers calendars reported by a provider. Existing entries are
    /// matched by remote identity and keep their local id, name and color;
    /// their read-only flag follows the server. Returns the ids of newly
    /// added calendars.
    pub fn merge_discovered(
        &mut self,
        kind: CalendarKind,
        account: Option<&str>,
        discovered: &[DiscoveredCalendar],
    ) -> Vec<String> {
        let mut added = Vec::new();
        for found in discovered {
            let existing = self.calendars.iter_mut().find(|c| {
                c.kind == kind
                    && c.account.as_deref() == account
                    && (c.url.as_deref() == Some(found.remote.as_str())
                        || (found.primary
                            && kind == CalendarKind::Google
                            && matches!(c.url.as_deref(), None | Some("primary"))))
            });
            if let Some(cal) = existing {
                cal.url = Some(found.remote.clone());
                cal.read_only = found.read_only;
                continue;
            }

            let base = slugify(&found.name);
            let mut id = base.clone();
            let mut n = 2;
            while self.calendars.iter().any(|c| c.id == id) {
                id = format!("{}-{}", base, n);
                n += 1;
            }
            let color = found.color.clone().unwrap_or_else(|| {
                PALETTE
                    .iter()
                    .find(|p| !self.calendars.iter().any(|c| c.color == **p))
                    .unwrap_or(&PALETTE[self.calendars.len() % PALETTE.len()])
                    .to_string()
            });
            self.calendars.push(CalendarConfig {
                id: id.clone(),
                name: found.name.clone(),
                color,
                kind,
                url: Some(found.remote.clone()),
                account: account.map(str::to_string),
                read_only: found.read_only,
            });
            added.push(id);
        }

        // The first remote login replaces the built-in local default, so quick
        // adds land somewhere that syncs. Users can change it in config.toml.
        let default_is_builtin = self
            .calendar(&self.default_calendar)
            .is_none_or(|c| c.kind == CalendarKind::Local && c.id == default_calendar_id());
        if default_is_builtin {
            let preferred = discovered
                .iter()
                .filter(|d| !d.read_only)
                .max_by_key(|d| d.primary)
                .and_then(|d| {
                    self.calendars
                        .iter()
                        .find(|c| c.kind == kind && c.url.as_deref() == Some(d.remote.as_str()))
                });
            if let Some(cal) = preferred {
                self.default_calendar = cal.id.clone();
            }
        }
        added
    }
}

/// Lowercase, ASCII, dash-separated identifier safe for directory names.
pub fn slugify(name: &str) -> String {
    let mut slug = String::with_capacity(name.len());
    for c in name.to_lowercase().chars() {
        let mapped = match c {
            'a'..='z' | '0'..='9' => Some(c),
            'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' => Some('a'),
            'è' | 'é' | 'ê' | 'ë' => Some('e'),
            'ì' | 'í' | 'î' | 'ï' => Some('i'),
            'ò' | 'ó' | 'ô' | 'ö' | 'õ' => Some('o'),
            'ù' | 'ú' | 'û' | 'ü' => Some('u'),
            'ç' => Some('c'),
            'ñ' => Some('n'),
            _ => None,
        };
        match mapped {
            Some(m) => slug.push(m),
            None if !slug.is_empty() && !slug.ends_with('-') => slug.push('-'),
            None => {}
        }
    }
    let slug = slug.trim_matches('-');
    if slug.is_empty() {
        "calendar".to_string()
    } else {
        slug.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn discovered(remote: &str, name: &str) -> DiscoveredCalendar {
        DiscoveredCalendar {
            remote: remote.to_string(),
            name: name.to_string(),
            color: None,
            read_only: false,
            primary: false,
        }
    }

    #[test]
    fn slugify_handles_accents_and_separators() {
        assert_eq!(slugify("Work Calendar"), "work-calendar");
        assert_eq!(slugify("Café / Perso"), "cafe-perso");
        assert_eq!(slugify("Festività in Italia"), "festivita-in-italia");
        assert_eq!(slugify("***"), "calendar");
    }

    #[test]
    fn legacy_config_parses() {
        let toml = r#"
default_calendar = "google"
time_format_24h = true
timeline_start_hour = 7

[[calendars]]
id = "google"
name = "Google Calendar"
color = "green"
type = "google"
url = "user@example.com"
auth_service = "rescal_google_oauth"
read_only = false

[google]
client_id = "123.apps.example.com"
"#;
        let config: Config = toml::from_str(toml).unwrap();
        assert_eq!(config.default_calendar, "google");
        assert_eq!(config.timeline_start_hour, 7);
        assert_eq!(config.calendars[0].kind, CalendarKind::Google);
        assert_eq!(config.calendars[0].url.as_deref(), Some("user@example.com"));
        assert_eq!(
            config.google.client_id.as_deref(),
            Some("123.apps.example.com")
        );
        assert!(config.sync_on_startup);
    }

    #[test]
    fn config_roundtrips_through_toml() {
        let mut config = Config::default();
        config.caldav_accounts.push(CaldavAccount {
            id: "home".into(),
            url: "https://dav.example.com".into(),
            username: "alex".into(),
        });
        let text = toml::to_string_pretty(&config).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back, config);
    }

    #[test]
    fn find_calendar_matches_id_name_and_prefix() {
        let mut config = Config::default();
        config.merge_discovered(
            CalendarKind::Google,
            None,
            &[discovered("w@example.com", "Work Stuff")],
        );
        assert_eq!(config.find_calendar("WORK-STUFF").unwrap().id, "work-stuff");
        assert_eq!(config.find_calendar("work stuff").unwrap().id, "work-stuff");
        assert_eq!(config.find_calendar("wo").unwrap().id, "work-stuff");
        assert!(config.find_calendar("w").is_none());
        assert_eq!(config.find_calendar("personal").unwrap().id, "default");
        assert!(config.resolve_calendar(Some("nope")).is_err());
    }

    #[test]
    fn merge_discovered_is_idempotent_and_updates_read_only() {
        let mut config = Config::default();
        let mut cal = discovered("https://dav.example.com/cal/home/", "Home");
        let added = config.merge_discovered(CalendarKind::Caldav, Some("srv"), &[cal.clone()]);
        assert_eq!(added, vec!["home".to_string()]);
        assert_eq!(config.default_calendar, "home");

        cal.read_only = true;
        let added = config.merge_discovered(CalendarKind::Caldav, Some("srv"), &[cal]);
        assert!(added.is_empty());
        assert_eq!(config.calendars.len(), 2);
        assert!(config.calendar("home").unwrap().read_only);
    }

    #[test]
    fn merge_discovered_avoids_id_collisions() {
        let mut config = Config::default();
        config.merge_discovered(
            CalendarKind::Google,
            None,
            &[discovered("a", "Personal Stuff")],
        );
        config.merge_discovered(
            CalendarKind::Caldav,
            Some("x"),
            &[discovered("b", "Personal Stuff")],
        );
        let ids: Vec<_> = config.calendars.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["default", "personal-stuff", "personal-stuff-2"]);
    }

    #[test]
    fn google_primary_adopts_legacy_entry() {
        let mut config = Config::default();
        config.calendars.push(CalendarConfig {
            id: "google".into(),
            name: "Google Calendar".into(),
            color: "green".into(),
            kind: CalendarKind::Google,
            url: None,
            account: None,
            read_only: false,
        });
        let mut primary = discovered("user@example.com", "user@example.com");
        primary.primary = true;
        let added = config.merge_discovered(CalendarKind::Google, None, &[primary]);
        assert!(added.is_empty());
        assert_eq!(
            config.calendar("google").unwrap().url.as_deref(),
            Some("user@example.com")
        );
        assert_eq!(config.default_calendar, "google");
    }
}

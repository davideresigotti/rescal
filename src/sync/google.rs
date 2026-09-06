use anyhow::{bail, Result};
use std::fmt::Write;

pub const DEFAULT_CLIENT_ID: &str = "calres-terminal-calendar.apps.googleusercontent.com";
pub const DEFAULT_REDIRECT_URI: &str = "http://127.0.0.1:8085";
pub const GOOGLE_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const GOOGLE_CALENDAR_SCOPE: &str = "https://www.googleapis.com/auth/calendar";

/// RFC 3986 percent-encoding
pub fn url_encode(input: &str) -> String {
    let mut encoded = String::with_capacity(input.len() * 3);
    for byte in input.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char);
            }
            _ => {
                let _ = write!(encoded, "%{:02X}", byte);
            }
        }
    }
    encoded
}

/// Generates a Google OAuth authorization URL that prompts account selection.
pub fn build_google_auth_url(client_id: &str, redirect_uri: &str) -> String {
    format!(
        "{}?client_id={}&redirect_uri={}&response_type=code&scope={}&access_type=offline&prompt=select_account%20consent",
        GOOGLE_AUTH_URL,
        url_encode(client_id),
        url_encode(redirect_uri),
        url_encode(GOOGLE_CALENDAR_SCOPE)
    )
}

/// Opens the given URL in the user's default browser (cross-platform).
pub fn open_in_browser(url: &str) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        // Try xdg-open first
        let xdg = std::process::Command::new("xdg-open")
            .arg(url)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        if xdg.is_ok() {
            return Ok(());
        }

        // Fallback to gio open
        let gio = std::process::Command::new("gio")
            .args(["open", url])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
        if gio.is_ok() {
            return Ok(());
        }
    }

    #[cfg(target_os = "macos")]
    {
        if std::process::Command::new("open").arg(url).spawn().is_ok() {
            return Ok(());
        }
    }

    #[cfg(target_os = "windows")]
    {
        if std::process::Command::new("cmd").args(["/C", "start", url]).spawn().is_ok() {
            return Ok(());
        }
    }

    bail!("Could not launch web browser automatically")
}

pub struct GoogleCalendarClient {
    pub calendar_id: String,
    pub auth_service: Option<String>,
}

impl GoogleCalendarClient {
    pub fn new(calendar_id: String, auth_service: Option<String>) -> Self {
        Self {
            calendar_id,
            auth_service,
        }
    }

    /// Sync local .ics files with Google Calendar API
    pub fn sync(&self) -> Result<()> {
        if self.calendar_id.is_empty() {
            bail!("Google calendar ID cannot be empty");
        }
        // Background sync implementation hook
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_url_encode() {
        assert_eq!(url_encode("hello world"), "hello%20world");
        assert_eq!(
            url_encode("https://www.googleapis.com/auth/calendar"),
            "https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fcalendar"
        );
    }

    #[test]
    fn test_build_google_auth_url() {
        let url = build_google_auth_url("my-client-id", "http://127.0.0.1:8085");
        assert!(url.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
        assert!(url.contains("client_id=my-client-id"));
        assert!(url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A8085"));
        assert!(url.contains("response_type=code"));
        assert!(url.contains("scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fcalendar"));
        assert!(url.contains("prompt=select_account%20consent"));
        assert!(url.contains("access_type=offline"));
    }
}

//! Structured domain errors (AGENTS.md §3.2).
//!
//! Top-level command code uses `anyhow` for context; these variants exist for
//! the cases callers need to tell apart (e.g. "credentials expired, run login
//! again" vs. "the network is down").

use thiserror::Error;

/// Remote provider a credential or error belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Google,
    Caldav,
}

impl Provider {
    pub fn name(self) -> &'static str {
        match self {
            Provider::Google => "Google Calendar",
            Provider::Caldav => "CalDAV",
        }
    }

    pub fn login_hint(self) -> &'static str {
        match self {
            Provider::Google => "rescal login google",
            Provider::Caldav => "rescal login caldav <URL>",
        }
    }
}

#[derive(Error, Debug)]
pub enum CalendarError {
    #[error("Not logged in to {}. Run '{}' first.", .0.name(), .0.login_hint())]
    NotLoggedIn(Provider),

    #[error("{} credentials expired or were revoked. Run '{}' again.", .0.name(), .0.login_hint())]
    AuthExpired(Provider),

    #[error("Login timed out after {0} seconds. No stored credentials were changed.")]
    LoginTimeout(u64),

    #[error("Login was cancelled: {0}")]
    LoginDenied(String),

    #[error("OAuth state mismatch — possible CSRF attack; aborting login before token exchange.")]
    StateMismatch,

    #[error("OAuth error: {0}")]
    OAuth(String),

    /// The server rejected a conditional write because the resource changed
    /// remotely (HTTP 412). The next full sync reconciles it.
    #[error("Remote copy changed since the last sync")]
    RemoteChanged,

    #[error("Remote resource not found")]
    RemoteNotFound,

    #[error("HTTP {status} from {url}: {detail}")]
    Http {
        status: u16,
        url: String,
        detail: String,
    },

    #[error("Network error talking to {url}: {detail}")]
    Network { url: String, detail: String },

    #[error("Unexpected response from {url}: {detail}")]
    Protocol { url: String, detail: String },
}

#[derive(Error, Debug, PartialEq, Eq)]
pub enum ParseError {
    #[error("Empty event input")]
    EmptyInput,

    #[error("Invalid date '{0}' (expected YYYY-MM-DD, today, tomorrow, next mon, ...)")]
    InvalidDate(String),

    #[error("Invalid time '{0}' (expected 14:00, 2pm, 1430, 9, ...)")]
    InvalidTime(String),

    #[error("Invalid duration '{0}' (expected 30m, 1h, 1h30m, ...)")]
    InvalidDuration(String),
}

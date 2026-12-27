//! Browser-based Google login and token lifecycle.
//!
//! Implements the OAuth 2.0 loopback flow (RFC 8252) with PKCE (RFC 7636):
//! the user approves access in their browser, Google redirects back to a
//! one-shot listener bound to `127.0.0.1` on an OS-assigned port, and the
//! authorization code is exchanged for tokens — no copy/paste.
//!
//! Invariants (AGENTS.md §3.9): loopback-only listener on an ephemeral port,
//! exactly one accepted connection, a hard 120 s timeout, PKCE S256 on every
//! request, `state` validated before anything else, and no credential ever
//! printed or logged.

use super::http::{Http, form_encode, url_decode, url_encode};
use super::secrets::{self, GoogleCredentials};
use crate::config::Config;
use crate::error::{CalendarError, Provider};
use crate::paths::Paths;
use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::Utc;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::{BufRead, IsTerminal, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

pub const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
pub const CALENDAR_SCOPE: &str = "https://www.googleapis.com/auth/calendar";

/// Hard timeout while waiting for the browser to redirect back.
pub const CALLBACK_TIMEOUT_SECS: u64 = 120;

/// Result delivered by the loopback listener.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallbackOutcome {
    Code { code: String, state: String },
    Denied(String),
    Error(String),
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
}

#[derive(Deserialize)]
struct TokenError {
    error: String,
    #[serde(default)]
    error_description: Option<String>,
}

/// Credentials format of the old copy/paste login, read once to migrate.
#[derive(Deserialize)]
struct LegacyTokens {
    access_token: Option<String>,
    refresh_token: Option<String>,
    client_id: Option<String>,
    client_secret: Option<String>,
}

/// PKCE `(code_verifier, code_challenge)`.
pub fn generate_pkce_pair() -> (String, String) {
    let verifier = generate_code_verifier();
    let challenge = derive_code_challenge(&verifier);
    (verifier, challenge)
}

/// 64 unreserved characters (RFC 7636 §4.1) from two random UUIDs.
pub fn generate_code_verifier() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

/// S256 `code_challenge` (RFC 7636 §4.2).
pub fn derive_code_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// Random, opaque CSRF `state`.
pub fn generate_state() -> String {
    generate_code_verifier()
}

pub fn build_auth_url(
    client_id: &str,
    redirect_uri: &str,
    code_challenge: &str,
    state: &str,
) -> String {
    format!(
        "{}?client_id={}&redirect_uri={}&response_type=code&scope={}&access_type=offline&prompt=consent&code_challenge={}&code_challenge_method=S256&state={}",
        AUTH_URL,
        url_encode(client_id),
        url_encode(redirect_uri),
        url_encode(CALENDAR_SCOPE),
        url_encode(code_challenge),
        url_encode(state)
    )
}

/// Binds `127.0.0.1:0` and spawns a worker that accepts exactly one
/// connection (or gives up after [`CALLBACK_TIMEOUT_SECS`]). Returns the
/// redirect URI and the channel the outcome arrives on.
pub fn start_loopback_listener() -> Result<(String, Receiver<CallbackOutcome>)> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .context("Failed to bind OAuth callback listener on 127.0.0.1")?;
    let port = listener
        .local_addr()
        .context("Failed to read callback listener address")?
        .port();
    listener
        .set_nonblocking(true)
        .context("Failed to configure callback listener")?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(CALLBACK_TIMEOUT_SECS);
        while Instant::now() < deadline {
            match listener.accept() {
                Ok((stream, _)) => {
                    handle_connection(stream, &tx);
                    return;
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(_) => return,
            }
        }
    });
    Ok((format!("http://127.0.0.1:{}", port), rx))
}

fn handle_connection(mut stream: TcpStream, tx: &Sender<CallbackOutcome>) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let mut buffer = [0u8; 8192];
    let n = match stream.read(&mut buffer) {
        Ok(n) if n > 0 => n,
        _ => return,
    };
    let outcome = parse_callback_request(&String::from_utf8_lossy(&buffer[..n]));
    let body = match &outcome {
        CallbackOutcome::Code { .. } => page(
            "#9ece6a",
            "✓ Connected to Google Calendar",
            "rescal is now authorized. You can close this tab and return to your terminal.",
        ),
        CallbackOutcome::Denied(reason) | CallbackOutcome::Error(reason) => page(
            "#f7768e",
            "Authorization failed",
            &format!(
                "{} — close this tab and try again from the terminal.",
                html_escape(reason)
            ),
        ),
    };
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
    let _ = tx.send(outcome);
}

/// Extracts the callback query from a raw HTTP request.
pub fn parse_callback_request(request: &str) -> CallbackOutcome {
    let Some(target) = request
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
    else {
        return CallbackOutcome::Error("malformed HTTP request".to_string());
    };
    parse_callback_query(target.split_once('?').map_or("", |(_, q)| q))
}

/// Parses `code` / `state` / `error` from a callback query string.
pub fn parse_callback_query(query: &str) -> CallbackOutcome {
    let (mut code, mut state, mut error, mut description) = (None, None, None, None);
    for pair in query.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        let value = url_decode(value);
        match key {
            "code" => code = Some(value),
            "state" => state = Some(value),
            "error" => error = Some(value),
            "error_description" => description = Some(value),
            _ => {}
        }
    }
    if let Some(err) = error {
        return CallbackOutcome::Denied(description.unwrap_or(err));
    }
    match (code, state) {
        (Some(code), Some(state)) => CallbackOutcome::Code { code, state },
        _ => CallbackOutcome::Error("no authorization code in redirect".to_string()),
    }
}

/// POSTs to the token endpoint. Error bodies are reduced to the OAuth error
/// code/description; success bodies (which contain tokens) are never echoed.
fn token_request(http: &Http, token_url: &str, form: &[(&str, &str)]) -> Result<TokenResponse> {
    let body = form_encode(form);
    let resp = http.send(
        "POST",
        token_url,
        &[
            ("Content-Type", "application/x-www-form-urlencoded"),
            ("Accept", "application/json"),
        ],
        Some(body.as_bytes()),
    )?;
    if resp.is_success() {
        return serde_json::from_str(&resp.body)
            .map_err(|_| anyhow!("Malformed token response from Google"));
    }
    match serde_json::from_str::<TokenError>(&resp.body) {
        Ok(err) if err.error == "invalid_grant" => {
            Err(CalendarError::AuthExpired(Provider::Google).into())
        }
        Ok(err) => Err(CalendarError::OAuth(
            match err.error_description.filter(|d| !d.is_empty()) {
                Some(d) => format!("{} ({})", err.error, d),
                None => err.error,
            },
        )
        .into()),
        Err(_) => Err(CalendarError::Http {
            status: resp.status,
            url: token_url.to_string(),
            detail: "token endpoint error".to_string(),
        }
        .into()),
    }
}

pub fn exchange_code(
    http: &Http,
    token_url: &str,
    client_id: &str,
    client_secret: &str,
    code: &str,
    code_verifier: &str,
    redirect_uri: &str,
) -> Result<GoogleCredentials> {
    let res = token_request(
        http,
        token_url,
        &[
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("code", code),
            ("code_verifier", code_verifier),
            ("redirect_uri", redirect_uri),
            ("grant_type", "authorization_code"),
        ],
    )?;
    Ok(GoogleCredentials {
        client_secret: Some(client_secret.to_string()),
        refresh_token: res.refresh_token,
        access_token: Some(res.access_token),
        expires_at: res.expires_in.map(|s| Utc::now().timestamp() + s),
    })
}

/// A logged-in Google session: hands out access tokens, refreshing silently
/// with the stored refresh token. Never opens a browser.
pub struct GoogleAuth {
    paths: Paths,
    http: Http,
    client_id: String,
    creds: GoogleCredentials,
    token_url: String,
}

impl GoogleAuth {
    /// Loads stored credentials (migrating the legacy format if needed).
    pub fn load(paths: &Paths, config: &mut Config, http: Http) -> Result<Self> {
        migrate_legacy(paths, config)?;
        let creds =
            secrets::load_google(paths)?.ok_or(CalendarError::NotLoggedIn(Provider::Google))?;
        let client_id = config
            .google
            .client_id
            .clone()
            .filter(|c| !c.trim().is_empty())
            .ok_or(CalendarError::NotLoggedIn(Provider::Google))?;
        Ok(Self::with_endpoint(
            paths.clone(),
            http,
            client_id,
            creds,
            TOKEN_URL.to_string(),
        ))
    }

    pub fn with_endpoint(
        paths: Paths,
        http: Http,
        client_id: String,
        creds: GoogleCredentials,
        token_url: String,
    ) -> Self {
        Self {
            paths,
            http,
            client_id,
            creds,
            token_url,
        }
    }

    /// A valid access token: the cached one if it has over a minute left,
    /// otherwise a freshly refreshed one.
    pub fn access_token(&mut self) -> Result<String> {
        let now = Utc::now().timestamp();
        if let (Some(token), Some(exp)) = (&self.creds.access_token, self.creds.expires_at)
            && !token.is_empty()
            && exp > now + 60
        {
            return Ok(token.clone());
        }
        self.refresh()
    }

    /// Forces a refresh. A revoked/expired refresh token surfaces as
    /// [`CalendarError::AuthExpired`].
    pub fn refresh(&mut self) -> Result<String> {
        let refresh_token = self
            .creds
            .refresh_token
            .clone()
            .filter(|t| !t.is_empty())
            .ok_or(CalendarError::NotLoggedIn(Provider::Google))?;
        let secret = self.creds.client_secret.clone().unwrap_or_default();
        let mut form = vec![
            ("client_id", self.client_id.as_str()),
            ("refresh_token", refresh_token.as_str()),
            ("grant_type", "refresh_token"),
        ];
        if !secret.is_empty() {
            form.push(("client_secret", secret.as_str()));
        }
        let res = token_request(&self.http, &self.token_url, &form)?;
        self.creds.access_token = Some(res.access_token.clone());
        self.creds.expires_at = res.expires_in.map(|s| Utc::now().timestamp() + s);
        if let Some(rt) = res.refresh_token {
            self.creds.refresh_token = Some(rt);
        }
        secrets::save_google(&self.paths, &self.creds)?;
        Ok(res.access_token)
    }
}

/// One-time migration from the pre-loopback `google_tokens.json`: seeds the
/// non-secret client ID in `config.toml` and the secret + refresh token in the
/// `0600` credentials file, then removes the legacy file.
pub fn migrate_legacy(paths: &Paths, config: &mut Config) -> Result<bool> {
    let legacy_path = secrets::legacy_google_path(paths);
    if secrets::google_path(paths).exists() || !legacy_path.exists() {
        return Ok(false);
    }
    let text = std::fs::read_to_string(&legacy_path)
        .with_context(|| format!("Failed to read {}", legacy_path.display()))?;
    let Ok(legacy) = serde_json::from_str::<LegacyTokens>(&text) else {
        return Ok(false);
    };
    let nonempty = |s: Option<String>| s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    if config.google.client_id.is_none()
        && let Some(id) = nonempty(legacy.client_id)
    {
        config.google.client_id = Some(id);
        config.save(paths)?;
    }
    let creds = GoogleCredentials {
        client_secret: nonempty(legacy.client_secret),
        refresh_token: nonempty(legacy.refresh_token),
        access_token: nonempty(legacy.access_token),
        expires_at: None, // unknown issue time: refresh on first use
    };
    if creds.client_secret.is_none() && creds.refresh_token.is_none() {
        return Ok(false);
    }
    secrets::save_google(paths, &creds)?;
    std::fs::remove_file(&legacy_path).ok();
    Ok(true)
}

/// Runs the browser login and stores the resulting credentials.
pub fn login(
    paths: &Paths,
    config: &mut Config,
    client_id: Option<&str>,
    client_secret: Option<&str>,
) -> Result<()> {
    if migrate_legacy(paths, config)? {
        println!("Migrated existing Google credentials from the previous login format.\n");
    }
    let stored_secret = secrets::load_google(paths)?.and_then(|c| c.client_secret);
    let previous_id = config.google.client_id.clone();

    let stdin = std::io::stdin();
    let client_id = resolve_client_id(previous_id.as_deref(), client_id, &mut stdin.lock())?;
    let id_changed = previous_id.as_deref() != Some(client_id.as_str());
    let client_secret =
        resolve_client_secret(client_secret, stored_secret, id_changed, &mut stdin.lock())?;
    if id_changed {
        config.google.client_id = Some(client_id.clone());
        config
            .save(paths)
            .context("Failed to save the Google client ID")?;
    }

    let (redirect_uri, receiver) = start_loopback_listener()?;
    let (verifier, challenge) = generate_pkce_pair();
    let state = generate_state();
    let url = build_auth_url(&client_id, &redirect_uri, &challenge, &state);

    println!("\nOpen this URL to authorize rescal (printed in case the browser does not open):\n");
    println!("{}\n", url);
    match webbrowser::open(&url) {
        Ok(()) => println!("[✓] Browser opened. Approve access to continue..."),
        Err(_) => {
            println!("[!] Could not open a browser automatically. Open the URL above manually.")
        }
    }

    let outcome = match receiver.recv_timeout(Duration::from_secs(CALLBACK_TIMEOUT_SECS)) {
        Ok(o) => o,
        Err(RecvTimeoutError::Timeout) => {
            return Err(CalendarError::LoginTimeout(CALLBACK_TIMEOUT_SECS).into());
        }
        Err(RecvTimeoutError::Disconnected) => {
            return Err(CalendarError::LoginTimeout(CALLBACK_TIMEOUT_SECS).into());
        }
    };
    let code = match outcome {
        CallbackOutcome::Denied(reason) => return Err(CalendarError::LoginDenied(reason).into()),
        CallbackOutcome::Error(reason) => return Err(CalendarError::OAuth(reason).into()),
        CallbackOutcome::Code {
            state: returned, ..
        } if returned != state => {
            return Err(CalendarError::StateMismatch.into());
        }
        CallbackOutcome::Code { code, .. } => code,
    };
    let creds = exchange_code(
        &Http::new(),
        TOKEN_URL,
        &client_id,
        &client_secret,
        &code,
        &verifier,
        &redirect_uri,
    )?;
    secrets::save_google(paths, &creds)?;
    println!("[✓] Connected to Google Calendar.");
    println!(
        "    Credentials stored at {} (mode 0600).",
        secrets::google_path(paths).display()
    );
    Ok(())
}

/// Client ID priority: flag, `$GOOGLE_CLIENT_ID` / `$RESCAL_GOOGLE_CLIENT_ID`,
/// then a prompt (Enter keeps the configured one).
pub fn resolve_client_id(
    existing: Option<&str>,
    flag: Option<&str>,
    input: &mut impl BufRead,
) -> Result<String> {
    if let Some(id) = flag.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(id.to_string());
    }
    if let Some(id) = env_value(&["GOOGLE_CLIENT_ID", "RESCAL_GOOGLE_CLIENT_ID"]) {
        return Ok(id);
    }
    let existing = existing.map(str::trim).filter(|s| !s.is_empty());
    match existing {
        Some(id) => print!("Google OAuth Client ID [Enter keeps '{}']: ", id),
        None => {
            println!("rescal needs your own Google Cloud OAuth client (type: Desktop app).");
            println!("Create one at https://console.cloud.google.com/apis/credentials");
            println!("Step-by-step guide: docs/SYNC_PROVIDERS.md\n");
            print!("Google OAuth Client ID: ");
        }
    }
    std::io::stdout().flush()?;
    let mut line = String::new();
    input.read_line(&mut line)?;
    match (line.trim(), existing) {
        ("", Some(id)) => Ok(id.to_string()),
        ("", None) => bail!("No Google OAuth Client ID provided; aborting login."),
        (id, _) => Ok(id.to_string()),
    }
}

/// Client secret priority: flag, `$GOOGLE_CLIENT_SECRET` /
/// `$RESCAL_GOOGLE_CLIENT_SECRET`, then a hidden prompt. The stored secret can
/// be kept with Enter unless the client ID changed.
pub fn resolve_client_secret(
    flag: Option<&str>,
    stored: Option<String>,
    client_id_changed: bool,
    input: &mut impl BufRead,
) -> Result<String> {
    if let Some(secret) = flag.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(secret.to_string());
    }
    if let Some(secret) = env_value(&["GOOGLE_CLIENT_SECRET", "RESCAL_GOOGLE_CLIENT_SECRET"]) {
        return Ok(secret);
    }
    let reusable = stored.filter(|s| !s.trim().is_empty() && !client_id_changed);
    let label = if reusable.is_some() {
        "Google OAuth Client Secret [Enter keeps the stored one]: "
    } else {
        "Google OAuth Client Secret (starts with GOCSPX-): "
    };
    let typed = read_secret(label, input)?;
    match (typed.trim(), reusable) {
        ("", Some(s)) => Ok(s),
        ("", None) => bail!("No Google OAuth Client Secret provided; aborting login."),
        (s, _) => Ok(s.to_string()),
    }
}

fn env_value(names: &[&str]) -> Option<String> {
    names.iter().find_map(|n| {
        std::env::var(n)
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    })
}

/// Reads a secret without echo when attached to a terminal; otherwise reads
/// a line from `input` (pipes, tests).
pub fn read_secret(label: &str, input: &mut impl BufRead) -> Result<String> {
    if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() {
        return rpassword::prompt_password(label).context("Failed to read secret");
    }
    print!("{}", label);
    std::io::stdout().flush()?;
    let mut line = String::new();
    input.read_line(&mut line)?;
    Ok(line.trim_end_matches(['\r', '\n']).to_string())
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn page(color: &str, title: &str, message: &str) -> String {
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>rescal</title></head>\
<body style=\"background:#16161e;color:#c0caf5;font-family:sans-serif;display:flex;justify-content:center;align-items:center;height:80vh\">\
<div style=\"text-align:center;max-width:480px\"><h1 style=\"color:{}\">{}</h1><p>{}</p></div></body></html>",
        color, title, message
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn pkce_rfc7636_vector() {
        assert_eq!(
            derive_code_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn verifier_and_state_are_random_and_unreserved() {
        let v = generate_code_verifier();
        assert_eq!(v.len(), 64);
        assert!(v.bytes().all(|b| b.is_ascii_alphanumeric()));
        assert_ne!(generate_state(), generate_state());
        let (verifier, challenge) = generate_pkce_pair();
        assert_eq!(challenge, derive_code_challenge(&verifier));
    }

    #[test]
    fn auth_url_has_required_params() {
        let url = build_auth_url("cid", "http://127.0.0.1:5000", "chal", "st");
        assert!(url.starts_with(AUTH_URL));
        for part in [
            "client_id=cid",
            "redirect_uri=http%3A%2F%2F127.0.0.1%3A5000",
            "response_type=code",
            "scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fcalendar",
            "access_type=offline",
            "code_challenge=chal",
            "code_challenge_method=S256",
            "state=st",
        ] {
            assert!(url.contains(part), "missing {}", part);
        }
    }

    #[test]
    fn callback_parsing() {
        assert_eq!(
            parse_callback_query("code=4%2F0abc&state=xyz"),
            CallbackOutcome::Code {
                code: "4/0abc".into(),
                state: "xyz".into()
            }
        );
        assert_eq!(
            parse_callback_query("error=access_denied&error_description=User%20denied"),
            CallbackOutcome::Denied("User denied".into())
        );
        assert!(matches!(
            parse_callback_query("state=xyz"),
            CallbackOutcome::Error(_)
        ));
        assert!(matches!(
            parse_callback_request(""),
            CallbackOutcome::Error(_)
        ));
        assert_eq!(
            parse_callback_request("GET /?code=a&state=b HTTP/1.1\r\nHost: x\r\n\r\n"),
            CallbackOutcome::Code {
                code: "a".into(),
                state: "b".into()
            }
        );
    }

    #[test]
    fn loopback_listener_receives_one_callback() {
        let (redirect_uri, rx) = start_loopback_listener().unwrap();
        let addr = redirect_uri.strip_prefix("http://").unwrap();
        assert!(addr.starts_with("127.0.0.1:"));
        let mut stream = TcpStream::connect(addr).unwrap();
        stream
            .write_all(b"GET /?code=test-code&state=test-state HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(response.contains("Connected to Google Calendar"));
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            CallbackOutcome::Code {
                code: "test-code".into(),
                state: "test-state".into()
            }
        );
        // Exactly one connection: the listener is gone afterwards.
        std::thread::sleep(Duration::from_millis(100));
        assert!(TcpStream::connect(addr).is_err());
    }

    #[test]
    fn client_id_resolution() {
        assert_eq!(
            resolve_client_id(None, Some(" flag-id "), &mut Cursor::new("")).unwrap(),
            "flag-id"
        );
        assert_eq!(
            resolve_client_id(Some("old"), None, &mut Cursor::new("\n")).unwrap(),
            "old"
        );
        assert_eq!(
            resolve_client_id(Some("old"), None, &mut Cursor::new("new\n")).unwrap(),
            "new"
        );
        assert!(resolve_client_id(None, None, &mut Cursor::new("  \n")).is_err());
    }

    #[test]
    fn client_secret_resolution() {
        let stored = Some("GOCSPX-stored".to_string());
        assert_eq!(
            resolve_client_secret(Some("GOCSPX-flag"), None, false, &mut Cursor::new("")).unwrap(),
            "GOCSPX-flag"
        );
        assert_eq!(
            resolve_client_secret(None, stored.clone(), false, &mut Cursor::new("\n")).unwrap(),
            "GOCSPX-stored"
        );
        assert!(resolve_client_secret(None, stored.clone(), true, &mut Cursor::new("\n")).is_err());
        assert_eq!(
            resolve_client_secret(None, stored, true, &mut Cursor::new("GOCSPX-new\n")).unwrap(),
            "GOCSPX-new"
        );
    }

    #[test]
    fn legacy_credentials_migrate_once() {
        let root = std::env::temp_dir().join(format!("rescal-oauth-{}", uuid::Uuid::new_v4()));
        let paths = Paths::under(&root);
        paths.ensure().unwrap();
        let mut config = Config::default();
        std::fs::write(
            secrets::legacy_google_path(&paths),
            r#"{"client_id":" legacy.apps.example.com ","client_secret":"GOCSPX-legacy","refresh_token":"r1","access_token":"a1"}"#,
        )
        .unwrap();
        assert!(migrate_legacy(&paths, &mut config).unwrap());
        assert_eq!(
            config.google.client_id.as_deref(),
            Some("legacy.apps.example.com")
        );
        let creds = secrets::load_google(&paths).unwrap().unwrap();
        assert_eq!(creds.refresh_token.as_deref(), Some("r1"));
        assert_eq!(creds.expires_at, None);
        assert!(!secrets::legacy_google_path(&paths).exists());
        assert!(!migrate_legacy(&paths, &mut config).unwrap());
        std::fs::remove_dir_all(root).ok();
    }
}

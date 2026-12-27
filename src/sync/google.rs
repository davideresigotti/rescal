use anyhow::{bail, Result};
use std::fmt::Write;

pub const DEFAULT_CLIENT_ID: &str = "rescal-terminal-calendar.apps.googleusercontent.com";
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

/// Decodes percent-encoded query parameter strings (e.g. %2F -> /)
pub fn url_decode(input: &str) -> String {
    let mut result = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_val) = u8::from_str_radix(&input[i + 1..i + 3], 16) {
                result.push(hex_val);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            result.push(b' ');
            i += 1;
            continue;
        }
        result.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&result).into_owned()
}

/// Parses the authorization code from an HTTP request line
pub fn extract_auth_code(request: &str) -> Result<String> {
    let first_line = request
        .lines()
        .next()
        .ok_or_else(|| anyhow::anyhow!("Empty HTTP request received"))?;

    let path_and_query = first_line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("Malformed HTTP request line: {}", first_line))?;

    let query = path_and_query
        .split('?')
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("No query parameters in redirect URL: {}", path_and_query))?;

    for param in query.split('&') {
        let mut parts = param.split('=');
        if let (Some(key), Some(value)) = (parts.next(), parts.next()) {
            if key == "code" {
                return Ok(url_decode(value));
            } else if key == "error" {
                bail!("Google authorization failed: {}", url_decode(value));
            }
        }
    }

    bail!("No authorization code found in redirect request")
}

/// Binds a local server on the specified port, waits for the redirect from Google, and returns the code.
pub fn listen_for_auth_code(listener: std::net::TcpListener) -> Result<String> {
    use std::io::{Read, Write};

    for stream_res in listener.incoming() {
        let mut stream = match stream_res {
            Ok(s) => s,
            Err(_) => continue,
        };

        let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));

        let mut buffer = [0u8; 8192];
        let n = match stream.read(&mut buffer) {
            Ok(n) if n > 0 => n,
            _ => continue,
        };
        let request_str = String::from_utf8_lossy(&buffer[..n]);

        if request_str.starts_with("GET /favicon.ico") {
            let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(resp.as_bytes());
            continue;
        }

        let code_res = extract_auth_code(&request_str);

        let (status_line, body) = match &code_res {
            Ok(_) => (
                "HTTP/1.1 200 OK",
                r#"<!DOCTYPE html>
<html>
<head>
  <meta charset="utf-8">
  <title>rescal - Authorization Successful</title>
  <style>
    body { font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif; background: #16161e; color: #c0caf5; display: flex; justify-content: center; align-items: center; height: 80vh; margin: 0; }
    .card { background: #1f2335; border: 1px solid #7aa2f7; border-radius: 12px; padding: 40px; text-align: center; box-shadow: 0 8px 30px rgba(0,0,0,0.6); max-width: 500px; }
    h1 { color: #9ece6a; margin-top: 0; font-size: 26px; }
    p { color: #a9b1d6; font-size: 16px; line-height: 1.6; }
    .badge { display: inline-block; background: #24283b; color: #7aa2f7; padding: 8px 16px; border-radius: 6px; font-weight: 600; margin-top: 20px; font-size: 14px; border: 1px solid #3b4261; }
  </style>
</head>
<body>
  <div class="card">
    <h1>✓ Google Authorization Successful!</h1>
    <p>Your Google Calendar account has been successfully authorized for <strong>rescal</strong>.</p>
    <div class="badge">You can close this tab and return to your terminal.</div>
  </div>
</body>
</html>"#.to_string(),
            ),
            Err(e) => (
                "HTTP/1.1 400 Bad Request",
                format!(
                    r#"<!DOCTYPE html>
<html>
<head><meta charset="utf-8"><title>rescal - Authorization Failed</title></head>
<body style="background:#16161e;color:#f7768e;font-family:sans-serif;text-align:center;padding:50px;">
  <h1>Authorization Failed</h1>
  <p>{}</p>
</body>
</html>"#,
                    e
                ),
            ),
        };

        let response = format!(
            "{}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            status_line,
            body.len(),
            body
        );
        let _ = stream.write_all(response.as_bytes());
        let _ = stream.flush();

        match &code_res {
            Ok(code) => return Ok(code.clone()),
            Err(e) if e.to_string().contains("Google authorization failed") => {
                return Err(anyhow::anyhow!("{}", e));
            }
            _ => continue,
        }
    }

    bail!("TCP listener closed without receiving authorization code")
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GoogleTokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_in: Option<u64>,
    pub token_type: Option<String>,
    pub scope: Option<String>,
    #[serde(default)]
    pub client_id: Option<String>,
    #[serde(default)]
    pub client_secret: Option<String>,
}

/// Loads saved Google OAuth tokens from $XDG_DATA_HOME/rescal/google_tokens.json if present
pub fn load_google_tokens() -> Result<GoogleTokens> {
    let cal_dir = crate::config::Config::calendars_dir()?;
    let data_dir = cal_dir
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Could not resolve rescal data directory"))?;
    let token_path = data_dir.join("google_tokens.json");
    if !token_path.exists() {
        bail!("Google tokens file does not exist at {}", token_path.display());
    }
    let content = std::fs::read_to_string(&token_path)?;
    let tokens: GoogleTokens = serde_json::from_str(&content)?;
    Ok(tokens)
}

/// Exchanges an authorization code for access and refresh tokens
pub fn exchange_code_for_tokens(
    client_id: &str,
    client_secret: &str,
    code: &str,
    redirect_uri: &str,
) -> Result<GoogleTokens> {
    let mut cmd = std::process::Command::new("curl");
    cmd.arg("-s")
        .arg("-X")
        .arg("POST")
        .arg("https://oauth2.googleapis.com/token")
        .arg("--data-urlencode")
        .arg(format!("client_id={}", client_id))
        .arg("--data-urlencode")
        .arg(format!("code={}", code))
        .arg("--data-urlencode")
        .arg(format!("redirect_uri={}", redirect_uri))
        .arg("--data-urlencode")
        .arg("grant_type=authorization_code");

    if !client_secret.trim().is_empty() {
        cmd.arg("--data-urlencode")
            .arg(format!("client_secret={}", client_secret));
    }

    let output = cmd
        .output()
        .map_err(|e| anyhow::anyhow!("Failed to execute curl for Google token exchange: {}", e))?;

    let stdout_str = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() {
        bail!("Token exchange failed: {}", stdout_str);
    }

    if stdout_str.contains(r#""error""#) {
        bail!("Google OAuth token error: {}", stdout_str);
    }

    let mut tokens: GoogleTokens = serde_json::from_str(&stdout_str)
        .map_err(|e| anyhow::anyhow!("Failed to parse Google token response ({}): {}", e, stdout_str))?;

    tokens.client_id = Some(client_id.to_string());
    if !client_secret.trim().is_empty() {
        tokens.client_secret = Some(client_secret.to_string());
    }

    Ok(tokens)
}

/// Securely saves Google OAuth tokens into $XDG_DATA_HOME/rescal/google_tokens.json (mode 0600)
pub fn save_google_tokens(tokens: &GoogleTokens) -> Result<std::path::PathBuf> {
    let cal_dir = crate::config::Config::calendars_dir()?;
    let data_dir = cal_dir
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Could not resolve rescal data directory"))?;
    std::fs::create_dir_all(data_dir)?;
    let token_path = data_dir.join("google_tokens.json");
    let tmp_path = data_dir.join(format!("google_tokens.json.tmp.{}", std::process::id()));

    let json = serde_json::to_string_pretty(tokens)?;
    write_secret_file(&tmp_path, json.as_bytes())?;
    std::fs::rename(&tmp_path, &token_path)?;

    Ok(token_path)
}

fn write_secret_file(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(path)?;
    file.write_all(bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn format_local_rfc3339(dt: chrono::NaiveDateTime) -> String {
    use chrono::TimeZone;
    let offset = match chrono::Local.from_local_datetime(&dt) {
        chrono::LocalResult::Single(local_dt) => *local_dt.offset(),
        chrono::LocalResult::Ambiguous(earliest, _) => *earliest.offset(),
        chrono::LocalResult::None => *chrono::Local::now().offset(),
    };
    format!("{}{}", dt.format("%Y-%m-%dT%H:%M:%S"), offset)
}

/// Refreshes the Google OAuth access token using the saved refresh token
pub fn refresh_access_token(tokens: &mut GoogleTokens) -> Result<String> {
    let refresh_token = tokens
        .refresh_token
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("No refresh token available"))?;
    let client_id = tokens
        .client_id
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("No client ID available for refresh"))?;
    let client_secret = tokens.client_secret.as_deref().unwrap_or("");

    let mut cmd = std::process::Command::new("curl");
    cmd.arg("-s")
        .arg("-X")
        .arg("POST")
        .arg("https://oauth2.googleapis.com/token")
        .arg("--data-urlencode")
        .arg(format!("client_id={}", client_id))
        .arg("--data-urlencode")
        .arg(format!("refresh_token={}", refresh_token))
        .arg("--data-urlencode")
        .arg("grant_type=refresh_token");

    if !client_secret.is_empty() {
        cmd.arg("--data-urlencode")
            .arg(format!("client_secret={}", client_secret));
    }

    let output = cmd
        .output()
        .map_err(|e| anyhow::anyhow!("Failed to execute curl for token refresh: {}", e))?;
    let stdout_str = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || stdout_str.contains(r#""error""#) {
        bail!("Failed to refresh Google token: {}", stdout_str);
    }

    #[derive(serde::Deserialize)]
    struct RefreshResponse {
        access_token: String,
        expires_in: Option<u64>,
    }

    let res: RefreshResponse = serde_json::from_str(&stdout_str)
        .map_err(|e| anyhow::anyhow!("Failed to parse refresh token response: {}", e))?;
    tokens.access_token = res.access_token.clone();
    tokens.expires_in = res.expires_in;
    save_google_tokens(tokens)?;
    Ok(res.access_token)
}

#[derive(Debug, serde::Deserialize)]
pub struct GoogleEventsListResponse {
    pub items: Option<Vec<GoogleApiEvent>>,
    #[serde(rename = "nextPageToken")]
    pub next_page_token: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct GoogleApiEvent {
    pub id: Option<String>,
    #[serde(rename = "iCalUID")]
    pub ical_uid: Option<String>,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub location: Option<String>,
    pub status: Option<String>,
    pub start: Option<GoogleApiEventDateTime>,
    pub end: Option<GoogleApiEventDateTime>,
    pub created: Option<String>,
    pub updated: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct GoogleApiEventDateTime {
    #[serde(rename = "dateTime")]
    pub date_time: Option<String>,
    pub date: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct GoogleCalendarListResponse {
    pub items: Option<Vec<GoogleCalendarInfo>>,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct GoogleCalendarInfo {
    pub id: String,
    pub summary: Option<String>,
    pub primary: Option<bool>,
    #[serde(rename = "backgroundColor")]
    pub background_color: Option<String>,
    #[serde(rename = "accessRole")]
    pub access_role: Option<String>,
}

/// Helper to generate URL-safe and filename-safe slug from calendar summary
pub fn slugify_name(name: &str) -> String {
    let s = name.to_lowercase();
    let mut slug = String::with_capacity(s.len());
    let mut prev_dash = false;
    for c in s.chars() {
        match c {
            'a'..='z' | '0'..='9' => {
                slug.push(c);
                prev_dash = false;
            }
            ' ' | '-' | '_' | '/' => {
                if !prev_dash && !slug.is_empty() {
                    slug.push('-');
                    prev_dash = true;
                }
            }
            'à' | 'á' => { slug.push('a'); prev_dash = false; }
            'è' | 'é' => { slug.push('e'); prev_dash = false; }
            'ì' | 'í' => { slug.push('i'); prev_dash = false; }
            'ò' | 'ó' => { slug.push('o'); prev_dash = false; }
            'ù' | 'ú' => { slug.push('u'); prev_dash = false; }
            _ => {}
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "calendar".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Fetches all calendars belonging to the authenticated Google account
pub fn fetch_calendar_list() -> Result<Vec<GoogleCalendarInfo>> {
    let mut tokens = load_google_tokens()?;
    let url = "https://www.googleapis.com/calendar/v3/users/me/calendarList";

    let send_req = |token: &str| -> Result<std::process::Output> {
        let mut cmd = std::process::Command::new("curl");
        cmd.arg("-s")
            .arg("-H")
            .arg(format!("Authorization: Bearer {}", token))
            .arg(url);
        cmd.output().map_err(|e| anyhow::anyhow!("Failed to fetch calendar list: {}", e))
    };

    let output = send_req(&tokens.access_token)?;
    let mut stdout_str = String::from_utf8_lossy(&output.stdout).into_owned();

    if stdout_str.contains("UNAUTHENTICATED")
        || stdout_str.contains("Invalid Credentials")
        || stdout_str.contains("authError")
    {
        let new_token = refresh_access_token(&mut tokens)?;
        let retry_out = send_req(&new_token)?;
        stdout_str = String::from_utf8_lossy(&retry_out.stdout).into_owned();
    }

    if stdout_str.contains(r#""error""#) {
        bail!("Failed to fetch calendar list from Google: {}", stdout_str);
    }

    let resp: GoogleCalendarListResponse = serde_json::from_str(&stdout_str)
        .map_err(|e| anyhow::anyhow!("Failed to parse calendar list ({}): {}", e, stdout_str))?;

    Ok(resp.items.unwrap_or_default())
}

/// Creates an event in Google Calendar and returns the assigned remote event ID
/// Creates an event in Google Calendar and returns the assigned remote event ID and updated timestamp
pub fn create_remote_event(
    google_cal_id: &str,
    event: &crate::store::ics::Event,
) -> Result<(String, chrono::DateTime<chrono::Utc>)> {
    let mut tokens = load_google_tokens()?;

    #[derive(serde::Serialize)]
    struct EventDateTimeReq {
        #[serde(skip_serializing_if = "Option::is_none")]
        #[serde(rename = "dateTime")]
        date_time: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        date: Option<String>,
    }

    #[derive(serde::Serialize)]
    struct CreateEventReq<'a> {
        summary: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        description: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        location: Option<&'a str>,
        start: EventDateTimeReq,
        end: EventDateTimeReq,
    }

    let (start_req, end_req) = if event.all_day {
        (
            EventDateTimeReq {
                date_time: None,
                date: Some(event.start.format("%Y-%m-%d").to_string()),
            },
            EventDateTimeReq {
                date_time: None,
                date: Some(event.end.format("%Y-%m-%d").to_string()),
            },
        )
    } else {
        (
            EventDateTimeReq {
                date_time: Some(format_local_rfc3339(event.start)),
                date: None,
            },
            EventDateTimeReq {
                date_time: Some(format_local_rfc3339(event.end)),
                date: None,
            },
        )
    };

    let req_body = CreateEventReq {
        summary: &event.summary,
        description: event.description.as_deref(),
        location: event.location.as_deref(),
        start: start_req,
        end: end_req,
    };

    let json_body = serde_json::to_string(&req_body)?;
    let url = format!(
        "https://www.googleapis.com/calendar/v3/calendars/{}/events",
        url_encode(google_cal_id)
    );

    let send_req = |token: &str| -> Result<std::process::Output> {
        let mut cmd = std::process::Command::new("curl");
        cmd.arg("-s")
            .arg("-X")
            .arg("POST")
            .arg("-H")
            .arg(format!("Authorization: Bearer {}", token))
            .arg("-H")
            .arg("Content-Type: application/json")
            .arg("-d")
            .arg(&json_body)
            .arg(&url);
        cmd.output().map_err(|e| anyhow::anyhow!("Curl execution error: {}", e))
    };

    let output = send_req(&tokens.access_token)?;
    let mut stdout_str = String::from_utf8_lossy(&output.stdout).into_owned();

    if stdout_str.contains("UNAUTHENTICATED")
        || stdout_str.contains("Invalid Credentials")
        || stdout_str.contains("authError")
    {
        let new_token = refresh_access_token(&mut tokens)?;
        let retry_out = send_req(&new_token)?;
        stdout_str = String::from_utf8_lossy(&retry_out.stdout).into_owned();
    }

    if stdout_str.contains(r#""error""#) {
        bail!("Google Calendar API error: {}", stdout_str);
    }

    #[derive(serde::Deserialize)]
    struct CreatedResponse {
        id: String,
        updated: Option<String>,
    }

    let resp: CreatedResponse = serde_json::from_str(&stdout_str)
        .map_err(|e| anyhow::anyhow!("Failed to parse created event ({}): {}", e, stdout_str))?;

    let updated_dt = resp
        .updated
        .and_then(|u| chrono::DateTime::parse_from_rfc3339(&u).ok())
        .map(|d| d.with_timezone(&chrono::Utc))
        .unwrap_or_else(chrono::Utc::now);

    Ok((resp.id, updated_dt))
}

/// Updates an existing event in Google Calendar and returns the updated timestamp
pub fn update_remote_event(
    google_cal_id: &str,
    event: &crate::store::ics::Event,
) -> Result<chrono::DateTime<chrono::Utc>> {
    let mut tokens = load_google_tokens()?;

    #[derive(serde::Serialize)]
    struct EventDateTimeReq {
        #[serde(skip_serializing_if = "Option::is_none")]
        #[serde(rename = "dateTime")]
        date_time: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        date: Option<String>,
    }

    #[derive(serde::Serialize)]
    struct PatchEventReq<'a> {
        summary: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        description: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        location: Option<&'a str>,
        start: EventDateTimeReq,
        end: EventDateTimeReq,
    }

    let (start_req, end_req) = if event.all_day {
        (
            EventDateTimeReq {
                date_time: None,
                date: Some(event.start.format("%Y-%m-%d").to_string()),
            },
            EventDateTimeReq {
                date_time: None,
                date: Some(event.end.format("%Y-%m-%d").to_string()),
            },
        )
    } else {
        (
            EventDateTimeReq {
                date_time: Some(format_local_rfc3339(event.start)),
                date: None,
            },
            EventDateTimeReq {
                date_time: Some(format_local_rfc3339(event.end)),
                date: None,
            },
        )
    };

    let req_body = PatchEventReq {
        summary: &event.summary,
        description: event.description.as_deref(),
        location: event.location.as_deref(),
        start: start_req,
        end: end_req,
    };

    let json_body = serde_json::to_string(&req_body)?;
    let url = format!(
        "https://www.googleapis.com/calendar/v3/calendars/{}/events/{}",
        url_encode(google_cal_id),
        url_encode(&event.uid)
    );

    let send_req = |token: &str| -> Result<std::process::Output> {
        let mut cmd = std::process::Command::new("curl");
        cmd.arg("-s")
            .arg("-X")
            .arg("PATCH")
            .arg("-H")
            .arg(format!("Authorization: Bearer {}", token))
            .arg("-H")
            .arg("Content-Type: application/json")
            .arg("-d")
            .arg(&json_body)
            .arg(&url);
        cmd.output().map_err(|e| anyhow::anyhow!("Curl execution error: {}", e))
    };

    let output = send_req(&tokens.access_token)?;
    let mut stdout_str = String::from_utf8_lossy(&output.stdout).into_owned();

    if stdout_str.contains("UNAUTHENTICATED")
        || stdout_str.contains("Invalid Credentials")
        || stdout_str.contains("authError")
    {
        let new_token = refresh_access_token(&mut tokens)?;
        let retry_out = send_req(&new_token)?;
        stdout_str = String::from_utf8_lossy(&retry_out.stdout).into_owned();
    }

    if stdout_str.contains("notFound") || stdout_str.contains("404") {
        let (_id, updated) = create_remote_event(google_cal_id, event)?;
        return Ok(updated);
    }

    if stdout_str.contains(r#""error""#) {
        bail!("Google Calendar API error: {}", stdout_str);
    }

    #[derive(serde::Deserialize)]
    struct UpdatedResponse {
        updated: Option<String>,
    }

    let updated_dt = serde_json::from_str::<UpdatedResponse>(&stdout_str)
        .ok()
        .and_then(|r| r.updated)
        .and_then(|u| chrono::DateTime::parse_from_rfc3339(&u).ok())
        .map(|d| d.with_timezone(&chrono::Utc))
        .unwrap_or_else(chrono::Utc::now);

    Ok(updated_dt)
}

/// Deletes an event in Google Calendar
pub fn delete_remote_event(google_cal_id: &str, event_id: &str) -> Result<()> {
    let mut tokens = load_google_tokens()?;
    let url = format!(
        "https://www.googleapis.com/calendar/v3/calendars/{}/events/{}",
        url_encode(google_cal_id),
        url_encode(event_id)
    );

    let send_req = |token: &str| -> Result<std::process::Output> {
        let mut cmd = std::process::Command::new("curl");
        cmd.arg("-s")
            .arg("-X")
            .arg("DELETE")
            .arg("-H")
            .arg(format!("Authorization: Bearer {}", token))
            .arg(&url);
        cmd.output().map_err(|e| anyhow::anyhow!("Curl error: {}", e))
    };

    let output = send_req(&tokens.access_token)?;
    let stdout_str = String::from_utf8_lossy(&output.stdout);

    if stdout_str.contains("UNAUTHENTICATED")
        || stdout_str.contains("Invalid Credentials")
        || stdout_str.contains("authError")
    {
        let new_token = refresh_access_token(&mut tokens)?;
        let _ = send_req(&new_token)?;
    }

    Ok(())
}

#[derive(serde::Serialize, serde::Deserialize, Default, Debug)]
struct PendingDeletions {
    deletions: Vec<(String, String)>,
}

fn pending_deletions_path() -> Result<std::path::PathBuf> {
    let dir = crate::config::Config::state_dir()?;
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join("pending_deletions.json"))
}

pub fn record_pending_deletion(remote_cal_id: &str, uid: &str) -> Result<()> {
    let path = pending_deletions_path()?;
    let mut data: PendingDeletions = if path.exists() {
        let s = std::fs::read_to_string(&path)?;
        serde_json::from_str(&s).unwrap_or_default()
    } else {
        PendingDeletions::default()
    };
    if !data.deletions.iter().any(|(c, u)| c == remote_cal_id && u == uid) {
        data.deletions.push((remote_cal_id.to_string(), uid.to_string()));
        let s = serde_json::to_string(&data)?;
        std::fs::write(&path, s)?;
    }
    Ok(())
}

pub fn process_pending_deletions(remote_cal_id: &str) -> Result<()> {
    let path = pending_deletions_path()?;
    if !path.exists() {
        return Ok(());
    }
    let s = std::fs::read_to_string(&path)?;
    let mut data: PendingDeletions = serde_json::from_str(&s).unwrap_or_default();
    let mut remaining = Vec::new();

    for (cal_id, uid) in data.deletions {
        if cal_id == remote_cal_id {
            if let Err(e) = delete_remote_event(&cal_id, &uid)
                && !e.to_string().contains("404")
                && !e.to_string().contains("notFound")
            {
                remaining.push((cal_id, uid));
            }
        } else {
            remaining.push((cal_id, uid));
        }
    }

    data.deletions = remaining;
    let s = serde_json::to_string(&data)?;
    std::fs::write(&path, s)?;
    Ok(())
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

    /// Sync local .ics files with Google Calendar API for a specific remote calendar ID.
    /// Performs true two-way synchronization with last-modified conflict resolution.
    /// Returns the number of events synchronized (pulled, pushed, or updated).
    pub fn sync(&self, remote_cal_id: &str, read_only: bool) -> Result<usize> {
        self.sync_with_verbosity(remote_cal_id, read_only, true)
    }

    pub fn sync_with_verbosity(
        &self,
        remote_cal_id: &str,
        read_only: bool,
        verbose: bool,
    ) -> Result<usize> {
        if self.calendar_id.is_empty() {
            bail!("Google calendar ID cannot be empty");
        }

        let mut tokens = load_google_tokens()
            .map_err(|e| anyhow::anyhow!("Google credentials not found (please run 'rescal login'): {}", e))?;

        let cal_dir = crate::config::Config::calendars_dir()?.join(&self.calendar_id);
        std::fs::create_dir_all(&cal_dir)?;

        // Process any queued offline deletions
        let _ = process_pending_deletions(remote_cal_id);

        // 1. Load all local events in cal_dir
        let mut local_events = std::collections::HashMap::new();
        if cal_dir.exists() {
            for entry in std::fs::read_dir(&cal_dir)? {
                let entry = entry?;
                let path = entry.path();
                if path.extension().map(|e| e == "ics").unwrap_or(false)
                    && let Ok(event) = crate::store::ics::IcsParser::parse_file(&path, &self.calendar_id)
                {
                    local_events.insert(event.uid.clone(), event);
                }
            }
        }

        let now = chrono::Utc::now();
        let time_min = (now - chrono::Duration::days(180)).to_rfc3339();
        let time_max = (now + chrono::Duration::days(365)).to_rfc3339();

        let mut next_page_token: Option<String> = None;
        let mut total_synced = 0;
        let mut token_refreshed = false;

        loop {
            let mut url = format!(
                "https://www.googleapis.com/calendar/v3/calendars/{}/events?singleEvents=true&timeMin={}&timeMax={}&showDeleted=true&maxResults=250",
                url_encode(remote_cal_id),
                url_encode(&time_min),
                url_encode(&time_max),
            );

            if let Some(ref pt) = next_page_token {
                url.push_str(&format!("&pageToken={}", url_encode(pt)));
            }

            let mut cmd = std::process::Command::new("curl");
            cmd.arg("-s")
                .arg("-H")
                .arg(format!("Authorization: Bearer {}", tokens.access_token))
                .arg(&url);

            let output = cmd
                .output()
                .map_err(|e| anyhow::anyhow!("Failed to fetch Google Calendar events via curl: {}", e))?;
            let stdout_str = String::from_utf8_lossy(&output.stdout);

            if stdout_str.contains("UNAUTHENTICATED")
                || stdout_str.contains("Invalid Credentials")
                || stdout_str.contains("authError")
            {
                if !token_refreshed {
                    token_refreshed = true;
                    refresh_access_token(&mut tokens)?;
                    continue;
                } else {
                    bail!("Google authentication failed even after refreshing access token: {}", stdout_str);
                }
            }

            if !output.status.success() {
                bail!("Google Calendar API request failed: {}", stdout_str);
            }

            let resp: GoogleEventsListResponse = serde_json::from_str(&stdout_str)
                .map_err(|e| anyhow::anyhow!("Failed to parse Google Calendar API response ({}): {}", e, stdout_str))?;

            if let Some(items) = resp.items {
                for item in items {
                    let uid = match item.id.as_deref() {
                        Some(id) => id.replace('/', "_"),
                        None => continue,
                    };

                    let is_cancelled = item.status.as_deref() == Some("cancelled");
                    let remote_updated = item
                        .updated
                        .as_deref()
                        .and_then(|u| chrono::DateTime::parse_from_rfc3339(u).ok())
                        .map(|d| d.with_timezone(&chrono::Utc));
                    let remote_created = item
                        .created
                        .as_deref()
                        .and_then(|c| chrono::DateTime::parse_from_rfc3339(c).ok())
                        .map(|d| d.with_timezone(&chrono::Utc));

                    let mut matched_key = None;
                    if local_events.contains_key(&uid) {
                        matched_key = Some(uid.clone());
                    } else if let Some(ref ical) = item.ical_uid {
                        for (k, v) in &local_events {
                            if v.uid == *ical {
                                matched_key = Some(k.clone());
                                break;
                            }
                        }
                    }

                    if let Some(key) = matched_key
                        && let Some(local_ev) = local_events.remove(&key)
                    {

                        if is_cancelled {
                            let should_delete = match (local_ev.last_modified, remote_updated) {
                                (Some(local_mod), Some(rem_mod)) => rem_mod >= local_mod,
                                _ => true,
                            };

                            if should_delete {
                                let _ = crate::store::ics::IcsParser::delete_file(&local_ev.uid, &cal_dir);
                                total_synced += 1;
                            } else if !read_only
                                && let Ok((new_id, new_up)) = create_remote_event(remote_cal_id, &local_ev)
                            {
                                if new_id != local_ev.uid {
                                    let _ = crate::store::ics::IcsParser::delete_file(&local_ev.uid, &cal_dir);
                                    let mut ev = local_ev.clone();
                                    ev.uid = new_id;
                                    ev.last_modified = Some(new_up);
                                    let _ = crate::store::ics::IcsParser::write_to_file(&ev, &cal_dir);
                                }
                                total_synced += 1;
                            }
                            continue;
                        }

                        if let Ok((rem_start, rem_all_day)) = parse_google_datetime(&item)
                            && let Ok(rem_end) = parse_google_end_datetime(&item, rem_start, rem_all_day)
                        {
                            let rem_summary = item.summary.as_deref().unwrap_or("(No title)");
                            let rem_desc = item.description.as_deref().unwrap_or("");
                            let rem_loc = item.location.as_deref().unwrap_or("");
                            let loc_desc = local_ev.description.as_deref().unwrap_or("");
                            let loc_loc = local_ev.location.as_deref().unwrap_or("");

                            let content_identical = local_ev.summary == rem_summary
                                && loc_desc == rem_desc
                                && loc_loc == rem_loc
                                && local_ev.start == rem_start
                                && local_ev.end == rem_end
                                && local_ev.all_day == rem_all_day;

                            if content_identical {
                                // Content is identical, ensure local timestamp matches remote
                                if local_ev.last_modified != remote_updated {
                                    let mut synced_ev = local_ev.clone();
                                    synced_ev.last_modified = remote_updated;
                                    let _ = crate::store::ics::IcsParser::write_to_file(&synced_ev, &cal_dir);
                                }
                                continue;
                            }

                            // Content differs! Conflict resolution based on timestamps
                            let is_local_newer = match (local_ev.last_modified, remote_updated) {
                                (Some(local_mod), Some(rem_mod)) => local_mod > rem_mod + chrono::Duration::seconds(2),
                                (Some(_), None) => true,
                                _ => false,
                            };

                            if is_local_newer && !read_only {
                                // Local has newer changes -> push to Google
                                match update_remote_event(remote_cal_id, &local_ev) {
                                    Ok(new_up) => {
                                        let mut updated_ev = local_ev.clone();
                                        updated_ev.last_modified = Some(new_up);
                                        let _ = crate::store::ics::IcsParser::write_to_file(&updated_ev, &cal_dir);
                                        total_synced += 1;
                                    }
                                    Err(e) => {
                                        if verbose {
                                            eprintln!("Warning: Failed to update event on Google: {}", e);
                                        }
                                    }
                                }
                            } else {
                                // Remote is newer (or tie) -> pull from Google
                                let event = crate::store::ics::Event {
                                    uid: uid.clone(),
                                    calendar_id: self.calendar_id.clone(),
                                    summary: rem_summary.to_string(),
                                    description: item.description,
                                    location: item.location,
                                    start: rem_start,
                                    end: rem_end,
                                    all_day: rem_all_day,
                                    rrule: None,
                                    last_modified: remote_updated,
                                    created: remote_created,
                                };
                                if local_ev.uid != event.uid {
                                    let _ = crate::store::ics::IcsParser::delete_file(&local_ev.uid, &cal_dir);
                                }
                                crate::store::ics::IcsParser::write_to_file(&event, &cal_dir)?;
                                total_synced += 1;
                            }
                        }
                    } else if !is_cancelled
                        && let Ok((start, all_day)) = parse_google_datetime(&item)
                        && let Ok(end) = parse_google_end_datetime(&item, start, all_day)
                    {
                        let event = crate::store::ics::Event {
                            uid,
                            calendar_id: self.calendar_id.clone(),
                            summary: item.summary.unwrap_or_else(|| "(No title)".to_string()),
                            description: item.description,
                            location: item.location,
                            start,
                            end,
                            all_day,
                            rrule: None,
                            last_modified: remote_updated,
                            created: remote_created,
                        };
                        crate::store::ics::IcsParser::write_to_file(&event, &cal_dir)?;
                        total_synced += 1;
                    }
                }
            }

            if let Some(token) = resp.next_page_token
                && !token.is_empty()
            {
                next_page_token = Some(token);
                continue;
            }
            break;
        }

        if !read_only {
            for (_uid, local_ev) in local_events {
                // Only push events newly created locally in rescal (identifiable by standard UUID format)
                if uuid::Uuid::parse_str(&local_ev.uid).is_ok() {
                    match create_remote_event(remote_cal_id, &local_ev) {
                        Ok((new_id, new_up)) => {
                            let _ = crate::store::ics::IcsParser::delete_file(&local_ev.uid, &cal_dir);
                            let mut ev = local_ev.clone();
                            ev.uid = new_id;
                            ev.last_modified = Some(new_up);
                            let _ = crate::store::ics::IcsParser::write_to_file(&ev, &cal_dir);
                            total_synced += 1;
                        }
                        Err(e) => {
                            if verbose {
                                eprintln!("Warning: Failed to push local event '{}' to Google: {}", local_ev.summary, e);
                            }
                        }
                    }
                }
            }
        }

        Ok(total_synced)
    }
}

fn parse_google_datetime(item: &GoogleApiEvent) -> Result<(chrono::NaiveDateTime, bool)> {
    if let Some(st) = &item.start {
        if let Some(dt_str) = &st.date_time {
            let dt = chrono::DateTime::parse_from_rfc3339(dt_str)
                .map(|d| d.with_timezone(&chrono::Local).naive_local())
                .or_else(|_| chrono::NaiveDateTime::parse_from_str(dt_str, "%Y-%m-%dT%H:%M:%S"))
                .map_err(|e| anyhow::anyhow!("Failed to parse start dateTime '{}': {}", dt_str, e))?;
            Ok((dt, false))
        } else if let Some(d_str) = &st.date {
            let d = chrono::NaiveDate::parse_from_str(d_str, "%Y-%m-%d")
                .map_err(|e| anyhow::anyhow!("Failed to parse start date '{}': {}", d_str, e))?;
            Ok((d.and_hms_opt(0, 0, 0).unwrap_or_default(), true))
        } else {
            bail!("Start date/time missing")
        }
    } else {
        bail!("Start field missing")
    }
}

fn parse_google_end_datetime(
    item: &GoogleApiEvent,
    start: chrono::NaiveDateTime,
    all_day: bool,
) -> Result<chrono::NaiveDateTime> {
    if let Some(en) = &item.end {
        if let Some(dt_str) = &en.date_time {
            let dt = chrono::DateTime::parse_from_rfc3339(dt_str)
                .map(|d| d.with_timezone(&chrono::Local).naive_local())
                .or_else(|_| chrono::NaiveDateTime::parse_from_str(dt_str, "%Y-%m-%dT%H:%M:%S"))
                .unwrap_or_else(|_| start + chrono::Duration::hours(1));
            Ok(dt)
        } else if let Some(d_str) = &en.date {
            let d = chrono::NaiveDate::parse_from_str(d_str, "%Y-%m-%d")
                .map_err(|e| anyhow::anyhow!("Failed to parse end date '{}': {}", d_str, e))?;
            Ok(d.and_hms_opt(0, 0, 0).unwrap_or_default())
        } else {
            Ok(if all_day {
                start + chrono::Duration::days(1)
            } else {
                start + chrono::Duration::hours(1)
            })
        }
    } else {
        Ok(if all_day {
            start + chrono::Duration::days(1)
        } else {
            start + chrono::Duration::hours(1)
        })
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

    #[test]
    fn test_url_decode() {
        assert_eq!(url_decode("4%2F0AVMBs123%2Btest"), "4/0AVMBs123+test");
        assert_eq!(url_decode("hello+world"), "hello world");
    }

    #[test]
    fn test_extract_auth_code() {
        let req = "GET /?code=4/0AVMBs999_sample_code&scope=https://www.googleapis.com/auth/calendar HTTP/1.1\r\nHost: 127.0.0.1:8085\r\n\r\n";
        let code = extract_auth_code(req).unwrap();
        assert_eq!(code, "4/0AVMBs999_sample_code");

        let req_error = "GET /?error=access_denied HTTP/1.1\r\nHost: 127.0.0.1:8085\r\n\r\n";
        assert!(extract_auth_code(req_error).is_err());
    }
}

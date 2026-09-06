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
  <title>calres - Authorization Successful</title>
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
    <p>Your Google Calendar account has been successfully authorized for <strong>calres</strong>.</p>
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
<head><meta charset="utf-8"><title>calres - Authorization Failed</title></head>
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

/// Loads saved Google OAuth tokens from $XDG_DATA_HOME/calres/google_tokens.json if present
pub fn load_google_tokens() -> Result<GoogleTokens> {
    let data_dir = crate::config::Config::calendars_dir()?.parent().unwrap().to_path_buf();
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

/// Securely saves Google OAuth tokens into $XDG_DATA_HOME/calres/google_tokens.json (mode 0600)
pub fn save_google_tokens(tokens: &GoogleTokens) -> Result<std::path::PathBuf> {
    let data_dir = crate::config::Config::calendars_dir()?.parent().unwrap().to_path_buf();
    let token_path = data_dir.join("google_tokens.json");

    let json = serde_json::to_string_pretty(tokens)?;
    std::fs::write(&token_path, json)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = std::fs::Permissions::from_mode(0o600);
        let _ = std::fs::set_permissions(&token_path, perms);
    }

    Ok(token_path)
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

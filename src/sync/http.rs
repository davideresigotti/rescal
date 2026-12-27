//! Minimal blocking HTTP client shared by the Google and CalDAV providers.
//!
//! Built on `ureq` (no async runtime). TLS certificates are verified against
//! the operating system trust store, so self-hosted servers behind a private
//! CA work once that CA is installed system-wide. Credentials travel only in
//! request headers — never in process arguments or logs.

use crate::error::CalendarError;
use std::time::Duration;
use ureq::http::Request;

/// Generous bound for a single response body (a full Google listing page).
const MAX_BODY_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Response {
    pub status: u16,
    headers: Vec<(String, String)>,
    pub body: String,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn is_redirect(&self) -> bool {
        matches!(self.status, 301 | 302 | 303 | 307 | 308)
    }
}

#[derive(Clone)]
pub struct Http {
    agent: ureq::Agent,
}

impl Default for Http {
    fn default() -> Self {
        Self::new()
    }
}

impl Http {
    pub fn new() -> Self {
        let tls = ureq::tls::TlsConfig::builder()
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .allow_non_standard_methods(true)
            .timeout_global(Some(Duration::from_secs(60)))
            .user_agent(concat!("rescal/", env!("CARGO_PKG_VERSION")))
            .tls_config(tls)
            .build();
        Self {
            agent: ureq::Agent::new_with_config(config),
        }
    }

    /// Sends a request. Non-2xx statuses are returned as normal responses;
    /// only transport failures (DNS, TLS, timeouts, ...) become errors.
    pub fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
    ) -> Result<Response, CalendarError> {
        let network = |detail: String| CalendarError::Network {
            url: redact_query(url),
            detail,
        };
        let mut builder = Request::builder().method(method).uri(url);
        for (k, v) in headers {
            builder = builder.header(*k, *v);
        }
        let result = match body {
            Some(bytes) => builder
                .body(bytes.to_vec())
                .map_err(|e| network(e.to_string()))
                .and_then(|req| self.agent.run(req).map_err(|e| network(e.to_string()))),
            None => builder
                .body(())
                .map_err(|e| network(e.to_string()))
                .and_then(|req| self.agent.run(req).map_err(|e| network(e.to_string()))),
        };
        let mut response = result?;
        let status = response.status().as_u16();
        let headers = response
            .headers()
            .iter()
            .filter_map(|(k, v)| Some((k.as_str().to_string(), v.to_str().ok()?.to_string())))
            .collect();
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_BODY_BYTES)
            .read_to_string()
            .map_err(|e| network(format!("failed to read response body: {}", e)))?;
        Ok(Response {
            status,
            headers,
            body,
        })
    }
}

/// Drops the query string so tokens or cursors never end up in messages.
pub fn redact_query(url: &str) -> String {
    url.split('?').next().unwrap_or(url).to_string()
}

/// RFC 3986 percent-encoding of everything but unreserved characters.
pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for b in input.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Decodes percent-encoding (and `+` as space, for query strings).
pub fn url_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                (Some(hi), Some(lo)) => {
                    out.push((hi * 16 + lo) as u8);
                    i += 3;
                    continue;
                }
                _ => out.push(b'%'),
            },
            b'+' => out.push(b' '),
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `application/x-www-form-urlencoded` body.
pub fn form_encode(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", url_encode(k), url_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// `scheme://host[:port]` of an absolute URL.
pub fn origin(url: &str) -> &str {
    let after_scheme = url.find("://").map_or(0, |i| i + 3);
    match url[after_scheme..].find('/') {
        Some(slash) => &url[..after_scheme + slash],
        None => url,
    }
}

/// Resolves an `href` from a server response against the URL it came from.
pub fn resolve(base: &str, href: &str) -> String {
    if href.starts_with("http://") || href.starts_with("https://") {
        href.to_string()
    } else if href.starts_with('/') {
        format!("{}{}", origin(base), href)
    } else {
        let dir = match base.rfind('/') {
            Some(i) if i >= origin(base).len() => &base[..=i],
            _ => base,
        };
        let sep = if dir.ends_with('/') { "" } else { "/" };
        format!("{}{}{}", dir, sep, href)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoding_roundtrip() {
        assert_eq!(url_encode("a b/c@d"), "a%20b%2Fc%40d");
        assert_eq!(url_decode("4%2F0abc+x"), "4/0abc x");
        assert_eq!(url_decode("100%"), "100%");
        assert_eq!(url_decode("%zz"), "%zz");
        assert_eq!(
            form_encode(&[("a", "1 2"), ("b", "x&y")]),
            "a=1%202&b=x%26y"
        );
    }

    #[test]
    fn url_helpers() {
        assert_eq!(
            origin("https://dav.example.com:8443/remote.php/dav/"),
            "https://dav.example.com:8443"
        );
        assert_eq!(origin("https://dav.example.com"), "https://dav.example.com");
        assert_eq!(
            resolve("https://h.example.com/a/b/", "/x/y.ics"),
            "https://h.example.com/x/y.ics"
        );
        assert_eq!(
            resolve("https://h.example.com/a/b/", "y.ics"),
            "https://h.example.com/a/b/y.ics"
        );
        assert_eq!(
            resolve("https://h.example.com/a/b/", "https://o.example.com/z"),
            "https://o.example.com/z"
        );
        assert_eq!(
            redact_query("https://h.example.com/p?token=abc"),
            "https://h.example.com/p"
        );
    }
}

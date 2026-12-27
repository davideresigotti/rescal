//! CalDAV (Radicale) synchronization provider.
//!
//! Speaks WebDAV / CalDAV to a collection URL using the system `curl` binary,
//! mirroring the transport style of the Google provider. Credentials are stored
//! outside `config.toml` in `$XDG_DATA_HOME/rescal/caldav_credentials.json`
//! with mode `0600`.

use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

static STATE_LOCK: Mutex<()> = Mutex::new(());

use crate::config::{CalendarConfig, Config};
use crate::store::ics::{Event, IcsParser};
use crate::sync::google::url_encode;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CaldavCredential {
    pub password: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ca_cert: Option<String>,
}

fn data_root() -> Result<PathBuf> {
    let cal_dir = Config::calendars_dir()?;
    cal_dir
        .parent()
        .map(|p| p.to_path_buf())
        .context("Could not resolve rescal data directory")
}

fn credentials_path() -> Result<PathBuf> {
    Ok(data_root()?.join("caldav_credentials.json"))
}

fn load_credentials_map() -> Result<HashMap<String, CaldavCredential>> {
    let path = credentials_path()?;
    if !path.exists() {
        return Ok(HashMap::new());
    }
    let content = fs::read_to_string(&path)
        .with_context(|| format!("Failed to read CalDAV credentials {:?}", path))?;
    if content.trim().is_empty() {
        return Ok(HashMap::new());
    }
    serde_json::from_str(&content)
        .with_context(|| format!("Failed to parse CalDAV credentials {:?}", path))
}

fn save_credentials_map(map: &HashMap<String, CaldavCredential>) -> Result<()> {
    let path = credentials_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(map)?;
    let tmp = path.with_extension("json.tmp");
    write_secret_file(&tmp, json.as_bytes())?;
    fs::rename(&tmp, &path)?;
    Ok(())
}

fn write_secret_file(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut opts = fs::OpenOptions::new();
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
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn escape_curl_config_value(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str(r"\\"),
            '"' => out.push_str(r#"\""#),
            '\r' | '\n' => {}
            _ => out.push(c),
        }
    }
    out
}

pub fn save_caldav_credential(
    auth_service: &str,
    password: &str,
    ca_cert: Option<&str>,
) -> Result<PathBuf> {
    let mut map = load_credentials_map()?;
    map.insert(
        auth_service.to_string(),
        CaldavCredential {
            password: password.to_string(),
            ca_cert: ca_cert.map(|s| s.to_string()),
        },
    );
    save_credentials_map(&map)?;
    credentials_path()
}

pub fn load_caldav_credential(auth_service: &str) -> Result<CaldavCredential> {
    let map = load_credentials_map()?;
    map.get(auth_service).cloned().ok_or_else(|| {
        anyhow::anyhow!(
            "CalDAV credentials for '{}' not found (run 'rescal login --caldav <url>')",
            auth_service
        )
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct CaldavState {
    #[serde(default)]
    calendars: HashMap<String, CalendarState>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct CalendarState {
    #[serde(default)]
    resources: HashMap<String, ResourceState>,
    #[serde(default)]
    ignored_hrefs: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ResourceState {
    pub href: String,
    #[serde(default)]
    pub etag: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_modified: Option<DateTime<Utc>>,
}

/// Returns true if the calendar has already completed at least one CalDAV sync.
pub fn has_synced_calendar(calendar_id: &str) -> bool {
    let _guard = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    load_state()
        .map(|s| s.calendars.contains_key(calendar_id))
        .unwrap_or(false)
}

fn state_path() -> Result<PathBuf> {
    let dir = Config::state_dir()?;
    fs::create_dir_all(&dir)?;
    Ok(dir.join("caldav_state.json"))
}

fn load_state() -> Result<CaldavState> {
    let path = state_path()?;
    if !path.exists() {
        return Ok(CaldavState::default());
    }
    let content = fs::read_to_string(&path)?;
    if content.trim().is_empty() {
        return Ok(CaldavState::default());
    }
    Ok(serde_json::from_str(&content).unwrap_or_default())
}

fn save_state(state: &CaldavState) -> Result<()> {
    let path = state_path()?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_string_pretty(state)?)?;
    fs::rename(&tmp, &path)?;
    Ok(())
}

fn pending_deletions_path() -> Result<PathBuf> {
    let dir = Config::state_dir()?;
    fs::create_dir_all(&dir)?;
    Ok(dir.join("caldav_pending_deletions.json"))
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct PendingDeletion {
    calendar_id: String,
    uid: String,
    #[serde(default)]
    href: Option<String>,
}

fn load_pending_deletions() -> Result<Vec<PendingDeletion>> {
    let path = pending_deletions_path()?;
    if !path.exists() {
        return Ok(Vec::new());
    }
    let content = fs::read_to_string(&path)?;
    if content.trim().is_empty() {
        return Ok(Vec::new());
    }
    Ok(serde_json::from_str(&content).unwrap_or_default())
}

fn save_pending_deletions(items: &[PendingDeletion]) -> Result<()> {
    let path = pending_deletions_path()?;
    fs::write(path, serde_json::to_string_pretty(items)?)?;
    Ok(())
}

pub fn queue_pending_deletion(calendar_id: &str, uid: &str) {
    let _guard = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let href = load_state()
        .ok()
        .and_then(|s| s.calendars.get(calendar_id).cloned())
        .and_then(|c| c.resources.get(uid).map(|r| r.href.clone()));
    let mut pending = load_pending_deletions().unwrap_or_default();
    if !pending
        .iter()
        .any(|p| p.calendar_id == calendar_id && p.uid == uid)
    {
        pending.push(PendingDeletion {
            calendar_id: calendar_id.to_string(),
            uid: uid.to_string(),
            href,
        });
        let _ = save_pending_deletions(&pending);
    }
}

fn record_resource(calendar_id: &str, uid: &str, resource: ResourceState) {
    let _guard = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Ok(mut state) = load_state() {
        let cal = state
            .calendars
            .entry(calendar_id.to_string())
            .or_default();
        cal.resources.insert(uid.to_string(), resource);
        let _ = save_state(&state);
    }
}

fn lookup_resource(calendar_id: &str, uid: &str) -> Option<ResourceState> {
    let _guard = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    load_state()
        .ok()
        .and_then(|s| s.calendars.get(calendar_id).cloned())
        .and_then(|c| c.resources.get(uid).cloned())
}

fn remove_resource(calendar_id: &str, uid: &str) {
    let _guard = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Ok(mut state) = load_state()
        && let Some(cal) = state.calendars.get_mut(calendar_id)
    {
        cal.resources.remove(uid);
        let _ = save_state(&state);
    }
}

fn url_origin(url: &str) -> String {
    if let Some(pos) = url.find("://") {
        let after = &url[pos + 3..];
        if let Some(slash) = after.find('/') {
            return url[..pos + 3 + slash].to_string();
        }
        return url.trim_end_matches('/').to_string();
    }
    String::new()
}

fn url_path(url: &str) -> String {
    if let Some(pos) = url.find("://") {
        let after = &url[pos + 3..];
        match after.find('/') {
            Some(slash) => after[slash..].to_string(),
            None => "/".to_string(),
        }
    } else if url.starts_with('/') {
        url.to_string()
    } else {
        format!("/{}", url)
    }
}

fn encode_path_segment(segment: &str) -> String {
    url_encode(segment)
}

fn xml_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(index) = rest.find('&') {
        out.push_str(&rest[..index]);
        let tail = &rest[index..];
        let (decoded, remainder) = if let Some(t) = tail.strip_prefix("&amp;") {
            ('&', t)
        } else if let Some(t) = tail.strip_prefix("&lt;") {
            ('<', t)
        } else if let Some(t) = tail.strip_prefix("&gt;") {
            ('>', t)
        } else if let Some(t) = tail.strip_prefix("&quot;") {
            ('"', t)
        } else if let Some(t) = tail.strip_prefix("&apos;") {
            ('\'', t)
        } else if let Some(after) = tail.strip_prefix("&#") {
            if let Some(end) = after.find(';') {
                let digits = &after[..end];
                let code = if let Some(hex) = digits.strip_prefix(['x', 'X']) {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    digits.parse::<u32>().ok()
                };
                if let Some(ch) = code.and_then(char::from_u32) {
                    (ch, &after[end + 1..])
                } else {
                    out.push('&');
                    rest = &tail[1..];
                    continue;
                }
            } else {
                out.push('&');
                rest = &tail[1..];
                continue;
            }
        } else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        out.push(decoded);
        rest = remainder;
    }
    out.push_str(rest);
    out
}

/// Tolerant zero-copy XML scanner, matching local element names regardless of prefix.
struct XmlElement<'a> {
    local: &'a str,
    attrs: Vec<(&'a str, &'a str)>,
    inner: &'a str,
}

struct OpenElement<'a> {
    local: &'a str,
    attrs: Vec<(&'a str, &'a str)>,
    inner_start: usize,
}

fn scan_elements<'a>(xml: &'a str) -> Vec<XmlElement<'a>> {
    let mut elements = Vec::new();
    let mut stack: Vec<OpenElement<'a>> = Vec::new();
    let mut pos = 0usize;
    while let Some(offset) = xml[pos..].find('<') {
        let tag_start = pos + offset;
        let rest = &xml[tag_start..];
        if rest.starts_with("<!--") {
            match rest.find("-->") {
                Some(end) => pos = tag_start + end + 3,
                None => break,
            }
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            match rest.find("]]>") {
                Some(end) => pos = tag_start + end + 3,
                None => break,
            }
            continue;
        }
        if rest.starts_with("<?") {
            match rest.find("?>") {
                Some(end) => pos = tag_start + end + 2,
                None => break,
            }
            continue;
        }
        if rest.starts_with("<!") {
            match rest.find('>') {
                Some(end) => pos = tag_start + end + 1,
                None => break,
            }
            continue;
        }
        let closing = rest.starts_with("</");
        let name_start = tag_start + if closing { 2 } else { 1 };
        let bytes = xml.as_bytes();
        let mut quote: Option<u8> = None;
        let mut end: Option<usize> = None;
        let mut cursor = name_start;
        while cursor < bytes.len() {
            let byte = bytes[cursor];
            match quote {
                Some(open) if byte == open => quote = None,
                Some(_) => {}
                None => match byte {
                    b'"' | b'\'' => quote = Some(byte),
                    b'>' => {
                        end = Some(cursor);
                        break;
                    }
                    _ => {}
                },
            }
            cursor += 1;
        }
        let Some(tag_end) = end else { return elements };
        if closing {
            let local = local_name(xml[name_start..tag_end].trim());
            if let Some(index) = stack.iter().rposition(|open| open.local == local) {
                let open = stack.remove(index);
                elements.push(XmlElement {
                    local: open.local,
                    attrs: open.attrs,
                    inner: &xml[open.inner_start..tag_start],
                });
            }
        } else {
            let head = xml[name_start..tag_end]
                .strip_suffix('/')
                .unwrap_or(&xml[name_start..tag_end]);
            let (local, attrs) = tag_head(head);
            if bytes[tag_end - 1] == b'/' {
                elements.push(XmlElement {
                    local,
                    attrs,
                    inner: "",
                });
            } else {
                stack.push(OpenElement {
                    local,
                    attrs,
                    inner_start: tag_end + 1,
                });
            }
        }
        pos = tag_end + 1;
    }
    elements
}

fn tag_head(head: &str) -> (&str, Vec<(&str, &str)>) {
    let mut tokens = split_outside_quotes(head).into_iter();
    let name = tokens.next().unwrap_or_default();
    let mut attrs = Vec::new();
    for token in tokens {
        if let Some((attr, value)) = token.split_once('=') {
            attrs.push((attr, unquote(value.trim())));
        }
    }
    (local_name(name), attrs)
}

fn split_outside_quotes(text: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut quote: Option<char> = None;
    let mut start = 0usize;
    for (index, ch) in text.char_indices() {
        match quote {
            Some(open) if ch == open => quote = None,
            Some(_) => {}
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch.is_whitespace() => {
                if start < index {
                    tokens.push(&text[start..index]);
                }
                start = index + ch.len_utf8();
            }
            None => {}
        }
    }
    if start < text.len() {
        tokens.push(&text[start..]);
    }
    tokens
}

fn unquote(value: &str) -> &str {
    for quote in ['"', '\''] {
        if let Some(stripped) = value.strip_prefix(quote)
            && let Some(inner) = stripped.strip_suffix(quote)
        {
            return inner;
        }
    }
    value
}

fn local_name(qualified: &str) -> &str {
    match qualified.rsplit_once(':') {
        Some((_, local)) => local,
        None => qualified,
    }
}

fn element_text(inner: &str) -> String {
    let mut out = String::with_capacity(inner.len());
    let mut rest = inner;
    while let Some(index) = rest.find('<') {
        out.push_str(&rest[..index]);
        let Some(end) = rest[index..].find('>') else {
            return out.trim().to_string();
        };
        rest = &rest[index + end + 1..];
    }
    out.push_str(rest);
    out.trim().to_string()
}

fn character_data(inner: &str) -> String {
    const OPEN: &str = "<![CDATA[";
    const CLOSE: &str = "]]>";
    let mut out = String::with_capacity(inner.len());
    let mut rest = inner;
    while let Some(start) = rest.find(OPEN) {
        out.push_str(&xml_unescape(&rest[..start]));
        let body = &rest[start + OPEN.len()..];
        match body.find(CLOSE) {
            Some(end) => {
                out.push_str(&body[..end]);
                rest = &body[end + CLOSE.len()..];
            }
            None => {
                out.push_str(body);
                rest = "";
            }
        }
    }
    out.push_str(&xml_unescape(rest));
    out.trim().to_string()
}

fn last_path_segment(href: &str) -> &str {
    let trimmed = href.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

pub fn propfind_collections_body() -> String {
    r#"<?xml version="1.0" encoding="utf-8"?>
<D:propfind xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
  <D:prop>
    <D:resourcetype/>
    <D:displayname/>
    <C:supported-calendar-component-set/>
  </D:prop>
</D:propfind>
"#
    .to_string()
}

pub fn report_events_body() -> String {
    r#"<?xml version="1.0" encoding="utf-8"?>
<C:calendar-query xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
  <D:prop>
    <D:getetag/>
    <C:calendar-data/>
  </D:prop>
  <C:filter>
    <C:comp-filter name="VCALENDAR">
      <C:comp-filter name="VEVENT"/>
    </C:comp-filter>
  </C:filter>
</C:calendar-query>
"#
    .to_string()
}

pub fn report_etags_body() -> String {
    r#"<?xml version="1.0" encoding="utf-8"?>
<C:calendar-query xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
  <D:prop>
    <D:getetag/>
  </D:prop>
  <C:filter>
    <C:comp-filter name="VCALENDAR">
      <C:comp-filter name="VEVENT"/>
    </C:comp-filter>
  </C:filter>
</C:calendar-query>
"#
    .to_string()
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

pub fn report_multiget_body(hrefs: &[String]) -> String {
    let mut body = String::from(
        r#"<?xml version="1.0" encoding="utf-8"?>
<C:calendar-multiget xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
  <D:prop>
    <D:getetag/>
    <C:calendar-data/>
  </D:prop>
"#,
    );
    for href in hrefs {
        body.push_str("  <D:href>");
        body.push_str(&xml_escape(href));
        body.push_str("</D:href>\n");
    }
    body.push_str("</C:calendar-multiget>\n");
    body
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EtagItem {
    pub href: String,
    pub etag: String,
}

pub fn parse_etag_report(xml: &str) -> Vec<EtagItem> {
    let mut items = Vec::new();
    for response in scan_elements(xml).iter().filter(|e| e.local == "response") {
        let props = scan_elements(response.inner);
        let Some(href) = props.iter().find(|e| e.local == "href") else {
            continue;
        };
        let Some(etag) = props.iter().find(|e| e.local == "getetag") else {
            continue;
        };
        let href = element_text(href.inner);
        let etag = element_text(etag.inner);
        if href.is_empty() || etag.is_empty() {
            continue;
        }
        items.push(EtagItem { href, etag });
    }
    items
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaldavCollection {
    pub href: String,
    pub slug: String,
    pub display_name: Option<String>,
    pub supports_vevent: bool,
}

pub fn parse_collections(xml: &str) -> Vec<CaldavCollection> {
    let mut collections = Vec::new();
    for response in scan_elements(xml).iter().filter(|e| e.local == "response") {
        let props = scan_elements(response.inner);
        let Some(href) = props.iter().find(|e| e.local == "href") else {
            continue;
        };
        let href = element_text(href.inner);
        if href.is_empty() {
            continue;
        }
        let Some(resourcetype) = props.iter().find(|e| e.local == "resourcetype") else {
            continue;
        };
        if !scan_elements(resourcetype.inner)
            .iter()
            .any(|e| e.local == "collection")
        {
            continue;
        }
        let display_name = props
            .iter()
            .find(|e| e.local == "displayname")
            .map(|e| element_text(e.inner))
            .filter(|t| !t.is_empty())
            .map(|t| xml_unescape(&t));
        let supports_vevent = props
            .iter()
            .find(|e| e.local == "supported-calendar-component-set")
            .map(|set| {
                scan_elements(set.inner).iter().any(|comp| {
                    comp.local == "comp"
                        && comp.attrs.iter().any(|(name, value)| {
                            *name == "name" && value.eq_ignore_ascii_case("VEVENT")
                        })
                })
            })
            .unwrap_or(false);
        collections.push(CaldavCollection {
            slug: last_path_segment(&href).to_string(),
            href,
            display_name,
            supports_vevent,
        });
    }
    collections
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportItem {
    pub href: String,
    pub name: String,
    pub etag: String,
    pub data: String,
}

pub fn parse_report(xml: &str) -> Vec<ReportItem> {
    let mut items = Vec::new();
    for response in scan_elements(xml).iter().filter(|e| e.local == "response") {
        let props = scan_elements(response.inner);
        let Some(href) = props.iter().find(|e| e.local == "href") else {
            continue;
        };
        let Some(etag) = props.iter().find(|e| e.local == "getetag") else {
            continue;
        };
        let href = element_text(href.inner);
        let etag = element_text(etag.inner);
        if href.is_empty() || etag.is_empty() {
            continue;
        }
        let name = last_path_segment(&href);
        let name = name.strip_suffix(".ics").unwrap_or(name).to_string();
        let data = props
            .iter()
            .find(|e| e.local == "calendar-data")
            .map(|e| character_data(e.inner))
            .unwrap_or_default();
        items.push(ReportItem {
            href,
            name,
            etag,
            data,
        });
    }
    items
}

#[derive(Debug)]
struct HttpResponse {
    status: u16,
    body: String,
    etag: Option<String>,
}

fn extract_etag(headers: &str) -> Option<String> {
    for line in headers.lines() {
        if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("etag")
        {
            let v = value.trim();
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

fn curl_request(
    method: &str,
    url: &str,
    username: &str,
    password: &str,
    ca_cert: Option<&str>,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> Result<HttpResponse> {
    let tmp_dir = std::env::temp_dir().join(format!("rescal-http-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp_dir, fs::Permissions::from_mode(0o700));
    }
    let body_path = tmp_dir.join("body");
    let resp_path = tmp_dir.join("response");
    let header_path = tmp_dir.join("headers");
    let cfg_path = tmp_dir.join("curl.cfg");
    let curl_cfg = format!(
        "user = \"{}:{}\"\n",
        escape_curl_config_value(username),
        escape_curl_config_value(password)
    );
    write_secret_file(&cfg_path, curl_cfg.as_bytes())?;
    if let Some(data) = body {
        fs::write(&body_path, data)?;
    }

    let mut cmd = std::process::Command::new("curl");
    cmd.arg("-sS")
        .arg("--max-time")
        .arg("60")
        .arg("--connect-timeout")
        .arg("10")
        .arg("-K")
        .arg(&cfg_path)
        .arg("-X")
        .arg(method)
        .arg("-H")
        .arg("Expect:")
        .arg("-D")
        .arg(&header_path)
        .arg("-o")
        .arg(&resp_path)
        .arg("-w")
        .arg("%{http_code}");
    if let Some(ca) = ca_cert.filter(|c| !c.trim().is_empty()) {
        cmd.arg("--cacert").arg(ca);
    }
    for (name, value) in headers {
        cmd.arg("-H").arg(format!("{}: {}", name, value));
    }
    if body.is_some() {
        cmd.arg("--data-binary")
            .arg(format!("@{}", body_path.display()));
    }
    cmd.arg(url).stdin(std::process::Stdio::null());

    let output = cmd
        .output()
        .map_err(|e| anyhow::anyhow!("Failed to execute curl for CalDAV request: {}", e))?;
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    let status: u16 = stdout
        .trim()
        .parse()
        .map_err(|_| anyhow::anyhow!("Invalid HTTP status from curl: '{}' ({})", stdout, stderr))?;
    let response_body = fs::read_to_string(&resp_path).unwrap_or_default();
    let response_headers = fs::read_to_string(&header_path).unwrap_or_default();
    let _ = fs::remove_dir_all(&tmp_dir);

    if !output.status.success() && status == 0 {
        bail!("curl CalDAV request failed: {}", stderr);
    }
    if status == 401 || status == 403 {
        bail!("CalDAV authentication failed (HTTP {})", status);
    }
    Ok(HttpResponse {
        status,
        body: response_body,
        etag: extract_etag(&response_headers),
    })
}

pub struct CaldavClient {
    pub calendar_id: String,
    pub calendar_url: String,
    pub username: String,
    pub auth_service: String,
    pub password: String,
    pub ca_cert: Option<String>,
}

impl CaldavClient {
    pub fn from_config(cal: &CalendarConfig) -> Result<Self> {
        let calendar_url = cal
            .url
            .clone()
            .filter(|u| !u.trim().is_empty())
            .ok_or_else(|| anyhow::anyhow!("CalDAV calendar '{}' has no url configured", cal.id))?;
        let auth_service = cal
            .auth_service
            .clone()
            .unwrap_or_else(|| "rescal_caldav".to_string());
        let credential = load_caldav_credential(&auth_service)?;
        Ok(Self {
            calendar_id: cal.id.clone(),
            calendar_url: calendar_url.trim_end_matches('/').to_string() + "/",
            username: cal.user.clone().unwrap_or_default(),
            auth_service,
            password: credential.password,
            ca_cert: credential.ca_cert,
        })
    }

    pub fn new_with_password(
        calendar_id: &str,
        calendar_url: &str,
        username: &str,
        auth_service: &str,
        password: &str,
        ca_cert: Option<&str>,
    ) -> Self {
        Self {
            calendar_id: calendar_id.to_string(),
            calendar_url: calendar_url.trim_end_matches('/').to_string() + "/",
            username: username.to_string(),
            auth_service: auth_service.to_string(),
            password: password.to_string(),
            ca_cert: ca_cert.map(|s| s.to_string()),
        }
    }

    fn request(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&str>,
    ) -> Result<HttpResponse> {
        curl_request(
            method,
            url,
            &self.username,
            &self.password,
            self.ca_cert.as_deref(),
            headers,
            body,
        )
    }

    fn resolve_url(&self, href: &str) -> String {
        if href.starts_with("http://") || href.starts_with("https://") {
            href.to_string()
        } else {
            format!("{}{}", url_origin(&self.calendar_url), href)
        }
    }

    fn new_resource_href(&self, uid: &str) -> String {
        let base_path = url_path(&self.calendar_url);
        let base = if base_path.ends_with('/') {
            base_path
        } else {
            format!("{}/", base_path)
        };
        let name = format!("{}.ics", IcsParser::file_name_for_uid(uid));
        format!("{}{}", base, encode_path_segment(&name))
    }

    fn list_remote(&self) -> Result<Vec<ReportItem>> {
        let body = report_events_body();
        let resp = self.request(
            "REPORT",
            &self.calendar_url,
            &[
                ("Depth", "1"),
                ("Content-Type", "application/xml; charset=utf-8"),
            ],
            Some(&body),
        )?;
        if resp.status == 404 {
            bail!("CalDAV collection not found: {}", self.calendar_url);
        }
        if resp.status != 207 {
            bail!("CalDAV REPORT failed with HTTP {}", resp.status);
        }
        Ok(parse_report(&resp.body))
    }

    fn list_remote_etags(&self) -> Result<Vec<EtagItem>> {
        let body = report_etags_body();
        let resp = self.request(
            "REPORT",
            &self.calendar_url,
            &[
                ("Depth", "1"),
                ("Content-Type", "application/xml; charset=utf-8"),
            ],
            Some(&body),
        )?;
        if resp.status == 404 {
            bail!("CalDAV collection not found: {}", self.calendar_url);
        }
        if resp.status != 207 {
            bail!("CalDAV ETag REPORT failed with HTTP {}", resp.status);
        }
        Ok(parse_etag_report(&resp.body))
    }

    fn fetch_multiget(&self, hrefs: &[String]) -> Result<Vec<ReportItem>> {
        let mut out = Vec::with_capacity(hrefs.len());
        for chunk in hrefs.chunks(100) {
            let body = report_multiget_body(chunk);
            let resp = self.request(
                "REPORT",
                &self.calendar_url,
                &[
                    ("Depth", "1"),
                    ("Content-Type", "application/xml; charset=utf-8"),
                ],
                Some(&body),
            )?;
            if resp.status == 207 {
                out.extend(parse_report(&resp.body));
            } else {
                // Fallback to per-resource GET if server does not support multiget.
                for href in chunk {
                    if let Some((data, etag)) = self.get_raw_with_etag(href)? {
                        let name = last_path_segment(href);
                        let name = name.strip_suffix(".ics").unwrap_or(name).to_string();
                        out.push(ReportItem {
                            href: href.clone(),
                            name,
                            etag: etag.unwrap_or_default(),
                            data,
                        });
                    }
                }
            }
        }
        Ok(out)
    }

    fn get_raw_with_etag(&self, href: &str) -> Result<Option<(String, Option<String>)>> {
        let resp = self.request("GET", &self.resolve_url(href), &[], None)?;
        match resp.status {
            200 => Ok(Some((resp.body, resp.etag))),
            404 => Ok(None),
            status => bail!("CalDAV GET failed with HTTP {}", status),
        }
    }

    fn put_raw(
        &self,
        href: &str,
        ics: &str,
        if_match: Option<&str>,
        if_none_match: bool,
    ) -> Result<Option<String>> {
        let mut headers: Vec<(&str, &str)> = vec![("Content-Type", "text/calendar; charset=utf-8")];
        if let Some(etag) = if_match.filter(|e| !e.trim().is_empty()) {
            headers.push(("If-Match", etag));
        } else if if_none_match {
            headers.push(("If-None-Match", "*"));
        }
        let resp = self.request("PUT", &self.resolve_url(href), &headers, Some(ics))?;
        if !matches!(resp.status, 200 | 201 | 204) {
            bail!("CalDAV PUT failed with HTTP {}", resp.status);
        }
        Ok(resp.etag)
    }

    fn delete_href(&self, href: &str) -> Result<()> {
        let resp = self.request("DELETE", &self.resolve_url(href), &[], None)?;
        if matches!(resp.status, 200 | 204 | 404) {
            Ok(())
        } else {
            bail!("CalDAV DELETE failed with HTTP {}", resp.status)
        }
    }

    fn process_pending_deletions(&self) -> Result<()> {
        let pending = {
            let _guard = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            load_pending_deletions()?
        };
        if pending.is_empty() {
            return Ok(());
        }
        let mut remaining = Vec::new();
        let mut deleted_uids = Vec::new();
        for item in pending {
            if item.calendar_id != self.calendar_id {
                remaining.push(item);
                continue;
            }
            let href = item
                .href
                .clone()
                .unwrap_or_else(|| self.new_resource_href(&item.uid));
            match self.delete_href(&href) {
                Ok(()) => deleted_uids.push(item.uid),
                Err(_) => remaining.push(item),
            }
        }
        let _guard = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        save_pending_deletions(&remaining)?;
        if !deleted_uids.is_empty()
            && let Ok(mut state) = load_state()
            && let Some(cal) = state.calendars.get_mut(&self.calendar_id)
        {
            for uid in deleted_uids {
                cal.resources.remove(&uid);
            }
            let _ = save_state(&state);
        }
        Ok(())
    }

    /// Creates a new remote event. Returns the resource state and timestamp written.
    pub fn create_event(&self, event: &Event) -> Result<(ResourceState, DateTime<Utc>)> {
        let href = self.new_resource_href(&event.uid);
        let ics = IcsParser::serialize_to_ics_utc(event);
        let etag = self.put_raw(&href, &ics, None, true)?.unwrap_or_default();
        let last_modified = event.last_modified.unwrap_or_else(Utc::now);
        let resource = ResourceState {
            href,
            etag,
            last_modified: Some(last_modified),
        };
        record_resource(&self.calendar_id, &event.uid, resource.clone());
        Ok((resource, last_modified))
    }

    /// Updates an existing remote event, preserving unmanaged ICS properties.
    pub fn update_event(&self, event: &Event) -> Result<DateTime<Utc>> {
        let existing = lookup_resource(&self.calendar_id, &event.uid);
        let href = existing
            .as_ref()
            .map(|r| r.href.clone())
            .unwrap_or_else(|| self.new_resource_href(&event.uid));
        let (ics, fresh_etag) = match self.get_raw_with_etag(&href)? {
            Some((raw, etag)) => (IcsParser::merge_remote_ics(&raw, event), etag),
            None => (IcsParser::serialize_to_ics_utc(event), None),
        };
        let cached_etag = existing
            .as_ref()
            .map(|r| r.etag.as_str())
            .filter(|e| !e.is_empty());
        let if_match = fresh_etag.as_deref().or(cached_etag);
        let etag = self
            .put_raw(&href, &ics, if_match, existing.is_none() && fresh_etag.is_none())?
            .unwrap_or_else(|| if_match.unwrap_or_default().to_string());
        let last_modified = event.last_modified.unwrap_or_else(Utc::now);
        record_resource(
            &self.calendar_id,
            &event.uid,
            ResourceState {
                href,
                etag,
                last_modified: Some(last_modified),
            },
        );
        Ok(last_modified)
    }

    /// Deletes an event from the remote collection (or queues it if offline).
    pub fn delete_event(&self, uid: &str) -> Result<()> {
        let existing = lookup_resource(&self.calendar_id, uid);
        let href = existing
            .as_ref()
            .map(|r| r.href.clone())
            .unwrap_or_else(|| self.new_resource_href(uid));
        match self.delete_href(&href) {
            Ok(()) => {
                remove_resource(&self.calendar_id, uid);
                Ok(())
            }
            Err(e) => {
                queue_pending_deletion(&self.calendar_id, uid);
                Err(e)
            }
        }
    }

    /// Two-way synchronization of a collection using ETag-first incremental sync
    /// and last-modified conflict resolution.
    pub fn sync(&self, read_only: bool) -> Result<usize> {
        self.sync_with_verbosity(read_only, true)
    }

    pub fn sync_with_verbosity(&self, read_only: bool, verbose: bool) -> Result<usize> {
        let _ = self.process_pending_deletions();

        let cal_dir = Config::calendars_dir()?.join(&self.calendar_id);
        fs::create_dir_all(&cal_dir)?;

        let cal_state = {
            let _guard = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            load_state()?
                .calendars
                .remove(&self.calendar_id)
                .unwrap_or_default()
        };
        let previous_resources: HashSet<String> = cal_state.resources.keys().cloned().collect();

        let mut local_events: HashMap<String, Event> = HashMap::new();
        if cal_dir.exists() {
            for entry in fs::read_dir(&cal_dir)? {
                let entry = entry?;
                let path = entry.path();
                if path.extension().is_some_and(|e| e == "ics")
                    && let Ok(event) = IcsParser::parse_file(&path, &self.calendar_id)
                {
                    local_events.insert(event.uid.clone(), event);
                }
            }
        }

        let can_incremental = !cal_state.resources.is_empty()
            && cal_state
                .resources
                .values()
                .all(|r| r.last_modified.is_some());

        let mut total_synced = 0usize;
        let mut new_resources: HashMap<String, ResourceState> = HashMap::new();
        let mut new_ignored_hrefs: HashMap<String, String> = HashMap::new();

        let items = if can_incremental {
            let etag_items = self.list_remote_etags()?;
            let href_to_prev: HashMap<&str, (&str, &ResourceState)> = cal_state
                .resources
                .iter()
                .map(|(uid, res)| (res.href.as_str(), (uid.as_str(), res)))
                .collect();

            let mut to_fetch = Vec::new();
            for etag_item in etag_items {
                if cal_state.ignored_hrefs.get(&etag_item.href) == Some(&etag_item.etag) {
                    new_ignored_hrefs.insert(etag_item.href, etag_item.etag);
                    continue;
                }
                if let Some((uid, prev)) = href_to_prev.get(etag_item.href.as_str())
                    && prev.etag == etag_item.etag
                    && let Some(local_ev) = local_events.get(*uid)
                    && local_ev.last_modified == prev.last_modified
                {
                    local_events.remove(*uid);
                    new_resources.insert((*uid).to_string(), (*prev).clone());
                    continue;
                }
                to_fetch.push(etag_item.href);
            }

            if to_fetch.is_empty() {
                Vec::new()
            } else {
                self.fetch_multiget(&to_fetch)?
            }
        } else {
            self.list_remote()?
        };

        let mut remote_events: HashMap<String, (ReportItem, Event)> = HashMap::new();
        for mut item in items {
            if item.data.is_empty() {
                match self.get_raw_with_etag(&item.href)? {
                    Some((raw, etag)) => {
                        item.data = raw;
                        if item.etag.is_empty()
                            && let Some(e) = etag
                        {
                            item.etag = e;
                        }
                    }
                    None => continue,
                }
            }
            if IcsParser::has_recurrence_id(&item.data) {
                new_ignored_hrefs.insert(item.href, item.etag);
                continue;
            }
            match IcsParser::parse_str(&item.data, &self.calendar_id) {
                Ok(event) => {
                    remote_events.insert(event.uid.clone(), (item, event));
                }
                Err(e) => {
                    if verbose {
                        eprintln!(
                            "Warning: skipping unreadable CalDAV event '{}': {}",
                            item.name, e
                        );
                    }
                }
            }
        }

        for (uid, (item, remote_ev)) in remote_events {
            let resource = ResourceState {
                href: item.href.clone(),
                etag: item.etag.clone(),
                last_modified: remote_ev.last_modified,
            };
            new_resources.insert(uid.clone(), resource);

            if let Some(local_ev) = local_events.remove(&uid) {
                if same_event_content(&local_ev, &remote_ev) {
                    if local_ev.last_modified != remote_ev.last_modified {
                        let mut synced = local_ev;
                        synced.last_modified = remote_ev.last_modified;
                        let _ = IcsParser::write_to_file(&synced, &cal_dir);
                    }
                    continue;
                }

                let is_local_newer = match (local_ev.last_modified, remote_ev.last_modified) {
                    (Some(local_mod), Some(rem_mod)) => {
                        local_mod > rem_mod + chrono::Duration::seconds(2)
                    }
                    (Some(_), None) => true,
                    _ => false,
                };

                if is_local_newer && !read_only {
                    let merged = IcsParser::merge_remote_ics(&item.data, &local_ev);
                    match self.put_raw(&item.href, &merged, Some(&item.etag), false) {
                        Ok(new_etag) => {
                            let etag = new_etag.unwrap_or_else(|| item.etag.clone());
                            new_resources.insert(
                                uid.clone(),
                                ResourceState {
                                    href: item.href.clone(),
                                    etag,
                                    last_modified: local_ev.last_modified,
                                },
                            );
                            total_synced += 1;
                        }
                        Err(e) => {
                            if verbose {
                                eprintln!(
                                    "Warning: Failed to update event '{}' on CalDAV server: {}",
                                    local_ev.summary, e
                                );
                            }
                        }
                    }
                } else {
                    let mut event = remote_ev;
                    event.calendar_id = self.calendar_id.clone();
                    IcsParser::write_to_file(&event, &cal_dir)?;
                    total_synced += 1;
                }
            } else {
                let mut event = remote_ev;
                event.calendar_id = self.calendar_id.clone();
                IcsParser::write_to_file(&event, &cal_dir)?;
                total_synced += 1;
            }
        }

        for (uid, local_ev) in local_events {
            if previous_resources.contains(&uid) {
                // Previously synchronized resource that disappeared remotely: remote deletion.
                IcsParser::delete_file(&uid, &cal_dir)?;
                total_synced += 1;
                continue;
            }
            if !read_only && uuid::Uuid::parse_str(&uid).is_ok() {
                let href = self.new_resource_href(&uid);
                let ics = IcsParser::serialize_to_ics_utc(&local_ev);
                match self.put_raw(&href, &ics, None, true) {
                    Ok(new_etag) => {
                        new_resources.insert(
                            uid.clone(),
                            ResourceState {
                                href,
                                etag: new_etag.unwrap_or_default(),
                                last_modified: local_ev.last_modified,
                            },
                        );
                        total_synced += 1;
                    }
                    Err(e) => {
                        if verbose {
                            eprintln!(
                                "Warning: Failed to push local event '{}' to CalDAV: {}",
                                local_ev.summary, e
                            );
                        }
                    }
                }
            }
        }

        let _guard = STATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut state = load_state().unwrap_or_default();
        state.calendars.insert(
            self.calendar_id.clone(),
            CalendarState {
                resources: new_resources,
                ignored_hrefs: new_ignored_hrefs,
            },
        );
        save_state(&state)?;
        Ok(total_synced)
    }
}

fn same_event_content(local: &Event, remote: &Event) -> bool {
    let local_desc = local.description.as_deref().unwrap_or("");
    let remote_desc = remote.description.as_deref().unwrap_or("");
    let local_loc = local.location.as_deref().unwrap_or("");
    let remote_loc = remote.location.as_deref().unwrap_or("");
    local.summary == remote.summary
        && local_desc == remote_desc
        && local_loc == remote_loc
        && local.start == remote.start
        && local.end == remote.end
        && local.all_day == remote.all_day
        && local.rrule == remote.rrule
}

/// Discovers calendar collections under a Radicale user home for login setup.
pub fn fetch_caldav_collections(
    server_url: &str,
    username: &str,
    password: &str,
    ca_cert: Option<&str>,
) -> Result<Vec<CaldavCollection>> {
    let base = server_url.trim_end_matches('/');
    let home_url = format!("{}/{}/", base, encode_path_segment(username));
    let body = propfind_collections_body();
    let resp = curl_request(
        "PROPFIND",
        &home_url,
        username,
        password,
        ca_cert,
        &[
            ("Depth", "1"),
            ("Content-Type", "application/xml; charset=utf-8"),
        ],
        Some(&body),
    )?;
    if resp.status == 404 {
        return Ok(Vec::new());
    }
    if resp.status != 207 {
        bail!("CalDAV PROPFIND failed with HTTP {}", resp.status);
    }
    let home_path = url_path(&home_url);
    let home_path = home_path.trim_end_matches('/');
    Ok(parse_collections(&resp.body)
        .into_iter()
        .filter(|c| c.supports_vevent)
        .filter(|c| c.href.trim_end_matches('/') != home_path)
        .collect())
}

/// Resolves a collection's absolute URL from a server base URL and an href.
pub fn absolute_collection_url(server_url: &str, href: &str) -> String {
    let joined = if href.starts_with("http://") || href.starts_with("https://") {
        href.to_string()
    } else if href.starts_with('/') {
        format!("{}{}", url_origin(server_url), href)
    } else {
        format!("{}/{}", server_url.trim_end_matches('/'), href)
    };
    if joined.ends_with('/') {
        joined
    } else {
        format!("{}/", joined)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_report_with_calendar_data() {
        let xml = r#"<?xml version="1.0"?>
<D:multistatus xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
  <D:response>
    <D:href>/user/personal/abc.ics</D:href>
    <D:propstat>
      <D:prop>
        <D:getetag>"etag-1"</D:getetag>
        <C:calendar-data>BEGIN:VCALENDAR&#13;&#10;BEGIN:VEVENT&#13;&#10;UID:abc&#13;&#10;DTSTART:20260908T140000Z&#13;&#10;SUMMARY:Test&#13;&#10;END:VEVENT&#13;&#10;END:VCALENDAR</C:calendar-data>
      </D:prop>
      <D:status>HTTP/1.1 200 OK</D:status>
    </D:propstat>
  </D:response>
</D:multistatus>"#;
        let items = parse_report(xml);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].href, "/user/personal/abc.ics");
        assert_eq!(items[0].etag, "\"etag-1\"");
        assert!(items[0].data.contains("SUMMARY:Test"));
    }

    #[test]
    fn parses_collections_and_filters_component() {
        let xml = r#"<D:multistatus xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
  <D:response>
    <D:href>/user/personal/</D:href>
    <D:propstat><D:prop>
      <D:resourcetype><D:collection/><C:calendar/></D:resourcetype>
      <D:displayname>Personal</D:displayname>
      <C:supported-calendar-component-set><C:comp name="VEVENT"/></C:supported-calendar-component-set>
    </D:prop></D:propstat>
  </D:response>
  <D:response>
    <D:href>/user/restask/</D:href>
    <D:propstat><D:prop>
      <D:resourcetype><D:collection/><C:calendar/></D:resourcetype>
      <D:displayname>Tasks</D:displayname>
      <C:supported-calendar-component-set><C:comp name="VTODO"/></C:supported-calendar-component-set>
    </D:prop></D:propstat>
  </D:response>
</D:multistatus>"#;
        let cols = parse_collections(xml);
        assert_eq!(cols.len(), 2);
        assert!(cols.iter().any(|c| c.slug == "personal" && c.supports_vevent));
        assert!(cols.iter().any(|c| c.slug == "restask" && !c.supports_vevent));
    }
}

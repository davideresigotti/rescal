//! CalDAV provider (RFC 4791) for self-hosted servers — Nextcloud, Radicale,
//! Baïkal, SOGo, DAViCal, iCloud, Fastmail and anything else speaking CalDAV.
//!
//! - Discovery follows RFC 6764: the given URL, then `/.well-known/caldav`,
//!   → `current-user-principal` → `calendar-home-set` → calendar collections.
//! - Listing uses a `calendar-query` REPORT that returns only ETags; content is
//!   fetched with `calendar-multiget` for the objects that actually changed.
//! - Writes are conditional (`If-Match` / `If-None-Match: *`), so a concurrent
//!   change on the server surfaces as a conflict instead of being overwritten.
//! - Authentication is HTTP Basic over the server's TLS connection; use an
//!   app password where the server supports them.

use super::engine::{Listing, RemoteCalendar, RemoteItem};
use super::http::{Http, Response, origin, resolve, url_decode};
use super::oauth::read_secret;
use super::secrets;
use crate::config::{CaldavAccount, CalendarKind, Config, DiscoveredCalendar, slugify};
use crate::error::{CalendarError, Provider};
use crate::paths::Paths;
use crate::store::{CalendarObject, ics};
use anyhow::{Context, Result, bail};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use std::io::{BufRead, Write};

const DAV: &str = "DAV:";
const CALDAV: &str = "urn:ietf:params:xml:ns:caldav";
const APPLE: &str = "http://apple.com/ns/ical/";
const MAX_REDIRECTS: usize = 5;
const MULTIGET_BATCH: usize = 100;

const PROPFIND_DISCOVERY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop><d:current-user-principal/><d:resourcetype/><c:calendar-home-set/></d:prop>
</d:propfind>"#;

const PROPFIND_CALENDARS: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:a="http://apple.com/ns/ical/">
  <d:prop>
    <d:resourcetype/><d:displayname/><a:calendar-color/>
    <c:supported-calendar-component-set/><d:current-user-privilege-set/>
  </d:prop>
</d:propfind>"#;

const PROPFIND_ETAG: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:"><d:prop><d:getetag/></d:prop></d:propfind>"#;

const REPORT_ETAGS: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop><d:getetag/></d:prop>
  <c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT"/></c:comp-filter></c:filter>
</c:calendar-query>"#;

/// One `<d:response>` of a multistatus reply.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DavResource {
    /// Decoded path (or absolute URL) as reported by the server.
    pub href: String,
    /// Response-level status, if the server sent one (multiget misses).
    pub status: Option<u16>,
    pub props: Vec<DavProp>,
}

/// A property found with status 200.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DavProp {
    pub namespace: String,
    pub name: String,
    pub text: String,
    /// `(namespace, name)` of child elements (resourcetype, privileges, ...).
    pub children: Vec<(String, String)>,
    /// Text of nested `DAV:href` elements.
    pub hrefs: Vec<String>,
    /// `name` attributes of nested elements (e.g. `<c:comp name="VEVENT"/>`).
    pub names: Vec<String>,
}

impl DavResource {
    pub fn prop(&self, ns: &str, name: &str) -> Option<&DavProp> {
        self.props
            .iter()
            .find(|p| p.namespace == ns && p.name == name)
    }

    fn has_child(&self, ns: &str, name: &str, child_ns: &str, child: &str) -> bool {
        self.prop(ns, name)
            .is_some_and(|p| p.children.iter().any(|(n, c)| n == child_ns && c == child))
    }

    pub fn is_calendar(&self) -> bool {
        self.has_child(DAV, "resourcetype", CALDAV, "calendar")
    }
}

fn status_code(text: &str) -> Option<u16> {
    text.split_whitespace().nth(1)?.parse().ok()
}

/// Parses a `207 Multi-Status` body.
pub fn parse_multistatus(xml: &str) -> Result<Vec<DavResource>> {
    let doc = roxmltree::Document::parse(xml).context("Malformed XML in CalDAV response")?;
    let is = |n: &roxmltree::Node, name: &str| {
        n.is_element() && n.tag_name().namespace() == Some(DAV) && n.tag_name().name() == name
    };
    let mut out = Vec::new();
    for response in doc.descendants().filter(|n| is(n, "response")) {
        let mut res = DavResource::default();
        for child in response.children().filter(|n| n.is_element()) {
            if is(&child, "href") {
                res.href = url_decode(child.text().unwrap_or_default().trim());
            } else if is(&child, "status") {
                res.status = status_code(child.text().unwrap_or_default());
            } else if is(&child, "propstat") {
                let ok = child
                    .children()
                    .find(|n| is(n, "status"))
                    .and_then(|s| status_code(s.text().unwrap_or_default()))
                    .is_none_or(|code| code == 200);
                if !ok {
                    continue;
                }
                for prop in child.children().filter(|n| is(n, "prop")) {
                    for p in prop.children().filter(|n| n.is_element()) {
                        res.props.push(DavProp {
                            namespace: p.tag_name().namespace().unwrap_or_default().to_string(),
                            name: p.tag_name().name().to_string(),
                            text: p
                                .descendants()
                                .filter(|n| n.is_text())
                                .filter_map(|n| n.text())
                                .collect::<String>()
                                .trim()
                                .to_string(),
                            children: p
                                .descendants()
                                .skip(1)
                                .filter(|n| n.is_element())
                                .map(|n| {
                                    (
                                        n.tag_name().namespace().unwrap_or_default().to_string(),
                                        n.tag_name().name().to_string(),
                                    )
                                })
                                .collect(),
                            hrefs: p
                                .descendants()
                                .filter(|n| is(n, "href"))
                                .filter_map(|n| n.text())
                                .map(|t| url_decode(t.trim()))
                                .collect(),
                            names: p
                                .descendants()
                                .skip(1)
                                .filter_map(|n| n.attribute("name"))
                                .map(str::to_string)
                                .collect(),
                        });
                    }
                }
            }
        }
        out.push(res);
    }
    Ok(out)
}

/// Percent-encodes a decoded path, keeping `/` and RFC 3986 `pchar`s.
pub fn encode_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for b in path.bytes() {
        match b {
            b'a'..=b'z'
            | b'A'..=b'Z'
            | b'0'..=b'9'
            | b'-'
            | b'.'
            | b'_'
            | b'~'
            | b'/'
            | b'@'
            | b':'
            | b'!'
            | b'$'
            | b'&'
            | b'\''
            | b'('
            | b')'
            | b'*'
            | b'+'
            | b','
            | b';'
            | b'=' => out.push(b as char),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Normalized identity of a resource: its decoded path.
fn path_of(url: &str) -> String {
    let path = url.strip_prefix(origin(url)).unwrap_or(url);
    url_decode(if path.is_empty() { "/" } else { path })
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// HTTP client bound to one CalDAV account.
pub struct DavClient {
    http: Http,
    authorization: String,
}

impl DavClient {
    pub fn new(http: Http, username: &str, password: &str) -> Self {
        Self {
            http,
            authorization: format!(
                "Basic {}",
                STANDARD.encode(format!("{}:{}", username, password))
            ),
        }
    }

    /// Sends a request, following redirects with the same method. Credentials
    /// are only sent to the origin they were given for.
    pub fn request(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&str>,
    ) -> Result<(String, Response)> {
        let trusted = origin(url).to_string();
        let mut target = url.to_string();
        for _ in 0..=MAX_REDIRECTS {
            let mut all: Vec<(&str, &str)> = headers.to_vec();
            if origin(&target) == trusted {
                all.push(("Authorization", &self.authorization));
            }
            let resp = self
                .http
                .send(method, &target, &all, body.map(str::as_bytes))?;
            if resp.is_redirect()
                && let Some(location) = resp.header("Location")
            {
                target = resolve(&target, location);
                continue;
            }
            if resp.status == 401 {
                return Err(CalendarError::AuthExpired(Provider::Caldav).into());
            }
            return Ok((target, resp));
        }
        bail!("Too many redirects from {}", url)
    }

    fn multistatus(
        &self,
        method: &str,
        url: &str,
        depth: &str,
        body: &str,
    ) -> Result<(String, Vec<DavResource>)> {
        let (final_url, resp) = self.request(
            method,
            url,
            &[
                ("Depth", depth),
                ("Content-Type", "application/xml; charset=utf-8"),
            ],
            Some(body),
        )?;
        if resp.status != 207 {
            return Err(http_error(&resp, &final_url));
        }
        Ok((final_url.clone(), parse_multistatus(&resp.body)?))
    }

    fn etag_of(&self, url: &str) -> String {
        self.multistatus("PROPFIND", url, "0", PROPFIND_ETAG)
            .ok()
            .and_then(|(_, res)| {
                res.into_iter()
                    .find_map(|r| r.prop(DAV, "getetag").map(|p| p.text.clone()))
            })
            .unwrap_or_default()
    }
}

fn http_error(resp: &Response, url: &str) -> anyhow::Error {
    match resp.status {
        404 | 410 => CalendarError::RemoteNotFound.into(),
        412 => CalendarError::RemoteChanged.into(),
        s => CalendarError::Http {
            status: s,
            url: url.to_string(),
            detail: resp
                .body
                .chars()
                .take(200)
                .collect::<String>()
                .trim()
                .to_string(),
        }
        .into(),
    }
}

fn to_discovered(base: &str, res: &DavResource) -> Option<DiscoveredCalendar> {
    if !res.is_calendar() {
        return None;
    }
    // Skip task-only (VTODO) collections; an absent or empty set means "any".
    if let Some(set) = res.prop(CALDAV, "supported-calendar-component-set")
        && !set.names.is_empty()
        && !set.names.iter().any(|n| n.eq_ignore_ascii_case("VEVENT"))
    {
        return None;
    }
    let url = resolve(base, &encode_path(&res.href));
    let url = if url.ends_with('/') {
        url
    } else {
        format!("{}/", url)
    };
    let privileges = res.prop(DAV, "current-user-privilege-set");
    let writable = privileges.is_none_or(|p| {
        p.children
            .iter()
            .any(|(ns, n)| ns == DAV && matches!(n.as_str(), "write" | "write-content" | "all"))
    });
    let name = res
        .prop(DAV, "displayname")
        .map(|p| p.text.clone())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| {
            res.href
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or("calendar")
                .to_string()
        });
    let color = res
        .prop(APPLE, "calendar-color")
        .map(|p| p.text.trim().to_string())
        .filter(|c| c.starts_with('#') && c.len() >= 7)
        .map(|c| c[..7].to_lowercase());
    Some(DiscoveredCalendar {
        remote: url,
        name,
        color,
        read_only: !writable,
        primary: false,
    })
}

/// Finds the event calendars reachable from `url` (server root, principal,
/// calendar home, or a single calendar collection).
pub fn discover(client: &DavClient, url: &str) -> Result<Vec<DiscoveredCalendar>> {
    let well_known = format!("{}/.well-known/caldav", origin(url));
    let mut last_error = None;
    for start in [url.to_string(), well_known] {
        match discover_from(client, &start) {
            Ok(found) => return Ok(found),
            Err(e) if matches!(e.downcast_ref(), Some(CalendarError::AuthExpired(_))) => {
                bail!("The server rejected the username or password (HTTP 401)")
            }
            Err(e) => last_error = Some(e),
        }
    }
    Err(last_error.unwrap_or_else(|| anyhow::anyhow!("CalDAV discovery failed")))
        .context(format!("No CalDAV service found at {}", url))
}

fn discover_from(client: &DavClient, url: &str) -> Result<Vec<DiscoveredCalendar>> {
    let (base, found) = client.multistatus("PROPFIND", url, "0", PROPFIND_DISCOVERY)?;
    let me = found.first().context("Empty PROPFIND response")?;
    let home = if me.is_calendar() {
        // The URL is a calendar collection itself.
        let (b, res) = client.multistatus("PROPFIND", &base, "0", PROPFIND_CALENDARS)?;
        return Ok(res.iter().filter_map(|r| to_discovered(&b, r)).collect());
    } else if let Some(home) = me
        .prop(CALDAV, "calendar-home-set")
        .and_then(|p| p.hrefs.first())
    {
        resolve(&base, &encode_path(home))
    } else {
        let principal = me
            .prop(DAV, "current-user-principal")
            .and_then(|p| p.hrefs.first())
            .context("Server did not report a current-user-principal")?;
        let principal_url = resolve(&base, &encode_path(principal));
        let (pbase, pres) =
            client.multistatus("PROPFIND", &principal_url, "0", PROPFIND_DISCOVERY)?;
        let home = pres
            .iter()
            .find_map(|r| {
                r.prop(CALDAV, "calendar-home-set")
                    .and_then(|p| p.hrefs.first().cloned())
            })
            .context("Principal has no calendar-home-set")?;
        resolve(&pbase, &encode_path(&home))
    };
    let (hbase, listing) = client.multistatus("PROPFIND", &home, "1", PROPFIND_CALENDARS)?;
    Ok(listing
        .iter()
        .filter_map(|r| to_discovered(&hbase, r))
        .collect())
}

/// One calendar collection as a sync target.
pub struct CaldavCalendar<'a> {
    client: &'a DavClient,
    collection: String,
}

impl<'a> CaldavCalendar<'a> {
    pub fn new(client: &'a DavClient, collection_url: &str) -> Self {
        let collection = if collection_url.ends_with('/') {
            collection_url.to_string()
        } else {
            format!("{}/", collection_url)
        };
        Self { client, collection }
    }

    fn url_for(&self, remote_id: &str) -> String {
        resolve(&self.collection, &encode_path(remote_id))
    }

    fn put(&self, url: &str, object: &CalendarObject, condition: (&str, &str)) -> Result<String> {
        let mut headers = vec![("Content-Type", "text/calendar; charset=utf-8")];
        if !condition.1.is_empty() && !condition.1.starts_with("W/") {
            headers.push(condition);
        }
        let (final_url, resp) =
            self.client
                .request("PUT", url, &headers, Some(&ics::serialize(object)))?;
        if !resp.is_success() {
            return Err(http_error(&resp, &final_url));
        }
        Ok(match resp.header("ETag") {
            Some(etag) if !etag.is_empty() => etag.to_string(),
            _ => self.client.etag_of(&final_url),
        })
    }

    fn get(&self, remote_id: &str) -> Result<Option<RemoteItem>> {
        let url = self.url_for(remote_id);
        let (final_url, resp) =
            self.client
                .request("GET", &url, &[("Accept", "text/calendar")], None)?;
        if matches!(resp.status, 404 | 410) {
            return Ok(None);
        }
        if !resp.is_success() {
            return Err(http_error(&resp, &final_url));
        }
        Ok(Some(item(
            remote_id,
            resp.header("ETag").unwrap_or_default(),
            &resp.body,
        )))
    }
}

fn item(remote_id: &str, etag: &str, data: &str) -> RemoteItem {
    let object = ics::parse_object(data, "", None).ok();
    RemoteItem {
        remote_id: remote_id.to_string(),
        etag: etag.to_string(),
        deleted: false,
        updated: object.as_ref().and_then(|o| o.latest_modification()),
        object,
    }
}

impl RemoteCalendar for CaldavCalendar<'_> {
    fn list(&mut self) -> Result<Listing> {
        let (_, found) = self
            .client
            .multistatus("REPORT", &self.collection, "1", REPORT_ETAGS)?;
        let own = path_of(&self.collection);
        let items = found
            .into_iter()
            .filter(|r| path_of(&resolve(&self.collection, &encode_path(&r.href))) != own)
            .filter_map(|r| {
                let etag = r.prop(DAV, "getetag")?.text.clone();
                Some(RemoteItem {
                    remote_id: path_of(&resolve(&self.collection, &encode_path(&r.href))),
                    etag,
                    deleted: false,
                    updated: None,
                    object: None,
                })
            })
            .collect();
        Ok(Listing {
            items,
            window: None,
        })
    }

    fn fetch(&mut self, remote_ids: &[String]) -> Result<Vec<RemoteItem>> {
        let mut out = Vec::new();
        for batch in remote_ids.chunks(MULTIGET_BATCH) {
            let hrefs: String = batch
                .iter()
                .map(|id| format!("<d:href>{}</d:href>", xml_escape(&encode_path(id))))
                .collect();
            let body = format!(
                r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-multiget xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop><d:getetag/><c:calendar-data/></d:prop>{}
</c:calendar-multiget>"#,
                hrefs
            );
            match self
                .client
                .multistatus("REPORT", &self.collection, "1", &body)
            {
                Ok((_, found)) => {
                    for r in found {
                        let Some(data) = r.prop(CALDAV, "calendar-data") else {
                            continue;
                        };
                        let id = path_of(&resolve(&self.collection, &encode_path(&r.href)));
                        let etag = r
                            .prop(DAV, "getetag")
                            .map(|p| p.text.as_str())
                            .unwrap_or_default();
                        out.push(item(&id, etag, &data.text));
                    }
                }
                // Servers without multiget support: fall back to plain GETs.
                Err(e)
                    if matches!(
                        e.downcast_ref(),
                        Some(CalendarError::Http {
                            status: 400..=599,
                            ..
                        })
                    ) =>
                {
                    for id in batch {
                        out.extend(self.get(id)?);
                    }
                }
                Err(e) => return Err(e),
            }
        }
        Ok(out)
    }

    fn create(&mut self, object: &CalendarObject) -> Result<(String, String)> {
        let url = resolve(&self.collection, &encode_path(&object.file_name));
        let etag = self.put(&url, object, ("If-None-Match", "*"))?;
        Ok((path_of(&url), etag))
    }

    fn update(&mut self, remote_id: &str, etag: &str, object: &CalendarObject) -> Result<String> {
        self.put(&self.url_for(remote_id), object, ("If-Match", etag))
    }

    fn delete(&mut self, remote_id: &str, etag: &str) -> Result<()> {
        let url = self.url_for(remote_id);
        let mut headers = Vec::new();
        if !etag.is_empty() && !etag.starts_with("W/") {
            headers.push(("If-Match", etag));
        }
        let (final_url, resp) = self.client.request("DELETE", &url, &headers, None)?;
        if resp.is_success() {
            Ok(())
        } else {
            Err(http_error(&resp, &final_url))
        }
    }

    fn local_uid(&self, item: &RemoteItem) -> String {
        match &item.object {
            Some(o) => o.uid.clone(),
            None => item
                .remote_id
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .trim_end_matches(".ics")
                .to_string(),
        }
    }
}

/// Builds the client for a configured account using its stored password.
pub fn client_for(paths: &Paths, http: Http, account: &CaldavAccount) -> Result<DavClient> {
    let password = secrets::caldav_password(paths, &account.id)?
        .ok_or(CalendarError::NotLoggedIn(Provider::Caldav))?;
    Ok(DavClient::new(http, &account.username, &password))
}

/// Options for `rescal login caldav`.
#[derive(Debug, Default, Clone)]
pub struct LoginOptions {
    pub url: String,
    pub username: Option<String>,
    pub account: Option<String>,
    pub password_stdin: bool,
}

/// Interactive CalDAV login: verifies the credentials by discovering the
/// account's calendars, then stores the password (`0600`) and registers the
/// account and its calendars in `config.toml`. Nothing is saved on failure.
pub fn login(paths: &Paths, config: &mut Config, opts: &LoginOptions) -> Result<String> {
    let url = normalize_url(&opts.url)?;
    let stdin = std::io::stdin();
    let username = match opts
        .username
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
    {
        Some(u) => u.to_string(),
        None => prompt("Username: ", &mut stdin.lock())?,
    };
    if username.is_empty() {
        bail!("No username provided; aborting login.");
    }
    let password = if opts.password_stdin {
        let mut line = String::new();
        stdin.lock().read_line(&mut line)?;
        line.trim_end_matches(['\r', '\n']).to_string()
    } else if let Ok(p) = std::env::var("RESCAL_CALDAV_PASSWORD") {
        p
    } else {
        read_secret(
            &format!("Password for {} (app password recommended): ", username),
            &mut stdin.lock(),
        )?
    };
    if password.is_empty() {
        bail!("No password provided; aborting login.");
    }

    if url.starts_with("http://") && !is_local(&url) {
        eprintln!(
            "[!] Warning: {} is not HTTPS — your password would be sent unencrypted.",
            origin(&url)
        );
    }
    println!("Discovering calendars at {} ...", url);
    let client = DavClient::new(Http::new(), &username, &password);
    let calendars = discover(&client, &url)?;
    if calendars.is_empty() {
        bail!(
            "Logged in, but no event calendars were found for '{}'",
            username
        );
    }

    let existing = config
        .caldav_accounts
        .iter()
        .find(|a| a.url == url && a.username == username)
        .map(|a| a.id.clone());
    let account_id = match existing {
        Some(id) => id,
        None => {
            let base = slugify(opts.account.as_deref().unwrap_or_else(|| host_of(&url)));
            let mut id = base.clone();
            let mut n = 2;
            while config.caldav_account(&id).is_some() {
                id = format!("{}-{}", base, n);
                n += 1;
            }
            config.caldav_accounts.push(CaldavAccount {
                id: id.clone(),
                url: url.clone(),
                username: username.clone(),
            });
            id
        }
    };
    secrets::set_caldav_password(paths, &account_id, &password)?;
    config.merge_discovered(CalendarKind::Caldav, Some(&account_id), &calendars);
    config.save(paths)?;
    config.ensure_calendar_dirs(paths)?;

    println!(
        "[✓] Connected CalDAV account '{}' ({} calendar(s)):",
        account_id,
        calendars.len()
    );
    for found in &calendars {
        if let Some(cal) = config.calendars.iter().find(|c| {
            c.kind == CalendarKind::Caldav && c.url.as_deref() == Some(found.remote.as_str())
        }) {
            println!(
                "    {:<20} {}{}",
                cal.id,
                cal.name,
                if cal.read_only { "  (read-only)" } else { "" }
            );
        }
    }
    println!(
        "    Password stored at {} (mode 0600).",
        secrets::caldav_path(paths).display()
    );
    Ok(account_id)
}

fn prompt(label: &str, input: &mut impl BufRead) -> Result<String> {
    print!("{}", label);
    std::io::stdout().flush()?;
    let mut line = String::new();
    input.read_line(&mut line)?;
    Ok(line.trim().to_string())
}

/// Adds `https://` when no scheme is given.
pub fn normalize_url(input: &str) -> Result<String> {
    let url = input.trim();
    if url.is_empty() {
        bail!("CalDAV URL is empty");
    }
    let url = if url.contains("://") {
        url.to_string()
    } else {
        format!("https://{}", url)
    };
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        bail!("Unsupported URL scheme in '{}'", url);
    }
    Ok(url)
}

fn host_of(url: &str) -> &str {
    let rest = origin(url).split("://").nth(1).unwrap_or(url);
    rest.split(':').next().unwrap_or(rest)
}

fn is_local(url: &str) -> bool {
    let host = host_of(url);
    host == "localhost" || host.starts_with("127.") || host == "[::1]"
}

#[cfg(test)]
mod tests {
    use super::*;

    const MULTISTATUS: &str = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:cal="urn:ietf:params:xml:ns:caldav" xmlns:x="http://apple.com/ns/ical/">
  <d:response>
    <d:href>/dav/calendars/alex/</d:href>
    <d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
  <d:response>
    <d:href>/dav/calendars/alex/work%20stuff/</d:href>
    <d:propstat>
      <d:prop>
        <d:resourcetype><d:collection/><cal:calendar/></d:resourcetype>
        <d:displayname>Work Stuff</d:displayname>
        <x:calendar-color>#FF8800FF</x:calendar-color>
        <d:current-user-privilege-set><d:privilege><d:read/></d:privilege></d:current-user-privilege-set>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
    <d:propstat><d:prop><cal:supported-calendar-component-set/></d:prop><d:status>HTTP/1.1 404 Not Found</d:status></d:propstat>
  </d:response>
  <d:response>
    <d:href>/dav/calendars/alex/home/</d:href>
    <d:propstat>
      <d:prop>
        <d:resourcetype><d:collection/><cal:calendar/></d:resourcetype>
        <d:current-user-privilege-set><d:privilege><d:all/></d:privilege></d:current-user-privilege-set>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
</d:multistatus>"#;

    #[test]
    fn parses_multistatus_and_discovers_calendars() {
        let res = parse_multistatus(MULTISTATUS).unwrap();
        assert_eq!(res.len(), 3);
        assert_eq!(res[1].href, "/dav/calendars/alex/work stuff/");
        assert!(
            res[1]
                .prop(CALDAV, "supported-calendar-component-set")
                .is_none(),
            "404 propstat ignored"
        );
        let found: Vec<_> = res
            .iter()
            .filter_map(|r| to_discovered("https://dav.example.com/dav/", r))
            .collect();
        assert_eq!(found.len(), 2);
        assert_eq!(
            found[0].remote,
            "https://dav.example.com/dav/calendars/alex/work%20stuff/"
        );
        assert_eq!(found[0].name, "Work Stuff");
        assert_eq!(found[0].color.as_deref(), Some("#ff8800"));
        assert!(found[0].read_only);
        assert_eq!(found[1].name, "home");
        assert!(!found[1].read_only);
    }

    #[test]
    fn paths_and_urls() {
        assert_eq!(encode_path("/a b/ü@x.ics"), "/a%20b/%C3%BC@x.ics");
        assert_eq!(path_of("https://h.example.com/a%20b/c.ics"), "/a b/c.ics");
        assert_eq!(path_of("https://h.example.com"), "/");
        assert_eq!(
            normalize_url("dav.example.com/x").unwrap(),
            "https://dav.example.com/x"
        );
        assert!(normalize_url("ftp://x").is_err());
        assert_eq!(host_of("https://dav.example.com:8443/x"), "dav.example.com");
        assert!(is_local("http://localhost:5232/"));
    }

    #[test]
    fn rejects_malformed_xml() {
        assert!(parse_multistatus("<d:multistatus").is_err());
    }
}

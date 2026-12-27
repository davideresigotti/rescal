//! Test helpers: temporary XDG roots and a tiny in-process HTTP server used
//! to fake CalDAV and Google endpoints (no network access).
#![allow(dead_code)]

use rescal::paths::Paths;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// A temporary directory removed on drop, laid out as rescal XDG dirs.
pub struct TempRoot {
    pub root: PathBuf,
    pub paths: Paths,
}

impl TempRoot {
    pub fn new(tag: &str) -> Self {
        let root = std::env::temp_dir().join(format!("rescal-{}-{}", tag, uuid::Uuid::new_v4()));
        let paths = Paths::under(&root);
        paths.ensure().unwrap();
        Self { root, paths }
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.root).ok();
    }
}

#[derive(Debug, Clone)]
pub struct Request {
    pub method: String,
    /// Path including the query string.
    pub target: String,
    pub headers: HashMap<String, String>,
    pub body: String,
}

impl Request {
    pub fn path(&self) -> &str {
        self.target.split('?').next().unwrap_or(&self.target)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
}

#[derive(Debug, Clone)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Reply {
    pub fn new(status: u16, body: impl Into<String>) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: body.into(),
        }
    }

    pub fn header(mut self, k: &str, v: &str) -> Self {
        self.headers.push((k.to_string(), v.to_string()));
        self
    }
}

pub type Handler = Arc<dyn Fn(&Request) -> Reply + Send + Sync>;

/// Serves requests on 127.0.0.1 until the process exits. Returns the base URL.
pub fn serve(handler: Handler) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let handler = handler.clone();
            std::thread::spawn(move || handle(stream, handler));
        }
    });
    url
}

fn handle(stream: TcpStream, handler: Handler) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        let mut parts = line.split_whitespace();
        let (method, target) = (
            parts.next().unwrap_or_default().to_string(),
            parts.next().unwrap_or_default().to_string(),
        );
        let mut headers = HashMap::new();
        loop {
            let mut h = String::new();
            reader.read_line(&mut h).unwrap();
            let h = h.trim_end();
            if h.is_empty() {
                break;
            }
            if let Some((k, v)) = h.split_once(':') {
                headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
            }
        }
        let len: usize = headers
            .get("content-length")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let mut body = vec![0u8; len];
        reader.read_exact(&mut body).unwrap();
        let req = Request {
            method,
            target,
            headers,
            body: String::from_utf8_lossy(&body).into_owned(),
        };
        let reply = handler(&req);
        let mut out = format!(
            "HTTP/1.1 {} X\r\nContent-Length: {}\r\n",
            reply.status,
            reply.body.len()
        );
        for (k, v) in &reply.headers {
            out.push_str(&format!("{}: {}\r\n", k, v));
        }
        out.push_str("\r\n");
        out.push_str(&reply.body);
        let mut w = &stream;
        if w.write_all(out.as_bytes()).is_err() {
            return;
        }
    }
}

// ── Fake CalDAV server ──────────────────────────────────────────────────

pub const PRINCIPAL: &str = "/dav/principals/alex/";
pub const HOME: &str = "/dav/calendars/alex/";
pub const PERSONAL: &str = "/dav/calendars/alex/personal/";
pub const SHARED: &str = "/dav/calendars/alex/shared/";
pub const TASKS: &str = "/dav/calendars/alex/tasks/";

#[derive(Debug, Default)]
pub struct Dav {
    pub username: String,
    pub password: String,
    /// path → (etag, body)
    pub resources: HashMap<String, (String, String)>,
    pub counter: u64,
    pub requests: Vec<String>,
}

impl Dav {
    pub fn put(&mut self, path: &str, body: &str) -> String {
        self.counter += 1;
        let etag = format!("\"e{}\"", self.counter);
        self.resources
            .insert(path.to_string(), (etag.clone(), body.to_string()));
        etag
    }
}

fn ms(responses: &str) -> Reply {
    Reply::new(
        207,
        format!(
            r#"<?xml version="1.0"?><d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:a="http://apple.com/ns/ical/">{}</d:multistatus>"#,
            responses
        ),
    )
}

fn resp(href: &str, props: &str) -> String {
    format!(
        "<d:response><d:href>{}</d:href><d:propstat><d:prop>{}</d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>",
        href, props
    )
}

fn calendar_props(name: &str, write: bool, comp: &str) -> String {
    format!(
        "<d:resourcetype><d:collection/><c:calendar/></d:resourcetype><d:displayname>{}</d:displayname>\
<a:calendar-color>#33AA55FF</a:calendar-color>\
<c:supported-calendar-component-set><c:comp name=\"{}\"/></c:supported-calendar-component-set>\
<d:current-user-privilege-set><d:privilege><d:read/></d:privilege>{}</d:current-user-privilege-set>",
        name,
        comp,
        if write {
            "<d:privilege><d:write/></d:privilege>"
        } else {
            ""
        }
    )
}

fn decode(s: &str) -> String {
    rescal::sync::http::url_decode(s)
}

pub fn dav_handler(state: Arc<Mutex<Dav>>) -> Handler {
    Arc::new(move |req: &Request| {
        let mut dav = state.lock().unwrap();
        dav.requests.push(format!("{} {}", req.method, req.path()));
        let expected = {
            use base64::Engine;
            format!(
                "Basic {}",
                base64::engine::general_purpose::STANDARD
                    .encode(format!("{}:{}", dav.username, dav.password))
            )
        };
        if req.header("authorization") != Some(expected.as_str()) {
            return Reply::new(401, "unauthorized");
        }
        let path = decode(req.path());
        match (req.method.as_str(), path.as_str()) {
            ("PROPFIND", "/.well-known/caldav") => Reply::new(301, "").header("Location", "/dav/"),
            ("PROPFIND", "/") => Reply::new(404, ""),
            ("PROPFIND", "/dav/") => ms(&resp(
                "/dav/",
                &format!(
                    "<d:resourcetype><d:collection/></d:resourcetype><d:current-user-principal><d:href>{}</d:href></d:current-user-principal>",
                    PRINCIPAL
                ),
            )),
            ("PROPFIND", PRINCIPAL) => ms(&resp(
                PRINCIPAL,
                &format!(
                    "<c:calendar-home-set><d:href>{}</d:href></c:calendar-home-set>",
                    HOME
                ),
            )),
            ("PROPFIND", HOME) => ms(&[
                resp(HOME, "<d:resourcetype><d:collection/></d:resourcetype>"),
                resp(PERSONAL, &calendar_props("Personal", true, "VEVENT")),
                resp(
                    SHARED,
                    &calendar_props("Team &amp; Friends", false, "VEVENT"),
                ),
                resp(TASKS, &calendar_props("Tasks", true, "VTODO")),
            ]
            .concat()),
            ("PROPFIND", p) => match dav.resources.get(p) {
                Some((etag, _)) => ms(&resp(p, &format!("<d:getetag>{}</d:getetag>", etag))),
                None => Reply::new(404, ""),
            },
            ("REPORT", collection) => {
                let mut out = String::new();
                if req.body.contains("calendar-multiget") {
                    for href in req
                        .body
                        .split("<d:href>")
                        .skip(1)
                        .filter_map(|s| s.split("</d:href>").next())
                    {
                        let href = decode(href);
                        if let Some((etag, body)) = dav.resources.get(&href) {
                            let data = body.replace('&', "&amp;").replace('<', "&lt;");
                            out.push_str(&resp(&href, &format!("<d:getetag>{}</d:getetag><c:calendar-data>{}</c:calendar-data>", etag, data)));
                        }
                    }
                } else {
                    let mut keys: Vec<_> = dav
                        .resources
                        .keys()
                        .filter(|k| k.starts_with(collection))
                        .cloned()
                        .collect();
                    keys.sort();
                    for k in keys {
                        out.push_str(&resp(
                            &k.replace(' ', "%20"),
                            &format!("<d:getetag>{}</d:getetag>", dav.resources[&k].0),
                        ));
                    }
                }
                ms(&out)
            }
            ("PUT", p) => {
                if p.starts_with(SHARED) {
                    return Reply::new(403, "read-only");
                }
                let current = dav.resources.get(p).map(|(e, _)| e.clone());
                if req.header("if-none-match") == Some("*") && current.is_some() {
                    return Reply::new(412, "");
                }
                if let Some(m) = req.header("if-match")
                    && current.as_deref() != Some(m)
                {
                    return Reply::new(412, "");
                }
                let etag = dav.put(p, &req.body);
                Reply::new(if current.is_some() { 204 } else { 201 }, "").header("ETag", &etag)
            }
            ("DELETE", p) => {
                let Some((etag, _)) = dav.resources.get(p).cloned() else {
                    return Reply::new(404, "");
                };
                if let Some(m) = req.header("if-match")
                    && m != etag
                {
                    return Reply::new(412, "");
                }
                dav.resources.remove(p);
                Reply::new(204, "")
            }
            ("GET", p) => match dav.resources.get(p) {
                Some((etag, body)) => Reply::new(200, body.clone()).header("ETag", etag),
                None => Reply::new(404, ""),
            },
            _ => Reply::new(405, ""),
        }
    })
}

/// A VEVENT document as another client would write it.
pub fn ics(uid: &str, summary: &str, start: &str, end: &str, last_modified: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Other Client//EN\r\nBEGIN:VEVENT\r\nUID:{}\r\nDTSTAMP:{}\r\n\
LAST-MODIFIED:{}\r\nDTSTART:{}\r\nDTEND:{}\r\nSUMMARY:{}\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT5M\r\n\
END:VALARM\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        uid, last_modified, last_modified, start, end, summary
    )
}

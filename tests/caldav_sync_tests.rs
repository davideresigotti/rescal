use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use rescal::store::ics::{Event, IcsParser};
use rescal::sync::caldav::CaldavClient;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone)]
struct RecordedRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: String,
}

#[derive(Debug, Clone)]
struct MockResource {
    etag: String,
    ics: String,
}

struct MockCaldavState {
    resources: HashMap<String, MockResource>,
    requests: Vec<RecordedRequest>,
    etag_counter: u64,
}

impl MockCaldavState {
    fn new() -> Self {
        Self {
            resources: HashMap::new(),
            requests: Vec::new(),
            etag_counter: 1,
        }
    }

    fn next_etag(&mut self) -> String {
        let e = format!("\"etag-{}\"", self.etag_counter);
        self.etag_counter += 1;
        e
    }
}

fn read_http_request(stream: &mut TcpStream) -> Option<RecordedRequest> {
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(500)));
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end;
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => return None,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    header_end = pos;
                    break;
                }
            }
            Err(_) => return None,
        }
    }

    let header_str = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let mut lines = header_str.lines();
    let req_line = lines.next()?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let content_len = headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);

    let mut body_bytes = buf[header_end + 4..].to_vec();
    while body_bytes.len() < content_len {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => body_bytes.extend_from_slice(&chunk[..n]),
            Err(_) => break,
        }
    }
    body_bytes.truncate(content_len);
    let body = String::from_utf8_lossy(&body_bytes).into_owned();

    Some(RecordedRequest {
        method,
        path,
        headers,
        body,
    })
}

fn send_response(stream: &mut TcpStream, status: &str, headers: &[(&str, &str)], body: &str) {
    let mut resp = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in headers {
        resp.push_str(&format!("{k}: {v}\r\n"));
    }
    resp.push_str("\r\n");
    resp.push_str(body);
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn spawn_mock_server(
    state: Arc<Mutex<MockCaldavState>>,
    stop: Arc<AtomicBool>,
) -> (String, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://127.0.0.1:{}", addr.port());

    let handle = std::thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    if let Some(req) = read_http_request(&mut stream) {
                        let mut st = state.lock().unwrap();
                        st.requests.push(req.clone());

                        match req.method.as_str() {
                            "REPORT" => {
                                if req.body.contains("calendar-multiget") {
                                    let mut xml = String::from(
                                        r#"<?xml version="1.0"?><D:multistatus xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">"#,
                                    );
                                    for (href, res) in &st.resources {
                                        if req.body.contains(href) {
                                            xml.push_str(&format!(
                                                "<D:response><D:href>{href}</D:href><D:propstat><D:prop><D:getetag>{}</D:getetag><C:calendar-data>{}</C:calendar-data></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>",
                                                xml_escape(&res.etag),
                                                xml_escape(&res.ics),
                                            ));
                                        }
                                    }
                                    xml.push_str("</D:multistatus>");
                                    send_response(
                                        &mut stream,
                                        "207 Multi-Status",
                                        &[("Content-Type", "application/xml")],
                                        &xml,
                                    );
                                } else if req.body.contains("<C:calendar-data/>") {
                                    let mut xml = String::from(
                                        r#"<?xml version="1.0"?><D:multistatus xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">"#,
                                    );
                                    for (href, res) in &st.resources {
                                        xml.push_str(&format!(
                                            "<D:response><D:href>{href}</D:href><D:propstat><D:prop><D:getetag>{}</D:getetag><C:calendar-data>{}</C:calendar-data></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>",
                                            xml_escape(&res.etag),
                                            xml_escape(&res.ics),
                                        ));
                                    }
                                    xml.push_str("</D:multistatus>");
                                    send_response(
                                        &mut stream,
                                        "207 Multi-Status",
                                        &[("Content-Type", "application/xml")],
                                        &xml,
                                    );
                                } else {
                                    // ETag-only REPORT
                                    let mut xml = String::from(
                                        r#"<?xml version="1.0"?><D:multistatus xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">"#,
                                    );
                                    for (href, res) in &st.resources {
                                        xml.push_str(&format!(
                                            "<D:response><D:href>{href}</D:href><D:propstat><D:prop><D:getetag>{}</D:getetag></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response>",
                                            xml_escape(&res.etag),
                                        ));
                                    }
                                    xml.push_str("</D:multistatus>");
                                    send_response(
                                        &mut stream,
                                        "207 Multi-Status",
                                        &[("Content-Type", "application/xml")],
                                        &xml,
                                    );
                                }
                            }
                            "GET" => {
                                if let Some(res) = st.resources.get(&req.path).cloned() {
                                    send_response(
                                        &mut stream,
                                        "200 OK",
                                        &[
                                            ("Content-Type", "text/calendar"),
                                            ("ETag", &res.etag),
                                        ],
                                        &res.ics,
                                    );
                                } else {
                                    send_response(&mut stream, "404 Not Found", &[], "");
                                }
                            }
                            "PUT" => {
                                let new_etag = st.next_etag();
                                st.resources.insert(
                                    req.path.clone(),
                                    MockResource {
                                        etag: new_etag.clone(),
                                        ics: req.body.clone(),
                                    },
                                );
                                send_response(
                                    &mut stream,
                                    "201 Created",
                                    &[("ETag", &new_etag)],
                                    "",
                                );
                            }
                            "DELETE" => {
                                st.resources.remove(&req.path);
                                send_response(&mut stream, "204 No Content", &[], "");
                            }
                            _ => send_response(&mut stream, "405 Method Not Allowed", &[], ""),
                        }
                    }
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    (base_url, handle)
}

#[test]
fn test_caldav_incremental_sync_and_fresh_etag_update() {
    let base = std::env::temp_dir().join(format!("rescal_caldav_test_{}", uuid::Uuid::new_v4()));
    let data_home = base.join("data");
    let state_home = base.join("state");
    let cache_home = base.join("cache");
    std::fs::create_dir_all(&data_home).unwrap();
    std::fs::create_dir_all(&state_home).unwrap();
    std::fs::create_dir_all(&cache_home).unwrap();

    // Save old XDG env vars and point strictly at isolated temp dirs.
    let old_data = std::env::var("XDG_DATA_HOME").ok();
    let old_state = std::env::var("XDG_STATE_HOME").ok();
    let old_cache = std::env::var("XDG_CACHE_HOME").ok();
    unsafe {
        std::env::set_var("XDG_DATA_HOME", &data_home);
        std::env::set_var("XDG_STATE_HOME", &state_home);
        std::env::set_var("XDG_CACHE_HOME", &cache_home);
    }

    let state = Arc::new(Mutex::new(MockCaldavState::new()));
    let stop = Arc::new(AtomicBool::new(false));
    let (base_url, handle) = spawn_mock_server(state.clone(), stop.clone());

    let ics1 = "BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
BEGIN:VEVENT\r\n\
UID:remote-ev-1\r\n\
DTSTAMP:20260908T100000Z\r\n\
LAST-MODIFIED:20260908T100000Z\r\n\
DTSTART:20260910T100000Z\r\n\
DTEND:20260910T110000Z\r\n\
SUMMARY:Initial Remote Event\r\n\
ATTENDEE;CN=Alex:mailto:alex@example.com\r\n\
BEGIN:VALARM\r\n\
ACTION:DISPLAY\r\n\
DESCRIPTION:Alarm text\r\n\
TRIGGER:-PT10M\r\n\
END:VALARM\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

    {
        let mut st = state.lock().unwrap();
        let etag = st.next_etag();
        st.resources.insert(
            "/user/work/file1.ics".to_string(),
            MockResource {
                etag,
                ics: ics1.to_string(),
            },
        );
    }

    let client = CaldavClient::new_with_password(
        "work",
        &format!("{base_url}/user/work/"),
        "user",
        "rescal_caldav",
        "test-pass",
        None,
    );

    // 1. Initial sync pulls remote-ev-1.
    let pulled = client.sync_with_verbosity(false, false).unwrap();
    assert_eq!(pulled, 1);
    assert!(rescal::sync::caldav::has_synced_calendar("work"));
    let local_file = data_home.join("rescal/calendars/work/remote-ev-1.ics");
    assert!(local_file.exists());

    // 2. Second sync with unchanged ETag must do ETag-only REPORT and ZERO multiget/GET/PUT.
    state.lock().unwrap().requests.clear();
    let noop = client.sync_with_verbosity(false, false).unwrap();
    assert_eq!(noop, 0);
    {
        let st = state.lock().unwrap();
        assert_eq!(st.requests.len(), 1);
        assert_eq!(st.requests[0].method, "REPORT");
        assert!(!st.requests[0].body.contains("calendar-data"));
        assert!(!st.requests[0].body.contains("calendar-multiget"));
    }

    // 3. Remote updates ETag & summary -> incremental sync fetches ONLY via multiget.
    let ics1_v2 = ics1
        .replace("Initial Remote Event", "Remote Updated Event")
        .replace("LAST-MODIFIED:20260908T100000Z", "LAST-MODIFIED:20260908T110000Z");
    let v2_etag = {
        let mut st = state.lock().unwrap();
        st.requests.clear();
        let etag = st.next_etag();
        st.resources.insert(
            "/user/work/file1.ics".to_string(),
            MockResource {
                etag: etag.clone(),
                ics: ics1_v2,
            },
        );
        etag
    };

    let updated = client.sync_with_verbosity(false, false).unwrap();
    assert_eq!(updated, 1);
    {
        let st = state.lock().unwrap();
        assert_eq!(st.requests.len(), 2);
        assert_eq!(st.requests[0].method, "REPORT");
        assert!(st.requests[1].body.contains("calendar-multiget"));
    }
    let parsed_v2 = IcsParser::parse_file(&local_file, "work").unwrap();
    assert_eq!(parsed_v2.summary, "Remote Updated Event");

    // 4. update_event uses fresh ETag from GET even when server ETag changed out-of-band.
    let newer_etag = {
        let mut st = state.lock().unwrap();
        st.requests.clear();
        let etag = st.next_etag();
        let res = st.resources.get_mut("/user/work/file1.ics").unwrap();
        res.etag = etag.clone();
        assert_ne!(etag, v2_etag);
        etag
    };
    let mut edited = parsed_v2.clone();
    edited.summary = "Local Edit Preserving Alarm".to_string();
    edited.last_modified = Some(
        DateTime::parse_from_rfc3339("2026-09-08T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc),
    );
    client.update_event(&edited).unwrap();
    IcsParser::write_to_file(&edited, &data_home.join("rescal/calendars/work")).unwrap();
    {
        let st = state.lock().unwrap();
        let put_req = st.requests.iter().find(|r| r.method == "PUT").unwrap();
        assert_eq!(
            put_req.headers.get("if-match").map(String::as_str),
            Some(newer_etag.as_str())
        );
        assert!(put_req.body.contains("BEGIN:VALARM"));
        assert!(put_req.body.contains("DESCRIPTION:Alarm text"));
        assert!(put_req.body.contains("ATTENDEE;CN=Alex:mailto:alex@example.com"));
        assert!(put_req.body.contains("SUMMARY:Local Edit Preserving Alarm"));
    }

    // 5. Locally created UUID event is pushed with If-None-Match: *.
    let new_uuid = uuid::Uuid::new_v4().to_string();
    let d = NaiveDate::from_ymd_opt(2026, 9, 12).unwrap();
    let local_ev = Event::new(
        new_uuid.clone(),
        "work".to_string(),
        "Offline Created".to_string(),
        NaiveDateTime::new(d, NaiveTime::from_hms_opt(15, 0, 0).unwrap()),
        NaiveDateTime::new(d, NaiveTime::from_hms_opt(16, 0, 0).unwrap()),
    );
    IcsParser::write_to_file(&local_ev, &data_home.join("rescal/calendars/work")).unwrap();
    state.lock().unwrap().requests.clear();
    let pushed = client.sync_with_verbosity(false, false).unwrap();
    assert_eq!(pushed, 1);
    {
        let st = state.lock().unwrap();
        let put_req = st.requests.iter().find(|r| r.method == "PUT").unwrap();
        assert_eq!(
            put_req.headers.get("if-none-match").map(String::as_str),
            Some("*")
        );
        assert!(put_req.path.contains(&new_uuid));
    }

    // 6. Remote deletion removes the previously synced local file.
    {
        let mut st = state.lock().unwrap();
        st.resources.remove("/user/work/file1.ics");
    }
    let deleted = client.sync_with_verbosity(false, false).unwrap();
    assert_eq!(deleted, 1);
    assert!(!local_file.exists());

    stop.store(true, Ordering::Relaxed);
    let _ = handle.join();

    unsafe {
        match old_data {
            Some(v) => std::env::set_var("XDG_DATA_HOME", v),
            None => std::env::remove_var("XDG_DATA_HOME"),
        }
        match old_state {
            Some(v) => std::env::set_var("XDG_STATE_HOME", v),
            None => std::env::remove_var("XDG_STATE_HOME"),
        }
        match old_cache {
            Some(v) => std::env::set_var("XDG_CACHE_HOME", v),
            None => std::env::remove_var("XDG_CACHE_HOME"),
        }
    }
    let _ = std::fs::remove_dir_all(&base);
}

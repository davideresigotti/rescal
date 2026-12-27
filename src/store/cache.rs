//! Self-validating binary event index cache stored under `$XDG_CACHE_HOME/rescal/`.
//!
//! Avoids re-reading and re-parsing thousands of `.ics` files on warm CLI/TUI startups.
//! Automatically invalidates when the root calendar directory, any calendar subdirectory
//! metadata (`mtime`, `ctime`, `len`), or the local timezone signature changes, and
//! fails closed to a full `.ics` scan on any corruption or version mismatch.

use crate::config::Config;
use crate::store::ics::Event;
use crate::store::index::EventIndex;
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const MAGIC: &[u8; 4] = b"RSC1";
const VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
struct DirStamp {
    name: String,
    mtime_secs: i64,
    mtime_nanos: u32,
    ctime_secs: i64,
    ctime_nanos: u32,
    len: u64,
}

fn dir_stamp(name: String, meta: &fs::Metadata) -> DirStamp {
    let (mtime_secs, mtime_nanos) = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| (d.as_secs() as i64, d.subsec_nanos()))
        .unwrap_or((0, 0));

    #[cfg(unix)]
    let (ctime_secs, ctime_nanos, len) = {
        use std::os::unix::fs::MetadataExt;
        (meta.ctime(), meta.ctime_nsec() as u32, meta.len())
    };
    #[cfg(not(unix))]
    let (ctime_secs, ctime_nanos, len) = (mtime_secs, mtime_nanos, meta.len());

    DirStamp {
        name,
        mtime_secs,
        mtime_nanos,
        ctime_secs,
        ctime_nanos,
        len,
    }
}

fn collect_stamps(cal_dir: &Path) -> Option<(DirStamp, Vec<DirStamp>)> {
    let root_meta = fs::metadata(cal_dir).ok()?;
    if !root_meta.is_dir() {
        return None;
    }
    let root = dir_stamp(String::new(), &root_meta);
    let mut subdirs = Vec::new();
    for entry in fs::read_dir(cal_dir).ok()? {
        let entry = entry.ok()?;
        let path = entry.path();
        let meta = fs::metadata(&path).ok()?;
        if meta.is_dir() {
            let name = entry.file_name().to_string_lossy().into_owned();
            subdirs.push(dir_stamp(name, &meta));
        }
    }
    subdirs.sort_by(|a, b| a.name.cmp(&b.name));
    Some((root, subdirs))
}

fn tz_signature() -> (i32, i32) {
    let jan = NaiveDate::from_ymd_opt(2026, 1, 15)
        .and_then(|d| d.and_hms_opt(12, 0, 0))
        .map(|dt| match Local.from_local_datetime(&dt) {
            chrono::LocalResult::Single(l) => l.offset().local_minus_utc(),
            chrono::LocalResult::Ambiguous(l, _) => l.offset().local_minus_utc(),
            chrono::LocalResult::None => 0,
        })
        .unwrap_or(0);
    let jul = NaiveDate::from_ymd_opt(2026, 7, 15)
        .and_then(|d| d.and_hms_opt(12, 0, 0))
        .map(|dt| match Local.from_local_datetime(&dt) {
            chrono::LocalResult::Single(l) => l.offset().local_minus_utc(),
            chrono::LocalResult::Ambiguous(l, _) => l.offset().local_minus_utc(),
            chrono::LocalResult::None => 0,
        })
        .unwrap_or(0);
    (jan, jul)
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

pub fn cache_file_path(cache_dir: &Path, cal_dir: &Path) -> PathBuf {
    let canonical = fs::canonicalize(cal_dir).unwrap_or_else(|_| cal_dir.to_path_buf());
    let hash = fnv1a_64(canonical.to_string_lossy().as_bytes());
    cache_dir.join(format!("index-{hash:016x}.bin"))
}

pub fn invalidate_cache(cache_dir: &Path, cal_dir: &Path) {
    let path = cache_file_path(cache_dir, cal_dir);
    let _ = fs::remove_file(path);
}

pub fn invalidate_default_cache() {
    if let (Ok(cache_dir), Ok(cal_dir)) = (Config::cache_dir(), Config::calendars_dir()) {
        invalidate_cache(&cache_dir, &cal_dir);
    }
}

pub fn load_cached_index(cache_dir: &Path, cal_dir: &Path) -> Option<EventIndex> {
    let path = cache_file_path(cache_dir, cal_dir);
    let bytes = fs::read(&path).ok()?;
    let (expected_root, expected_subs) = collect_stamps(cal_dir)?;
    let expected_path = fs::canonicalize(cal_dir)
        .unwrap_or_else(|_| cal_dir.to_path_buf())
        .to_string_lossy()
        .into_owned();
    let (tz_jan, tz_jul) = tz_signature();

    let mut r = Reader::new(&bytes);
    if r.read_bytes(4)? != MAGIC {
        return None;
    }
    if r.read_u32()? != VERSION {
        return None;
    }
    if r.read_i32()? != tz_jan || r.read_i32()? != tz_jul {
        return None;
    }
    if r.read_str()? != expected_path {
        return None;
    }
    if read_stamp(&mut r, String::new())? != expected_root {
        return None;
    }
    let sub_count = r.read_u32()? as usize;
    if sub_count != expected_subs.len() {
        return None;
    }
    for expected in &expected_subs {
        let name = r.read_str()?.to_string();
        let stamp = read_stamp(&mut r, name)?;
        if stamp != *expected {
            return None;
        }
    }

    let cal_id_count = r.read_u32()? as usize;
    if cal_id_count > 10_000 {
        return None;
    }
    let mut cal_ids = Vec::with_capacity(cal_id_count);
    for _ in 0..cal_id_count {
        cal_ids.push(r.read_str()?.to_string());
    }

    let event_count = r.read_u32()? as usize;
    if event_count > 5_000_000 {
        return None;
    }
    let mut index = EventIndex::with_capacity(event_count);
    for _ in 0..event_count {
        let uid = r.read_str()?.to_string();
        let cal_idx = r.read_u32()? as usize;
        let calendar_id = cal_ids.get(cal_idx)?.clone();
        let summary = r.read_str()?.to_string();
        let description = r.read_opt_str()?;
        let location = r.read_opt_str()?;
        let start = read_naive_dt(&mut r)?;
        let end = read_naive_dt(&mut r)?;
        let all_day = r.read_u8()? != 0;
        let rrule = r.read_opt_str()?;
        let last_modified = read_opt_utc_dt(&mut r)?;
        let created = read_opt_utc_dt(&mut r)?;

        index.insert(Event {
            uid,
            calendar_id,
            summary,
            description,
            location,
            start,
            end,
            all_day,
            rrule,
            last_modified,
            created,
        });
    }

    if r.remaining() != 0 {
        return None;
    }
    Some(index)
}

pub fn save_cached_index(cache_dir: &Path, cal_dir: &Path, index: &EventIndex) {
    let Some((root_stamp, sub_stamps)) = collect_stamps(cal_dir) else {
        return;
    };
    if fs::create_dir_all(cache_dir).is_err() {
        return;
    }
    let canonical = fs::canonicalize(cal_dir)
        .unwrap_or_else(|_| cal_dir.to_path_buf())
        .to_string_lossy()
        .into_owned();
    let (tz_jan, tz_jul) = tz_signature();

    let mut cal_ids: Vec<&str> = Vec::new();
    let mut cal_map: std::collections::HashMap<&str, u32> = std::collections::HashMap::new();
    for ev in index.values() {
        if !cal_map.contains_key(ev.calendar_id.as_str()) {
            let idx = cal_ids.len() as u32;
            cal_ids.push(ev.calendar_id.as_str());
            cal_map.insert(ev.calendar_id.as_str(), idx);
        }
    }

    let mut buf = Vec::with_capacity(index.len() * 128 + 256);
    buf.extend_from_slice(MAGIC);
    write_u32(&mut buf, VERSION);
    write_i32(&mut buf, tz_jan);
    write_i32(&mut buf, tz_jul);
    write_str(&mut buf, &canonical);
    write_stamp(&mut buf, &root_stamp);
    write_u32(&mut buf, sub_stamps.len() as u32);
    for s in &sub_stamps {
        write_str(&mut buf, &s.name);
        write_stamp(&mut buf, s);
    }

    write_u32(&mut buf, cal_ids.len() as u32);
    for id in &cal_ids {
        write_str(&mut buf, id);
    }

    write_u32(&mut buf, index.len() as u32);
    for ev in index.values() {
        write_str(&mut buf, &ev.uid);
        let cal_idx = cal_map.get(ev.calendar_id.as_str()).copied().unwrap_or(0);
        write_u32(&mut buf, cal_idx);
        write_str(&mut buf, &ev.summary);
        write_opt_str(&mut buf, ev.description.as_deref());
        write_opt_str(&mut buf, ev.location.as_deref());
        write_naive_dt(&mut buf, ev.start);
        write_naive_dt(&mut buf, ev.end);
        buf.push(u8::from(ev.all_day));
        write_opt_str(&mut buf, ev.rrule.as_deref());
        write_opt_utc_dt(&mut buf, ev.last_modified);
        write_opt_utc_dt(&mut buf, ev.created);
    }

    let target = cache_file_path(cache_dir, cal_dir);
    let tmp = cache_dir.join(format!(
        ".tmp_{}_{}",
        std::process::id(),
        uuid::Uuid::new_v4()
    ));
    if fs::write(&tmp, &buf).is_ok() {
        let _ = fs::rename(&tmp, &target);
    } else {
        let _ = fs::remove_file(&tmp);
    }
}

fn write_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn write_i32(buf: &mut Vec<u8>, v: i32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn write_i64(buf: &mut Vec<u8>, v: i64) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn write_u64(buf: &mut Vec<u8>, v: u64) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn write_str(buf: &mut Vec<u8>, s: &str) {
    write_u32(buf, s.len() as u32);
    buf.extend_from_slice(s.as_bytes());
}

fn write_opt_str(buf: &mut Vec<u8>, s: Option<&str>) {
    match s {
        Some(val) => {
            buf.push(1);
            write_str(buf, val);
        }
        None => buf.push(0),
    }
}

fn write_stamp(buf: &mut Vec<u8>, s: &DirStamp) {
    write_i64(buf, s.mtime_secs);
    write_u32(buf, s.mtime_nanos);
    write_i64(buf, s.ctime_secs);
    write_u32(buf, s.ctime_nanos);
    write_u64(buf, s.len);
}

fn write_naive_dt(buf: &mut Vec<u8>, dt: NaiveDateTime) {
    let ts = dt.and_utc();
    write_i64(buf, ts.timestamp());
    write_u32(buf, ts.timestamp_subsec_nanos());
}

fn write_opt_utc_dt(buf: &mut Vec<u8>, dt: Option<DateTime<Utc>>) {
    match dt {
        Some(ts) => {
            buf.push(1);
            write_i64(buf, ts.timestamp());
            write_u32(buf, ts.timestamp_subsec_nanos());
        }
        None => buf.push(0),
    }
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn read_bytes(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(len)?;
        let slice = self.data.get(self.pos..end)?;
        self.pos = end;
        Some(slice)
    }

    fn read_u8(&mut self) -> Option<u8> {
        Some(self.read_bytes(1)?[0])
    }

    fn read_u32(&mut self) -> Option<u32> {
        let b: [u8; 4] = self.read_bytes(4)?.try_into().ok()?;
        Some(u32::from_le_bytes(b))
    }

    fn read_i32(&mut self) -> Option<i32> {
        let b: [u8; 4] = self.read_bytes(4)?.try_into().ok()?;
        Some(i32::from_le_bytes(b))
    }

    fn read_i64(&mut self) -> Option<i64> {
        let b: [u8; 8] = self.read_bytes(8)?.try_into().ok()?;
        Some(i64::from_le_bytes(b))
    }

    fn read_u64(&mut self) -> Option<u64> {
        let b: [u8; 8] = self.read_bytes(8)?.try_into().ok()?;
        Some(u64::from_le_bytes(b))
    }

    fn read_str(&mut self) -> Option<&'a str> {
        let len = self.read_u32()? as usize;
        std::str::from_utf8(self.read_bytes(len)?).ok()
    }

    fn read_opt_str(&mut self) -> Option<Option<String>> {
        match self.read_u8()? {
            0 => Some(None),
            1 => Some(Some(self.read_str()?.to_string())),
            _ => None,
        }
    }
}

fn read_stamp(r: &mut Reader<'_>, name: String) -> Option<DirStamp> {
    Some(DirStamp {
        name,
        mtime_secs: r.read_i64()?,
        mtime_nanos: r.read_u32()?,
        ctime_secs: r.read_i64()?,
        ctime_nanos: r.read_u32()?,
        len: r.read_u64()?,
    })
}

fn read_naive_dt(r: &mut Reader<'_>) -> Option<NaiveDateTime> {
    let secs = r.read_i64()?;
    let nanos = r.read_u32()?;
    DateTime::from_timestamp(secs, nanos).map(|dt| dt.naive_utc())
}

fn read_opt_utc_dt(r: &mut Reader<'_>) -> Option<Option<DateTime<Utc>>> {
    match r.read_u8()? {
        0 => Some(None),
        1 => {
            let secs = r.read_i64()?;
            let nanos = r.read_u32()?;
            Some(Some(DateTime::from_timestamp(secs, nanos)?))
        }
        _ => None,
    }
}

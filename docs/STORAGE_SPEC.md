# Local Storage Specification

`rescal` uses an offline-first storage layout based on standard RFC 5545 `.ics` (iCalendar) files.

---

## 1. Directory Hierarchy

Following the XDG Base Directory Specification:

```text
$XDG_DATA_HOME/rescal/calendars/
├── default/
│   ├── 550e8400-e29b-41d4-a716-446655440000.ics
│   ├── e3b0c442-98fc-1c14-9afb-f4c59d185180.ics
│   └── ...
├── work/
│   ├── ...
└── personal/
    └── ...
```

---

## 2. File Format & UID Mapping

- Each event is persisted as an individual `.ics` file named `<uid>.ics`.
- The filename corresponds exactly to the `UID` property inside the `VEVENT` component.
- Standard RFC 5545 fields supported:
  - `UID`: Universally Unique Identifier (UUID v4 or remote provider UID).
  - `DTSTART`: Event start date/time (UTC or local time with TZID).
  - `DTEND` or `DURATION`: Event end time or ISO-8601 duration (`PT1H30M`, `P2D`, etc.).
  - `SUMMARY`: Event title.
  - `DESCRIPTION`: Event notes/details (parameterized properties such as `DESCRIPTION;ALTREP="..."` supported).
  - `LOCATION`: Event venue or meeting link.
  - `RRULE`: Recurrence rules (`DAILY`, `WEEKLY` with `BYDAY`/`INTERVAL`/`COUNT`, `MONTHLY` with ordinal `BYDAY` such as `2MO`/`-1FR`, `YEARLY`).
  - `STATUS`: `CONFIRMED`, `TENTATIVE`, `CANCELLED`.
  - `LAST-MODIFIED`: Timestamp of the last local or remote edit.
  - Nested `VALARM` blocks inside `VEVENT` are ignored during event property extraction and preserved intact on remote merges.

---

## 3. In-Memory Index & Binary Cache

To ensure sub-10ms CLI startup and instantaneous TUI rendering:
- `EventIndex` maintains a `HashMap<String, Event>` primary store alongside secondary indexes:
  - `BTreeMap<NaiveDate, Vec<String>>` for non-recurring events spanning ≤ 366 days (`O(log D + K)` day/range queries, zero-allocation `count_for_date`).
  - `HashMap<String, RecurrenceRule>` for pre-parsed recurring events.
  - `HashSet<String>` for non-recurring events spanning > 366 days.
- Cold disk loads scan calendar `.ics` files in parallel (when ≥ 64 files) using scoped worker threads.
- A self-validating binary index cache is written atomically to `$XDG_CACHE_HOME/rescal/index-<hash>.bin`. It validates magic/version, local timezone signature, canonical path, and directory metadata (`mtime`, `ctime`, `len`) for every calendar subdirectory, invalidating automatically on any local mutation or sync and falling back transparently to a full `.ics` scan on any mismatch or corruption.
- Modifications (duration change, shifting time) rewrite the corresponding file atomically and update secondary indexes in place.

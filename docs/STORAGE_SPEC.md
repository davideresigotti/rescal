# Local Storage Specification

`calres` uses an offline-first storage layout based on standard RFC 5545 `.ics` (iCalendar) files.

---

## 1. Directory Hierarchy

Following the XDG Base Directory Specification:

```text
$XDG_DATA_HOME/calres/calendars/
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
  - `DTEND` or `DURATION`: Event end time or duration.
  - `SUMMARY`: Event title.
  - `DESCRIPTION`: Event notes/details.
  - `LOCATION`: Event venue or meeting link.
  - `STATUS`: `CONFIRMED`, `TENTATIVE`, `CANCELLED`.
  - `LAST-MODIFIED`: Timestamp of the last local or remote edit.

---

## 3. In-Memory Index

To ensure sub-10ms CLI startup and instantaneous TUI rendering:
- The local store maintains an in-memory index keyed by date range (`NaiveDate` -> vector of events).
- Disk reads scan `.ics` files in the relevant calendar directories.
- Modifications (duration change, shifting time) rewrite the corresponding file atomically.

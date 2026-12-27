# Local Storage Specification

`rescal` stores events as standard RFC 5545 `.ics` files and keeps everything it needs to
work offline on disk, following the XDG Base Directory Specification.

---

## 1. Directory Hierarchy

```text
$XDG_CONFIG_HOME/rescal/
└── config.toml                     # non-secret settings (see README)

$XDG_DATA_HOME/rescal/
├── calendars/
│   ├── default/
│   │   ├── 550e8400-e29b-41d4-a716-446655440000.ics
│   │   └── …
│   ├── personal/                   # e.g. a CalDAV calendar
│   └── work/                       # e.g. a Google calendar
├── google_credentials.json         # mode 0600
└── caldav_credentials.json         # mode 0600

$XDG_STATE_HOME/rescal/
├── sync/<calendar_id>.json         # sync state per remote calendar
└── sync.lock                       # held while a sync runs
```

The project was previously called **calres**. On first start, existing `calres/` directories
under each XDG base directory are moved to `rescal/` (only if no `rescal/` directory exists
yet), so events, credentials and sync state carry over unchanged.

---

## 2. Event Files

- One **calendar object** per file: a `VEVENT`, or a recurring master together with its
  overrides (`RECURRENCE-ID`) sharing one `UID`.
- The file name is the UID with unsafe characters replaced (`<uid>.ics`); files written by
  other tools keep their name.
- Files are written atomically (temporary file + rename), CRLF line endings, folded at
  75 octets.
- **Interpreted properties**: `UID`, `DTSTART`, `DTEND` / `DURATION`, `SUMMARY`,
  `DESCRIPTION`, `LOCATION`, `STATUS`, `RRULE`, `EXDATE`, `RECURRENCE-ID`,
  `LAST-MODIFIED`, `CREATED`, `DTSTAMP`.
- **Everything else is preserved verbatim** — `VALARM`, `ATTENDEE`, `CATEGORIES`, `X-…`
  properties, calendar-level `VTIMEZONE` — so editing an event created elsewhere never
  loses data.
- **Time zones**: UTC (`…Z`) and `TZID=` values are converted to the system time zone when
  read. When written, an event keeps its original `TZID`; otherwise recurring events use
  floating local time (keeping their wall-clock time across DST) and single events UTC.
- Files containing several UIDs (e.g. an exported calendar dropped into a calendar
  directory) are split into one file per UID on load. Files that cannot be parsed are
  skipped (the TUI reports how many).

---

## 3. In-Memory Index

`Store::load` reads all calendar directories in parallel. The `EventIndex` buckets single
events by every date they cover and keeps recurring masters with their parsed `RRULE`, so
"events on day X" is cheap even when the month and year views ask for every day. Events
are identified by `(calendar_id, UID, RECURRENCE-ID)`, so the same UID in two calendars
(e.g. holiday calendars in two languages) never collides.

---

## 4. Sync State

`$XDG_STATE_HOME/rescal/sync/<calendar_id>.json` maps each local UID to:

```json
{ "entries": { "<uid>": { "remote_id": "<Google event id or CalDAV path>",
                          "etag": "\"…\"", "hash": "<content fingerprint>" } } }
```

The fingerprint covers the event content but not timestamps. If the local file's
fingerprint differs from `hash`, it was edited locally; if the server's ETag differs from
`etag`, it changed remotely; a missing file means a local deletion. Deleting local files
without deleting this state would therefore propagate deletions — `rescal logout --remove`
removes both together. Removing the state alone is safe: the next sync re-matches files
with remote events by UID.

---

## 5. Credentials

Secrets are never stored in `config.toml`, printed, or logged. Both files are created with
mode `0600` from the start (written to a `0600` temp file, then renamed):

| File | Content |
| --- | --- |
| `google_credentials.json` | `client_secret`, `refresh_token`, cached `access_token`, `expires_at` |
| `caldav_credentials.json` | `{"accounts": {"<account id>": {"password": "…"}}}` |

The non-secret Google client ID and CalDAV server URLs / usernames live in `config.toml`.
`rescal logout` deletes the files; see [SYNC_PROVIDERS.md](SYNC_PROVIDERS.md).

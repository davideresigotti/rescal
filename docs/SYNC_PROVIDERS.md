# Sync Providers Specification

`rescal` provides two-way calendar synchronization with remote providers, completely decoupled from the local TUI and CLI rendering loops.

---

## 1. Local-First Architecture

All events are stored locally in standard RFC 5545 `.ics` files under `$XDG_DATA_HOME/rescal/calendars/<calendar_id>/`.
The sync engine operates as an asynchronous background worker that reconciles local files with remote endpoints.

---

## 2. Google Calendar Provider

Supports Google Calendar via OAuth2 Device Authorization flow.

### Configuration (`config.toml`)
```toml
[[calendars]]
id = "work"
name = "Work"
type = "google"
url = "user@example.com"
client_id = "YOUR_CLIENT_ID"
auth_service = "rescal_google_oauth"
color = "green"
read_only = false
```

---

## 3. CalDAV / Radicale Provider

Supports self-hosted CalDAV servers such as Radicale via WebDAV/CalDAV (`PROPFIND`, `REPORT`, `GET`, `PUT`, `DELETE`) through `curl`.

### Login & Setup
```bash
rescal login --caldav https://calendar.example.com --username user
rescal login --caldav https://calendar.example.com --username user --ca-cert ~/.local/share/rescal/ca/root.crt
```
`login --caldav` discovers all VEVENT collections under the user home, saves the password securely, writes one `type = "caldav"` entry per calendar to `config.toml`, and runs the initial sync.

### Configuration (`config.toml`)
```toml
[[calendars]]
id = "personal"
name = "Personal"
type = "caldav"
url = "https://calendar.example.com/user/personal/"
user = "user"
auth_service = "rescal_caldav"
color = "blue"
read_only = false
```

### Synchronization semantics
- **ETag-first incremental sync**: Subsequent syncs issue a lightweight `REPORT calendar-query` requesting only `D:getetag`, compare ETags and local `LAST-MODIFIED` timestamps against cached state, and fetch only changed or new items via batched `REPORT calendar-multiget` (falling back to per-resource `GET` if the server does not return `207`). Initial syncs pull `VEVENT` payloads in a single `REPORT`.
- Resource filenames, ETags, `LAST-MODIFIED`, and ignored `RECURRENCE-ID` override hrefs are tracked in `$XDG_STATE_HOME/rescal/caldav_state.json` (guarded by an in-process mutex for safe parallel multi-calendar sync).
- Multiple remote calendars sync concurrently (up to 4 worker threads).
- Remote `DTSTART`/`DTEND` values ending in `Z` are converted to local time; uploads are serialized as UTC `Z`.
- Updates fetch the latest resource body and ETag via `GET`, merge managed fields into the existing remote ICS payload (preserving `ATTENDEE`, `VALARM`, and extension properties), and send `PUT` with the fresh `If-Match` ETag.
- Conflict resolution uses `LAST-MODIFIED` (local newer than remote by >2s wins, otherwise remote is pulled).
- Offline deletions queue in `$XDG_STATE_HOME/rescal/caldav_pending_deletions.json`.
- Recurrence exceptions (`RECURRENCE-ID`) are skipped and cached by `(href, etag)`; master recurring events sync normally.
- Credentials are passed to `curl` via a temporary `0600` config file (`-K`) inside a `0700` directory rather than command-line `-u` arguments.

---

## 4. Secret Storage & Credentials

Credentials and OAuth refresh tokens are **never** stored in plain text in `config.toml`.
- Google OAuth tokens: `$XDG_DATA_HOME/rescal/google_tokens.json` (`0600`).
- CalDAV credentials (password and optional CA certificate path): `$XDG_DATA_HOME/rescal/caldav_credentials.json` (`0600`).

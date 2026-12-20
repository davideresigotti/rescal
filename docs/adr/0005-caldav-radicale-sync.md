# ADR 0005: Add CalDAV (Radicale) Synchronization Provider

## Status
Accepted

## Context
ADR 0004 removed the incomplete CalDAV stubs and kept Google Calendar as the sole remote provider. The user now runs a self-hosted Radicale CalDAV server and needs `rescal` on the Mac to read and write those calendar collections without Google in the middle.

## Decision
Re-introduce CalDAV as a first-class provider alongside Google Calendar:
- Add `CalendarType::Caldav`, configured per collection with `url`, `user`, and `auth_service`.
- Discover VEVENT collections from a Radicale user home with `rescal login --caldav <url> --username <user>`.
- Talk WebDAV/CalDAV (`PROPFIND`, `REPORT`, `GET`, `PUT`, `DELETE`) through the system `curl` binary, matching the existing Google transport.
- Store the CalDAV password (and optional self-signed CA path) in `$XDG_DATA_HOME/rescal/caldav_credentials.json` with mode `0600`, never in `config.toml`.
- Track remote resource names and ETags in `$XDG_STATE_HOME/rescal/caldav_state.json`; Radicale resource filenames do not always match the event UID.
- Pull VEVENTs with `calendar-data`, convert UTC `Z` times to local wall-clock time, serialize uploads in UTC, and merge edits into the existing remote ICS so unmanaged properties (attendees, alarms, extensions) survive.
- Keep last-modified two-way conflict resolution and offline deletion queueing, matching the Google provider.

## Consequences
- **Positive**:
  - `rescal` works natively with Radicale/CalDAV calendars, including self-signed HTTPS via `--ca-cert`.
  - Existing Google setup remains available.
  - Remote clients keep extended ICS properties after `rescal` edits.
- **Negative**:
  - Recurrence exceptions (`RECURRENCE-ID`) are skipped during CalDAV sync; only master recurring events are synchronized until exception support is designed.
  - CalDAV has no cancelled-event tombstones, so remote deletions are inferred from the previously synced resource state.

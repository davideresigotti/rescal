# ADR 0002: ICS File-Backed Offline-First Storage

## Status
Accepted

## Context
Calendar data is inherently federated and must work seamlessly without internet connectivity. Proprietary database formats (e.g. SQLite alone without interchange or raw JSON) create lock-in, complicate external backups (git, syncthing), and hinder integration with standard tools like `khal`, `vdirsyncer`, or Thunderbird.

## Decision
Adopt RFC 5545 `.ics` (iCalendar) individual files stored under `$XDG_DATA_HOME/rescal/calendars/<calendar-id>/<uid>.ics` as the single source of truth for all calendar events.
- In-memory index structures will cache parsed events during execution for immediate filtering and rendering.
- Any event mutation (adding, editing, shifting time, resizing duration, deleting) writes back directly and atomically to the respective `.ics` file.

## Consequences
- **Positive**: Standard iCalendar compatibility; trivial file backup (git/rsync/syncthing); direct interoperability with other Unix calendar utilities; robust offline behavior.
- **Negative**: Disk I/O must be minimized during cold start by caching or reading on demand.

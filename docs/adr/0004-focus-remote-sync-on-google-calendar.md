# ADR 0004: Focus Remote Synchronization Exclusively on Google Calendar

## Status
Superseded in part by [ADR 0005](0005-caldav-radicale-sync.md) (Google remains supported; CalDAV is re-added for self-hosted servers).

## Context
Initial planning included support for both CalDAV (WebDAV/RFC 4791) and Google Calendar synchronization. However, CalDAV support remained an incomplete stub that introduced unnecessary code surface, menu branching in the login CLI flow, and configuration options that are not utilized.

## Decision
Remove all CalDAV stubs, configuration variants (`CalendarType::Caldav`), and multi-provider interactive selection prompts. Retain Google Calendar as the sole remote synchronization provider for bidirectional sync via OAuth2.

## Consequences
- **Positive**:
  - Streamlines `rescal login` directly into Google Calendar setup without redundant choice prompts.
  - Reduces codebase footprint and dead code by removing unused CalDAV client stubs.
  - Focuses integration testing, two-way sync, and conflict resolution on Google Calendar API.
- **Negative**:
  - Users of independent CalDAV servers (e.g., Nextcloud, Radicale) cannot synchronize remotely until a dedicated provider is formally developed and requested.

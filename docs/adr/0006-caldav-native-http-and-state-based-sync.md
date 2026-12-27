# ADR 0006: CalDAV Provider, Native HTTP Client, and State-Based Sync

## Status
Accepted — supersedes ADR 0004 (Google-only sync) and the `curl` subprocess
decision in ADR 0005. The OAuth loopback + PKCE design of ADR 0005 is unchanged.

## Context
Users want to sync with self-hosted calendar servers (Nextcloud, Radicale, Baïkal,
SOGo, …), which all speak CalDAV (RFC 4791). The previous sync implementation could
not be extended to a second provider:

- Remote calls were made by spawning `curl` with the bearer token in its argument
  list, where any local user can read it from `/proc/<pid>/cmdline`.
- `Store` called Google directly on every mutation, so storage and sync were
  entangled and a second provider would have meant branching everywhere.
- Conflict detection compared wall-clock timestamps with a 2-second fudge factor
  and could not tell "deleted locally" from "never synced", so deletions needed a
  separate `pending_deletions.json` queue.
- Local files were renamed to the Google event ID after upload, so a selected
  event's identity changed underneath the TUI.

## Decision
1. **CalDAV provider** (`sync/caldav.rs`): RFC 6764 discovery (given URL →
   `/.well-known/caldav` → `current-user-principal` → `calendar-home-set` →
   calendars), ETag listing via `calendar-query`, content via `calendar-multiget`
   (falling back to `GET`), and conditional writes (`If-None-Match: *` on create,
   `If-Match` on update/delete). HTTP Basic auth; the password (an app password where
   the server supports them) is stored in `caldav_credentials.json` (`0600`).
2. **Native HTTP** via `ureq` (blocking, no async runtime) with TLS verified against
   the operating-system trust store (`rustls-platform-verifier`), so a self-hosted
   server behind a private CA works once the CA is installed system-wide. Credentials
   only ever travel in request headers.
3. **State-based reconciliation** (`sync/engine.rs`, `sync/state.rs`): per calendar,
   the engine records for each synchronized object its remote ID, the remote ETag,
   and a content fingerprint of the local file. Comparing both sides against that
   record yields create / update / delete decisions per side without relying on
   clocks; only true conflicts (both sides changed) fall back to "newest
   LAST-MODIFIED wins". Local deletions are detected as "in state, file missing", so
   the pending-deletions queue is gone (an existing queue is flushed once).
4. **Providers implement one trait** (`RemoteCalendar`: list / fetch / create /
   update / delete). Google and CalDAV share the engine.
5. **`Store` is local-only.** After a mutation, the CLI and the TUI call
   `sync::push_calendar`, which uploads just the local changes (no listing); the full
   two-way sync runs on `rescal sync` / `r`, and on TUI start-up.
6. **Stable local UIDs.** The local file keeps its UID; the remote ID lives in the
   sync state. Files written by older versions (UID = Google event ID, no state) are
   adopted on the first sync by matching IDs, and never re-uploaded.
7. **Lossless ICS.** Unknown properties and components (alarms, attendees,
   VTIMEZONE, …) are preserved, so editing an event created by another CalDAV client
   never strips its data. UTC and `TZID` times are converted to local time.

New dependencies: `ureq` (HTTP), `roxmltree` (read-only XML for WebDAV multistatus),
`chrono-tz` (`TZID` resolution), `rpassword` (hidden password prompt).

## Consequences
- **Positive**: any CalDAV server works; secrets never appear in process arguments;
  deletions and edits on either side are handled symmetrically; edits are uploaded
  immediately but never block the TUI; one engine is tested against fake servers for
  both providers.
- **Negative**: one more state directory (`$XDG_STATE_HOME/rescal/sync/`) that must
  be cleared together with local events — `rescal logout --remove` does this so a
  local reset can never be mistaken for "delete everything remotely". The binary
  grows by the TLS stack (it no longer depends on a `curl` executable instead).

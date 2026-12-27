# rescal — System Architecture & Module Specification

*Companion documents: [AGENTS.md](AGENTS.md) for agent rules and workflow, [TASKS.md](TASKS.md) for the current task queue.*

## 1. System Overview & Core Behaviour

`rescal` is an offline-first, keyboard-driven terminal calendar (CLI + TUI) written in Rust
for Linux power users. Local RFC 5545 `.ics` files are the source of truth; Google Calendar
and CalDAV servers are synchronized two-way in the background.

### Core Capabilities
1. **Instant headless CLI** — `c -t`, `c -w`, `c -<calendar>` print and exit in a few
   milliseconds; natural-language and flag-based event creation; list, search, copy,
   delete, calendars, sync, login, logout.
2. **Interactive TUI** — Day (3 columns), Week, Month and Year views sharing one date
   cursor; Vim keys; in-place move/resize; yank & paste; add/edit/duplicate forms.
3. **Offline-first storage** — `$XDG_DATA_HOME/rescal/calendars/<calendar-id>/*.ics`;
   every local operation works without network.
4. **Two-way sync** — Google Calendar (OAuth loopback + PKCE) and CalDAV (RFC 4791 with
   RFC 6764 discovery) behind one provider-agnostic engine.

```text
                          ┌──────────────────────────────┐
                          │ main.rs → cli::run(args)      │
                          └──────────────┬───────────────┘
                 ┌───────────────────────┴───────────────────────┐
                 ▼                                               ▼
       [Headless CLI — cli/]                            [TUI — tui/]
       -t / -w / -<cal> / add / list / …               4 views, forms, yank
       login / logout / sync                           SyncWorker thread ─┐
                 │                                               │        │
                 └───────────────────────┬───────────────────────┘        │
                                         ▼                                │
                       ┌──────────────────────────────────┐               │
                       │ store/ — local only               │               │
                       │ Store · EventIndex · ics codec    │               │
                       │ recurrence · search               │               │
                       └────────────────┬─────────────────┘               │
                                        │ .ics files                      │
                                        ▼                                 ▼
                       ┌──────────────────────────────────────────────────────┐
                       │ sync/ — engine (reconcile, push_local) + SyncState    │
                       │   ├─ google.rs + oauth.rs  (Calendar API v3)          │
                       │   └─ caldav.rs             (WebDAV/CalDAV)            │
                       │ http.rs (ureq) · secrets.rs (0600 files)              │
                       └──────────────────────────────────────────────────────┘
```

---

## 2. Module Structure

```text
src/
├── main.rs              # Thin entry: Paths::from_env() + cli::run()
├── lib.rs               # Public modules
├── paths.rs             # XDG resolution (Paths), atomic + 0600 file writes
├── config.rs            # config.toml schema, calendar registry, fuzzy lookup, discovery merge
├── error.rs             # CalendarError / ParseError (thiserror)
├── cli/
│   ├── mod.rs           # clap definitions, -<calendar> shortcut, every headless command
│   ├── parser.rs        # Natural-language dates, times, ranges, durations
│   └── stdout.rs        # Plain-text output formats (writer-based, testable)
├── store/
│   ├── mod.rs           # Store: load (parallel per calendar), add/update/delete/modify
│   ├── event.rs         # Event, EventId, CalendarObject (one file), Occurrence
│   ├── ics.rs           # Lossless RFC 5545 codec, TZ conversion, folding
│   ├── index.rs         # EventIndex: per-day buckets + recurring masters
│   ├── recurrence.rs    # RRULE (DAILY/WEEKLY/MONTHLY/YEARLY, COUNT, UNTIL, BYDAY ±n, …)
│   └── query.rs         # Text search
├── sync/
│   ├── mod.rs           # sync_all (discovery + reconcile per calendar), push_calendar
│   ├── engine.rs        # RemoteCalendar trait, reconcile(), push_local()
│   ├── state.rs         # SyncState per calendar, global SyncLock
│   ├── http.rs          # ureq wrapper, URL helpers
│   ├── secrets.rs       # google_credentials.json, caldav_credentials.json (0600)
│   ├── oauth.rs         # Google loopback login, PKCE, token refresh, legacy migration
│   ├── google.rs        # Google Calendar API provider
│   └── caldav.rs        # CalDAV discovery, multistatus parsing, provider, login
└── tui/
    ├── mod.rs           # Terminal lifecycle (ratatui::try_init / restore), event loop
    ├── app.rs           # App state & actions, SyncWorker
    ├── events.rs        # Key/mouse handling
    ├── form.rs          # Add/Edit/Duplicate form with live time/duration sync
    ├── layout.rs        # Timeline geometry, lane packing of overlapping events
    ├── ui.rs            # Header, footer, modals
    └── views/           # day.rs, week.rs (share timeline.rs), month.rs, year.rs
```

**Separation of concerns.** `store` never touches the network; `sync` never touches the
TUI. The CLI and TUI call `sync::push_calendar` after a mutation, and the sync engine
detects what changed from file fingerprints. Providers only translate between
`CalendarObject` and their wire format.

---

## 3. Dependencies

### Direct Rust Dependencies (`Cargo.toml`)
- **`clap`**: CLI parsing (derive).
- **`chrono`**: dates and times. **`chrono-tz`**: resolves `TZID` parameters of events
  created by other clients to the IANA database.
- **`ratatui` & `crossterm`**: TUI rendering and terminal input.
- **`serde`, `serde_json`, `toml`**: config, credentials, sync state, Google API payloads.
- **`ureq`** (features `rustls`, `gzip`, `platform-verifier`): blocking HTTP client, no
  async runtime. Replaced the `curl` subprocess, which exposed bearer tokens in process
  arguments. TLS uses the operating-system trust store so private-CA homelab servers work.
- **`roxmltree`**: small read-only XML parser for WebDAV `207 Multi-Status` responses.
- **`rpassword`**: hidden password / client-secret prompts.
- **`sha2`, `base64`**: PKCE challenge (RFC 7636), content fingerprints, HTTP Basic auth.
- **`uuid`**: UIDs for new events and randomness for OAuth `state` / PKCE verifier.
- **`webbrowser`**: opens the Google consent URL (honours `$BROWSER`).
- **`anyhow`, `thiserror`**: error handling.

No system executables are required at runtime.

### Filesystem (XDG)
| Path | Content |
| --- | --- |
| `$XDG_CONFIG_HOME/rescal/config.toml` | Settings, calendar list, Google client ID, CalDAV URLs/usernames |
| `$XDG_DATA_HOME/rescal/calendars/<id>/*.ics` | Events (one calendar object per file) |
| `$XDG_DATA_HOME/rescal/google_credentials.json` | Client secret, refresh/access token (`0600`) |
| `$XDG_DATA_HOME/rescal/caldav_credentials.json` | Password per CalDAV account (`0600`) |
| `$XDG_STATE_HOME/rescal/sync/<id>.json` | Sync state: remote ID, ETag, fingerprint per object |
| `$XDG_STATE_HOME/rescal/sync.lock` | Exclusive lock held during a sync |

---

## 4. Key Data Flows

### Flow 1: Fast Headless Read (`c -t`, `c -w`, `c -work`)
```text
cli::run
  └─► Config::load            (creates defaults on first run)
  └─► check_calendar_shortcut (-work → ShowToday("work"))
  └─► Store::load             (one scoped thread per calendar directory: read + parse)
  └─► EventIndex::occurrences_on(date)   (day buckets + recurring masters)
  └─► stdout::print_day / print_week
```

### Flow 2: Quick Event Creation (`c Team meeting tomorrow at 10am`)
```text
parser::parse_natural_event → Config::resolve_calendar → Store::add (writes <uid>.ics)
  └─► sync::push_calendar(cal)   (remote calendars only; uploads local changes, no listing)
        ├─ ok      → "[✓ Synced to CalDAV]"
        └─ offline → "[offline: will sync later]" (the change is picked up by the next sync)
```

### Flow 3: TUI Loop
```text
tui::run → App::new(store) → optional background sync (sync_on_startup)
loop every 100ms: draw(ui::render) → events::handle_input → app.poll_sync()
Mutations (form save, Shift+J, Ctrl+j, paste, delete) → Store → SyncWorker.submit(Push(cal))
'r' → SyncWorker.submit(All) → on completion: Store::reload, keep selection, status line
```
The SyncWorker thread is spawned on first use and communicates over `std::sync::mpsc`.

### Flow 4: Two-Way Reconciliation (`engine::reconcile`)
For every remote calendar, under the global `SyncLock`:
```text
local   = all calendar objects in the directory (fresh from disk)
state   = SyncState: uid → { remote_id, etag, hash }
listing = provider.list()            (Google: window −180d…+365d with content;
                                      CalDAV: complete, ETags only)
fetch   = provider.fetch(changed ids) (CalDAV calendar-multiget)

A. objects with history: compare fingerprint vs. hash (local changed?) and ETag vs. etag
   (remote changed?) → push / pull / delete either side / conflict = newest LAST-MODIFIED
B. new remote items → pull (or adopt an identical local file left by an older version)
C. new local objects → create remotely (Google: only rescal-created UUID UIDs)
```
Pulls never overwrite a file that changed on disk during the sync. Read-only calendars
never write remotely; local changes there are reverted on pull. Per-event errors are
reported and the sync continues; authentication and network errors abort that calendar.

### Flow 5: Google Login (`c login google`)
OAuth 2.0 loopback flow (RFC 8252) with PKCE (RFC 7636): listener on `127.0.0.1:0`,
exactly one connection, 120 s timeout, `state` validated before the token exchange, URL
printed and opened in the browser. The client ID goes to `config.toml`; client secret and
tokens to `google_credentials.json` (`0600`). Legacy `google_tokens.json` is migrated once.
Access tokens are refreshed silently; a revoked refresh token surfaces as
`CalendarError::AuthExpired` ("run `rescal login google` again").

**Per-user OAuth client**: each user creates a Google Cloud **Desktop app** client; no
secret is bundled. Leaving the consent screen in *Testing* expires refresh tokens after
7 days — set it to *In production* (no verification needed for personal use). See
[docs/SYNC_PROVIDERS.md](docs/SYNC_PROVIDERS.md).

### Flow 6: CalDAV Login (`c login caldav <URL> -u <user>`)
```text
normalize URL (https:// default) → username (flag/prompt) → password
  (--password-stdin | $RESCAL_CALDAV_PASSWORD | hidden prompt)
discover(): PROPFIND URL → else /.well-known/caldav (redirects followed, Authorization
  only sent to the original origin) → current-user-principal → calendar-home-set →
  PROPFIND Depth 1 → calendars that support VEVENT (+ displayname, color, privileges)
on success only: password → caldav_credentials.json (0600); account + calendars →
  config.toml; initial sync
```

### Flow 7: Logout (`c logout [google|caldav [ACCOUNT]] [--remove] [--yes]`)
Deletes the selected credentials (all by default). `--remove` first asks, then deletes
every local `.ics` file **and** the sync state directory, so the next sync re-downloads
instead of interpreting the missing files as deletions. Nothing is deleted remotely.

---

## 5. Core Invariants & State Rules

1. **Unified date cursor**: `App.selected_date` is the only date state; view switches never
   change it.
2. **Local storage authority**: the `.ics` files are the source of truth; the index is
   rebuilt from them, sync state only records what was last agreed with each server.
3. **Stable identity**: an event's local UID never changes; remote IDs live in sync state.
4. **Non-blocking network**: network I/O only runs in headless commands or on the TUI's
   SyncWorker thread.
5. **Lossless editing**: unknown ICS properties/components survive edits.
6. **Clean terminal restoration**: `ratatui::try_init` installs a panic hook; normal exit
   and errors call `ratatui::restore`.
7. **Silent token refresh**: only an explicit `rescal login` opens a browser.

---

## 6. Planned Work & Backlog

Active and queued work lives in [TASKS.md](TASKS.md).

---

## 7. Related Specifications

- Screen layouts: [docs/UI_SPECIFICATION.md](docs/UI_SPECIFICATION.md)
- Keybindings: [docs/KEYBINDINGS.md](docs/KEYBINDINGS.md)
- CLI reference: [docs/CLI_REFERENCE.md](docs/CLI_REFERENCE.md)
- Storage: [docs/STORAGE_SPEC.md](docs/STORAGE_SPEC.md)
- Providers and account setup: [docs/SYNC_PROVIDERS.md](docs/SYNC_PROVIDERS.md)
- Decisions: [docs/adr/](docs/adr/) (latest: ADR 0006)

# rescal — System Architecture & Module Specification

## 1. System Overview & Core Behaviour

`rescal` is an ultra-fast, offline-first, keyboard-driven terminal calendar (CLI + TUI) written in Rust, designed for Linux power users who work in tmux, Neovim, and the shell.

### Core Capabilities:
1. **Instantaneous CLI Execution**:
   - Shell aliases: `c`, `cal`, `rescal`.
   - Fast read commands (`c -t`, `c --today`, `c -w`, `c --week`, `c -work`) dump schedule data to `stdout` and exit immediately with sub-10ms startup.
   - Fast event creation via natural language expressions or concise flags (quotes optional):
     ```bash
     c Dinner with friends tomorrow at 8pm
     c add Architecture Review -d 2026-09-08 -t 14:00 --dur 1h
     ```
2. **Interactive TUI Mode (`c`, `rescal`)**:
   - Four distinct views sharing a single canonical date cursor:
     - **WEEK View (Default)**: Full-width 7-column layout (Mon–Sun) with a shared vertical hourly timeline, today highlighted, and rectangular event cards.
     - **DAY View (3-Column Vertical)**: Displays 3 consecutive days side-by-side (Yesterday | Selected Day [Active] | Tomorrow) with full-height vertical timelines.
     - **MONTH View**: Compact month grid with activity density indicators (dots/badges) and an interactive selected-day event preview panel.
     - **YEAR View**: 3x4 mini-month matrix with yearly activity density and active date highlighting.
   - **Vim Modal Ergonomics**: Navigation with `h`/`j`/`k`/`l`, `w`/`b`, `g`/`G`, `t` (today), `/` (search), `a` (add), `e` (edit), `d`/`c` (duplicate), `x` (delete), `r`/`s` (sync), and `q` (quit).
   - **Yank & Paste Mode (`y` / `p`)**: Pressing `y` on an active event enters Yank Mode, allowing free hourly timeline movement with `j`/`k` across the entire view and `h`/`l` across days with an interactive ghost preview, and `p` to paste the duplicate event at the target day and hour.
   - **Fast In-Place Duration Resizing**: Across all views where an event is selected, pressing `Ctrl+j` (extend downwards) or `Ctrl+k` (shrink upwards) increases or decreases event duration by 15 minutes (modifies `DTEND`, minimum duration 15m, immediately persists to local `.ics`).
   - **Fast In-Place Event Shifting**: Pressing `Shift+J` (`J`) or `Shift+K` (`K`) moves the event earlier or later by 15 minutes; `Shift+H` (`H`) or `Shift+L` (`L`) shifts the event to the previous or next day, updating `DTSTART` and `DTEND` on disk and in the UI in real time.
3. **Offline-First Local Storage**:
   - Single source of truth: local standard RFC 5545 `.ics` files stored under `$XDG_DATA_HOME/rescal/calendars/<calendar-id>/`.
   - 100% functional without an active network connection.
4. **Remote Calendar Synchronization**:
   - Two-way background synchronization with Google Calendar and CalDAV (Radicale).
   - Non-blocking execution decoupled from UI and CLI rendering paths.

```text
                          ┌───────────────────────────┐
                          │   CLI Entry (src/main.rs) │
                          └─────────────┬─────────────┘
                                        │
                 ┌──────────────────────┴──────────────────────┐
                 ▼                                             ▼
       [Headless CLI Path]                           [Interactive TUI Path]
       - Fast schedule (-t, -w)                      - Ratatui terminal UI
       - Natural language add                        - 4 views (Day, Week, Month, Year)
       - Subcommands (add, list, copy, etc.)         - In-place resizing & shifting
       - Sync / Reload                               - Yank / Paste timeline mode
                 │                                             │
                 └──────────────────────┬──────────────────────┘
                                        ▼
                         ┌─────────────────────────────┐
                         │   Store Engine (src/store/) │
                         │   - In-memory EventIndex    │
                         │   - RFC 5545 .ics parser    │
                         │   - Recurrence & Query      │
                         └──────────────┬──────────────┘
                                        │
                 ┌──────────────────────┴──────────────────────┐
                 ▼                                             ▼
       [Local Storage (Disk)]                        [Remote Sync (src/sync/)]
       $XDG_DATA_HOME/rescal/calendars/              - Google Calendar API / CalDAV (Radicale)
       └── <calendar_id>/*.ics                       - Two-way conflict resolution
```

---

## 2. Module Structure

The codebase is organized under `src/` as follows:

```text
src/
├── lib.rs              # Library entry point exposing public modules
├── main.rs             # Application entry point, CLI arg parsing & command dispatch
├── config.rs           # XDG-compliant config file management (~/.config/rescal/config.toml)
├── error.rs            # Domain-specific error types (CalendarError) via thiserror
├── cli/
│   ├── mod.rs          # CLI command runner (CliRunner), calendar shortcut resolver (-work)
│   ├── parser.rs       # Natural language & lenient date/time parser (regex & token scanning)
│   └── stdout.rs       # Low-overhead terminal output formatter (plain text / ANSI tables)
├── store/
│   ├── mod.rs          # Store facade: coordinates cache, parallel load, index, I/O, and sync hooks
│   ├── cache.rs        # Self-validating binary EventIndex cache ($XDG_CACHE_HOME/rescal/)
│   ├── ics.rs          # RFC 5545 iCalendar parser/serializer, Event model, VALARM-safe merge
│   ├── index.rs        # Secondary-indexed EventIndex (by_date BTreeMap, recurring, long_spanning)
│   ├── query.rs        # Builder for filtering events by date range, calendar, and text query
│   └── recurrence.rs   # RRULE recurring event expansion (daily, weekly, monthly, yearly + range)
├── sync/
│   ├── mod.rs          # SyncEngine orchestrator: iterates calendars and delegates to providers
│   ├── google.rs       # Google Calendar OAuth2 flow, curl-based API client, two-way sync
│   └── caldav.rs       # CalDAV/Radicale WebDAV client, XML parser, credential/state store, two-way sync
└── tui/
    ├── mod.rs          # TUI lifecycle: terminal setup, alternate screen, event loop runner
    ├── app.rs          # App state: selected_date, active view, selection, modals, sync worker
    ├── events.rs       # Crossterm key event handling, Vim modal bindings, modal text inputs
    ├── layout.rs       # Hourly timeline layout calculator, row sizing, dynamic time slots
    ├── ui.rs           # Root UI renderer: tab bar, active view body, footer, modal overlays
    └── views/
        ├── mod.rs      # View module re-exports
        ├── day.rs      # 3-Column vertical timeline (Yesterday | Active Day | Tomorrow)
        ├── week.rs     # 7-Column timeline (Mon–Sun) with shared hourly axis
        ├── month.rs    # Month calendar grid with activity dots & selected day preview
        └── year.rs     # 12-month overview matrix with density indicators
```

---

## 3. Dependencies

### Direct Rust Dependencies (`Cargo.toml`)
- **`clap` (v4.6)**: CLI argument and subcommand parsing with derive macros.
- **`chrono` (v0.4)**: Date, time, timezone calculations, and RFC 3339 serialization.
- **`ratatui` (v0.30) & `crossterm` (v0.29)**: Terminal UI rendering, event polling, raw terminal mode.
- **`serde` (v1.0) & `serde_json` (v1.0)**: JSON serialization for Google API payloads and token storage.
- **`toml` (v1.1)**: TOML configuration parsing and serialization for `config.toml`.
- **`uuid` (v1.26)**: RFC 4122 v4 unique identifier generation for local events.
- **`anyhow` (v1.0)**: High-level error wrapping and context propagation.
- **`thiserror` (v2.0)**: Strongly-typed internal library error enumerations.
- **`dirs` (v7.0)**: Cross-platform user directory resolution (fallback for XDG).

### External Runtime Dependencies
- **`curl` CLI**: Utilized as a child process in `src/sync/google.rs` and `src/sync/caldav.rs` for HTTPS OAuth/WebDAV requests, calendar listings, event creation, updates, and deletions.
- **Filesystem (XDG Spec)**:
  - Configuration: `$XDG_CONFIG_HOME/rescal/config.toml` (default: `~/.config/rescal/config.toml`)
  - Calendars data: `$XDG_DATA_HOME/rescal/calendars/<calendar_id>/*.ics`
  - Tokens: `$XDG_DATA_HOME/rescal/google_tokens.json`
  - CalDAV credentials: `$XDG_DATA_HOME/rescal/caldav_credentials.json` (`0600`)
  - CalDAV resource state: `$XDG_STATE_HOME/rescal/caldav_state.json`
  - Offline state: `$XDG_STATE_HOME/rescal/pending_deletions.json`

---

## 4. Key Data Flows

### Flow 1: Fast Headless Read (`rescal -t`, `rescal -w`, `rescal -work`)
```text
CLI invocation
  └─► Config::load()
  └─► check_calendar_shortcut() [e.g. intercepts -work]
  └─► Store::load() -> hits binary index cache (or parallel *.ics scan on miss)
  └─► CliRunner::show_today() / show_week()
  └─► StdoutPrinter formats output to stdout
  └─► Process exits (< 10ms)
```

### Flow 2: Quick Event Creation (`rescal "Team meeting tomorrow at 10am"`)
```text
CLI invocation
  └─► parser::parse_natural_event()
        ├─ Resolves relative date ("tomorrow", "next mon", "last sat")
        ├─ Resolves flexible time ("10am", "17", "1730", "2030-0120")
        └─ Extracts clean summary
  └─► Store::add_event()
        ├─ Generates UUID v4 UID
        ├─ If remote calendar (Google/CalDAV): creates the remote event
        ├─ Writes RFC 5545 .ics file with LAST-MODIFIED to disk
        └─ Inserts into EventIndex
  └─► Stdout confirmation message
```

### Flow 3: Interactive TUI Loop
```text
rescal (no args)
  └─► Store::load()
  └─► App::new(store) -> sets selected_date = today, ViewMode = Week
  └─► TuiApp::run()
        ├─ crossterm::terminal::enable_raw_mode() + EnterAlternateScreen
        └─ Event Loop (event-driven redraw; 100ms poll while syncing, 250ms idle):
              ├─ terminal.draw(render_ui)
              │    ├─ Tab bar (Header)
              │    ├─ Active View (Day / Week / Month / Year)
              │    ├─ Modals (Add, Edit, Duplicate, Yank Ghost, Help, Search)
              │    └─ Footer (Keybinding hints, sync status spinner)
              ├─ App::check_sync_status() (polls background sync channel)
              └─ events::handle_event()
```

### Flow 4: In-Place TUI Mutations (Shift, Resize, Yank & Paste)
- **Duration Resize (`Ctrl+j` / `Ctrl+k`)**:
  `App::resize_selected_duration()` ➔ `Store::resize_event_duration()` ➔ modifies `event.end` by ±15m ➔ updates `LAST-MODIFIED` ➔ rewrites `.ics` file ➔ spawns async background thread to PATCH remote provider if applicable.
- **Event Shifting (`Shift+J` / `Shift+K` / `Shift+H` / `Shift+L`)**:
  `App::shift_selected_time()` / `shift_selected_days()` ➔ modifies both `DTSTART` and `DTEND` by ±15m or ±1 day ➔ updates `LAST-MODIFIED` ➔ writes `.ics` file ➔ background sync.
- **Yank & Paste (`y` / `p`)**:
  `y` enters `YankMode` with cloned event snapshot ➔ `j`/`k` moves candidate ghost slot hourly across timeline ➔ `h`/`l` across days ➔ `p` assigns new UUID, adjusts `start`/`end`, calls `Store::add_event()`, and exits `YankMode`.

### Flow 5: Two-Way Remote Synchronization (`rescal reload`, `r` / `s` key)
```text
rescal reload / TUI trigger_sync()
  └─► Background thread executes SyncEngine::sync_all()
        ├─ Process pending offline deletions from pending_deletions.json
        ├─ Fetch remote events (Google Calendar API or ETag-first CalDAV REPORT + multiget)
        ├─ Intelligent Diffing:
        │    ├─ If content is identical: align LAST-MODIFIED locally without network call
        │    ├─ If remote is cancelled: delete local .ics file
        │    ├─ If remote_updated > local_mod + 2s: pull and overwrite local .ics
        │    └─ If local_mod > remote_updated + 2s: PATCH (Google) or PUT (CalDAV)
        └─ Push locally created events (UUID format) with create_remote_event()
  └─► Sends completion signal to TUI via mpsc channel
  └─► TUI reloads Store from disk and refreshes the display
```

---

## 5. Core Invariants & State Rules

1. **Unified Date Cursor**:
   - `App.selected_date: NaiveDate` is the single canonical source of truth for the active date.
   - Switching between Day (`1`), Week (`2`), Month (`3`), and Year (`4`) views **never** resets or recalculates the selected date.
2. **Local Storage Authority**:
   - Standard RFC 5545 `.ics` files stored in `$XDG_DATA_HOME/rescal/calendars/<cal_id>/` are the primary persistent store.
   - The application functions with 100% feature completeness completely offline.
3. **Non-Blocking UI & Sync Decoupling**:
   - Network operations (Google Calendar API or CalDAV) never occur on the TUI rendering thread. Background sync uses Rust worker threads communicating via `std::sync::mpsc`.
4. **Clean Terminal Restorations**:
   - Any panic or exit cleanly runs `disable_raw_mode()`, `LeaveAlternateScreen`, and `show_cursor()`.

---

## 6. Identified Areas for Future Refactoring

For future modular improvements and agentic workflows:
- **Networking Abstraction**: `sync/google.rs` and `sync/caldav.rs` currently rely on invoking the system `curl` binary via `std::process::Command`. Abstracting this into a native async HTTP client (`reqwest` or `ureq`) will improve portability, connection reuse, and unit testability.
- **Decouple Store from Remote Sync**: Currently, `Store::add_event` and `Store::update_event` have direct branching for Google Calendar and CalDAV. Moving this into an event bus or hook interface would keep `Store` purely focused on local storage.
- **Parser Architecture**: `cli/parser.rs` is a single large parser file (~800 lines). Breaking it into distinct submodules (dates, times, time-ranges, tokens) will make grammar extensions cleaner.

---

## 7. Related Specifications

- For exhaustive ASCII mockups and screen layouts: [docs/UI_SPECIFICATION.md](docs/UI_SPECIFICATION.md)
- For the complete modal keybinding reference: [docs/KEYBINDINGS.md](docs/KEYBINDINGS.md)
- For CLI command and flag reference: [docs/CLI_REFERENCE.md](docs/CLI_REFERENCE.md)
- For storage and synchronization details: [docs/STORAGE_SPEC.md](docs/STORAGE_SPEC.md) and [docs/SYNC_PROVIDERS.md](docs/SYNC_PROVIDERS.md)

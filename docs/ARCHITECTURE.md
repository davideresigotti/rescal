# Architecture & Design Specification

## Overview

`calres` is designed as a dual-execution system:
1. **Headless CLI Path**: Optimized for sub-10ms startup, immediate parsing, disk read of local `.ics` files, clean stdout table/list generation, and process termination without initializing terminal raw mode or crossterm alternate screen buffers.
2. **Interactive TUI Path**: A keyboard-centric terminal UI built with `ratatui` and `crossterm`. Maintains a unified global date cursor across all four views (Day, Week, Month, Year), handles live in-place event time shifting and duration resizing, and renders responsive layouts.

```text
               ┌──────────────────────────────┐
               │         CLI Dispatch         │
               │        (src/main.rs)         │
               └───────┬──────────────┬───────┘
                       │              │
      Flags (-t, -w,   │              │ No args or interactive
      add, natural NL) │              │
                       ▼              ▼
             ┌────────────────┐  ┌─────────────────────────┐
             │ Headless CLI   │  │ Terminal UI (Ratatui)   │
             │ (src/cli/)     │  │ (src/tui/)              │
             └────────┬───────┘  └────────────┬────────────┘
                      │                       │
                      └───────────┬───────────┘
                                  ▼
                     ┌─────────────────────────┐
                     │ Local Storage & Query   │
                     │ (src/store/)            │
                     │  - RFC 5545 ICS Engine  │
                     │  - In-Memory Index      │
                     └────────────┬────────────┘
                                  │ (async / background)
                                  ▼
                     ┌─────────────────────────┐
                     │ Remote Sync Engines     │
                     │ (src/sync/)             │
                     │  - CalDAV / Nextcloud   │
                     │  - Google Calendar      │
                     └─────────────────────────┘
```

---

## Component Boundaries

### 1. `src/cli/`
- **Responsibility**: Instantaneous command-line execution.
- **Components**:
  - `parser.rs`: Natural language string parser for expressions like `"Dinner tomorrow at 8pm"`, `"Friday 14:00 45m"`, and flag validation.
  - `stdout.rs`: Zero-alloc or low-alloc terminal formatting for standard output (ANSI colored or raw depending on TTY presence).

### 2. `src/tui/`
- **Responsibility**: Interactive modal terminal calendar.
- **Components**:
  - `app.rs`: Manages `AppState`, tracking active `ViewMode` (Week, Day, Month, Year), canonical `selected_date: NaiveDate`, active event selection (`selected_event_uid: Option<String>`), and modal dialogues (Add, Edit, Help, Search, Confirmation).
  - `layout.rs`: Computes overlap clusters and fixed timeline scaling so the time axis utilizes all available window height without dead space.
  - `events.rs`: Crossterm input listener handling Vim modal navigation (`j`/`k` moving between events on the selected day).
  - `ui.rs`: Main ratatui layout containing header tab navigation, view area, and keybinding footer.
  - `views/`:
    - `week.rs`: Default 7-column layout (Mon-Sun) with shared fixed hourly timeline using full available window height.
    - `day.rs`: 3-Column vertical timeline (Yesterday | Today/Selected [Focused] | Tomorrow) with full-height fixed timelines.
    - `month.rs`: Clean month grid with subtle activity dots and selected-day side preview list.
    - `year.rs`: 12 mini-month matrix with density indicators.

### 3. `src/store/`
- **Responsibility**: Offline-first `.ics` storage engine.
- **Components**:
  - `ics.rs`: High-performance RFC 5545 parser and serializer. Reads and writes `VEVENT` components directly to `.ics` files.
  - `index.rs`: Date-indexed event storage structure enabling instant lookups by single day or date range.
  - `query.rs`: Date-range filtering, calendar filtering, and full-text search across summary, description, and location.

### 4. `src/sync/`
- **Responsibility**: Two-way remote synchronization.
- **Components**:
  - `caldav.rs`: WebDAV/CalDAV synchronization client utilizing HTTP basic/token auth.
  - `google.rs`: Google Calendar API adapter.
- **Decoupling**: Sync operations execute in the background or via explicit CLI commands (`calres sync`) or TUI shortcut (`s`/`r`), ensuring that UI rendering and CLI queries never block on network operations.

### 5. `src/config.rs`
- **Responsibility**: Strict XDG Base Directory specification compliance and configuration loading.
- **Locations**:
  - Config: `$XDG_CONFIG_HOME/calres/config.toml` (or `~/.config/calres/config.toml`)
  - Calendars: `$XDG_DATA_HOME/calres/calendars/` (or `~/.local/share/calres/calendars/`)
  - Cache: `$XDG_CACHE_HOME/calres/` (or `~/.cache/calres/`)
  - State/Logs: `$XDG_STATE_HOME/calres/` (or `~/.local/state/calres/`)

---

## State Machine & Date Invariant

A central invariant of `calres` is **Unified Date Cursor Consistency**:
- `AppState` owns `selected_date: NaiveDate`.
- When switching between views (`1` Day, `2` Week, `3` Month, `4` Year), `selected_date` is never lost or reset.
- Moving between days with `h`/`l` or `w`/`b` updates `selected_date` directly in `AppState`.
- Duration resizing (`Ctrl+j` / `Ctrl+k`) modifies the event's `DTEND` by 15 minutes, enforces a 15-minute minimum duration, and persists immediately to the corresponding `.ics` file.
- Event shifting (`Shift+J` / `Shift+K` or `Shift+H` / `Shift+L`) slides the event by 15 minutes or 1 day, modifying both `DTSTART` and `DTEND` and writing to disk.

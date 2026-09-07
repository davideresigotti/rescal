# AGENTS.md — calres

Agent instructions for this repository. Read fully before proposing or making changes.
If something is ambiguous or conflicts with user requirements, ask the user instead of guessing.

---

## 1. What This Project Is

`calres` is an ultra-fast, keyboard-driven terminal calendar (CLI + TUI) written in **Rust**, designed for Linux power users who live in tmux, Neovim, and the shell.

### Core Behaviour:
1. **Instantaneous CLI Execution**:
   - Shell aliases: `c`, `cal`, `calres`.
   - Fast read commands (`c -t`, `c --today`, `c -w`, `c --week`) dump today's or this week's schedule cleanly to stdout and exit immediately with sub-10ms startup.
   - Fast event creation via natural language or concise flags:
     ```bash
     c "Dinner with friends tomorrow at 8pm"
     c add -d 2026-09-08 -t 14:00 -dur 1h "Architecture Review"
     ```
2. **Interactive TUI Mode**:
   - Invoked simply with `c` (or `cal`, `calres`).
   - Four distinct views:
     - **WEEK View** (Default & primary view): Full horizontal width, fixed 7-column layout (Monday to Sunday) with a shared vertical hourly timeline, today highlighted, and events rendered as distinct rectangular boxes with the start/end time displayed smaller on top of the title.
     - **DAY View (3-Column Vertical)**: Displays 3 consecutive days side-by-side (Yesterday | Today/Selected [Focused] | Tomorrow) where each day has its own full vertical hourly timeline and matching rectangular event boxes (time on top of title).
     - **MONTH View**: Clean, compact full-month grid displaying all days with subtle activity indicators (dots/badges) rather than cramped event text, paired with a selected-day event list preview panel.
     - **YEAR View**: 3x4 mini-month matrix showing yearly activity density and active date highlight.
   - Strict **Vim ergonomics**: modal navigation (`hjkl`, `w`/`b`, `g`/`G`, `t`, `/`, `a`, `y`/`p`, `d`, `x`, `e`, `q`). In timeline views (Week and Day), `j`/`k` moves focus sequentially between events in the currently selected day. Pressing `y` on an active event enters **Yank Mode**, allowing free hourly movement with `j`/`k` up and down the timeline across the entire view, `h`/`l` across days, with a live interactive ghost preview, and `p` to paste the event at the target day and hour. Pressing `d` (or `c`) opens the Duplicate modal, and `x` (or `Delete`) prompts event deletion.
   - **Fast In-Place Duration Resizing**: Across all views where an event is selected, pressing `Ctrl+j` (extend downwards) or `Ctrl+k` (shrink upwards) increases or decreases the event duration by **15 minutes** (modifies `DTEND`, persists to local `.ics`, minimum duration 15m).
   - **Fast In-Place Event Shifting (Move Time)**: When an event is selected, pressing `Shift+J` (`J`) or `Shift+K` (`K`) moves the entire event earlier or later by **15 minutes**. The user sees the visual rectangle containing the event name slide up or down the timeline in real time, automatically recalculating and updating both `DTSTART` and `DTEND` in its `.ics` file. (Pressing `Shift+H` / `Shift+L` shifts the event to the previous / next day at the same time).
   - **Unified Date Cursor & Seamless View Transitions**: The active selected date (and focused event) is globally preserved across all view changes. Navigating to a specific date in Month View and switching to Week (`2`) or Day (`1`) immediately focuses that exact same day without resetting the cursor.
3. **Offline-First Local Storage**:
   - Single source of truth is a local directory of standard `.ics` (iCalendar) files stored under `$XDG_DATA_HOME/calres/calendars/<calendar-id>/`.
   - Zero network dependency for daily CLI/TUI reading, creation, editing, and deletion.
4. **Calendar Synchronization**:
   - Two-way background sync with remote providers: **CalDAV** (Nextcloud, Fastmail, generic CalDAV) and **Google Calendar**.
   - Sync is non-blocking and decoupled from the TUI/CLI rendering paths.

---

## 2. Hard Architectural Rules

1. **Rust (Latest Stable)**:
   - Single static binary.
   - Minimal dependency bloat.
   - No interpreted-language wrappers.
2. **Zero Unwrapped Panics**:
   - Use `anyhow` for top-level application error context and `thiserror` for structured domain errors (storage, parsing, sync).
   - Never call `.unwrap()` or `.expect()` on user input, disk operations, or network payloads.
3. **Dual Execution Paths (Headless vs. TUI)**:
   - **Headless CLI Path**: Commands like `c -t` or `c "event..."` must **never** enter raw terminal mode or initialize `crossterm` alternative screens. Keep startup latency under 10ms.
   - **TUI Path**: Built with `ratatui` + `crossterm`. Only compute layouts on resize or state change; do not clone large event lists per render frame.
4. **Strict XDG Base Directory Compliance**:
   - Configuration: `$XDG_CONFIG_HOME/calres/config.toml` (default `~/.config/calres/config.toml`).
   - Data & Calendars: `$XDG_DATA_HOME/calres/calendars/` (default `~/.local/share/calres/calendars/`).
   - Cache: `$XDG_CACHE_HOME/calres/` (default `~/.cache/calres/`).
   - State & Logs: `$XDG_STATE_HOME/calres/` (default `~/.local/state/calres/`).
   - **Never** write unmanaged files or dotfiles directly into `$HOME`.
5. **Secret Protection**:
   - Passwords and OAuth tokens must **never** be stored in plain text in `config.toml`.
   - Store credentials in the system secret service via `keyring-rs`, `secret-service`, or user-configured command hooks (e.g., `pass`, `gopass`, `rbw`).
6. **Global State Consistency Across Views**:
   - The application state must hold a single canonical `selected_date` (and active event ID).
   - Views do not own disconnected date state. Switching between Day, Week, Month, and Year must always maintain the same selected day.

---

## 3. Dedicated Documentation Contract (`docs/`)

`calres` maintains an exhaustive, living documentation suite inside the repository.

### Documentation Structure:
```text
docs/
├── ARCHITECTURE.md          # Component boundaries, data flow, thread model, state machine
├── UI_SPECIFICATION.md      # Exhaustive ASCII mockups for Day, Week, Month, Year & layouts
├── CLI_REFERENCE.md         # Detailed flag manual, natural language parser syntax, examples
├── KEYBINDINGS.md           # Full modal keybinding cheatsheet (Normal, Insert, Visual)
├── SYNC_PROVIDERS.md        # CalDAV (Nextcloud/Fastmail) & Google OAuth setup + token security
├── STORAGE_SPEC.md          # Local .ics layout, UID generation, conflict resolution
└── adr/                     # Architecture Decision Records (ADRs)
    ├── 0001-rust-and-ratatui.md
    ├── 0002-ics-file-backed-storage.md
    └── 0003-keyring-credential-management.md
```

### Agent Rules for Documentation:
- **Atomic Documentation**: Every new feature, CLI flag, or view modification must include corresponding updates to `docs/` and `README.md` within the same change.
- **Architectural Changes**: Any pivot in storage formats, synchronization protocol, or core UI paradigm requires an ADR in `docs/adr/`.
- **Accuracy**: Code and CLI examples in documentation must be verified and syntactically correct.

---

## 4. TUI Visual Design & ASCII Mockups

### WEEK View (Default View)
Displays Monday through Sunday across 7 columns with a shared vertical hourly timeline; events are rendered as distinct rectangular boxes with the start/end time displayed smaller on top of the title:
```text
┌ calres ── Week View ─────────────────────────────────────────────── [WEEK 36] [2026-09] ───┐
│ [1] Day (3-Col)   *[2] Week*   [3] Month   [4] Year                      < h   Today   l > │
├─────┬───────────┬───────────┬───────────┬───────────┬───────────┬───────────┬──────────────┤
│TIME │ Mon 01    │ Tue 02    │ Wed 03    │ Thu 04    │ Fri 05    │ Sat 06    │ Sun 07 (TOD) │
├─────┼───────────┼───────────┼───────────┼───────────┼───────────┼───────────┼──────────────┤
│08:00│┌─────────┐│           │┌─────────┐│           │           │           │              │
│     ││ 08:00   ││           ││ 08:30   ││           │           │           │              │
│09:00││ Run     ││           ││ Standup ││           │           │           │              │
│     │└─────────┘│           │└─────────┘│           │           │           │              │
│10:00│           │┌─────────┐│           │┌─────────┐│           │           │              │
│     │           ││ 10:00   ││           ││ 10:00   ││           │┌─────────┐│              │
│11:00│           ││ Sync    ││           ││ 1-on-1  ││           ││ 11:00   ││              │
│     │           │└─────────┘│           │└─────────┘│           ││ Gym     ││              │
│12:00│┌─────────┐│┌─────────┐│┌─────────┐│┌─────────┐│┌─────────┐│└─────────┘│              │
│     ││ 12:30   │││ 12:30   │││ 12:30   │││ 12:30   │││ 12:30   ││           │              │
│13:00││ Lunch   │││ Lunch   │││ Lunch   │││ Lunch   │││ Lunch   ││           │╔════════════╗│
│     │└─────────┘│└─────────┘│└─────────┘│└─────────┘│└─────────┘│           │║ 13:00-15:30║│
│14:00│           │┌─────────┐│           │           │┌─────────┐│           │║ Family Lun ║│
│     │           ││ 14:00   ││           │           ││ 15:00   ││           │║ Trattoria  ║│
│15:00│           ││ Plan    ││           │           ││ Retro   ││           │╚════════════╝│
│     │           │└─────────┘│           │           │└─────────┘│           │              │
│16:00│           │           │           │           │           │           │              │
│17:00│           │           │           │           │           │           │              │
│18:00│           │           │┌─────────┐│           │           │           │              │
│     │           │           ││ 18:00   ││           │           │           │              │
│19:00│           │           ││ Tennis  ││           │┌─────────┐│           │              │
│     │           │           │└─────────┘│           ││ 19:30   ││┌─────────┐│              │
│20:00│           │           │           │           ││ Drinks  │││ 20:00   ││              │
│     │           │           │           │           │└─────────┘││ Dinner  ││              │
│     │           │           │           │           │           │└─────────┘│              │
├─────┴───────────┴───────────┴───────────┴───────────┴───────────┴───────────┴──────────────┤
│ [h/l] Day  [j/k] Events  [Shift+J/K] Move Time (15m)  [Ctrl+j/k] Duration (15m)  [a] Add  [q] Quit │
└────────────────────────────────────────────────────────────────────────────────────────────┘
```

### DAY View — 3-Column Vertical Timeline View (Default Day View)
Displays 3 consecutive days side-by-side (`Yesterday | Selected Day [Active] | Tomorrow`), where each day utilizes a full vertical layout with rectangular event boxes matching the Week View style:
```text
┌ calres ── Day View (3-Day Vertical) ───────────────────────── [06 Sep - 08 Sep 2026] ─ [1] ┐
│ [1] Day (3-Col)   *[2] Week*   [3] Month   [4] Year                      < h   Today   l > │
├───────────────────────────┬───────────────────────────┬────────────────────────────────────┤
│ Sat, 06 Sep               │ Sun, 07 Sep [*TODAY*]     │ Mon, 08 Sep                        │
├─────┬─────────────────────┼─────┬─────────────────────┼─────┬──────────────────────────────┤
│08:00│                     │08:00│                     │08:00│┌────────────────────────────┐│
│     │                     │     │                     │     ││ 08:00 - 08:45              ││
│09:00│                     │09:00│                     │     ││ Morning Run                ││
│     │                     │     │                     │09:00│└────────────────────────────┘│
│10:00│                     │10:00│                     │10:00│┌────────────────────────────┐│
│     │                     │     │                     │     ││ 10:00 - 11:00              ││
│11:00│┌───────────────────┐│11:00│                     │     ││ Team Standup               ││
│     ││ 11:00 - 12:30     ││     │                     │11:00│└────────────────────────────┘│
│12:00││ Gym               ││12:00│                     │12:00│                              │
│     │└───────────────────┘│     │                     │     │                              │
│13:00│                     │13:00│╔═══════════════════╗│13:00│┌────────────────────────────┐│
│     │                     │     │║ 13:00 - 15:30      ║│     ││ 13:00 - 14:00              ││
│14:00│                     │14:00│║ Family Lunch       ║│14:00││ Lunch                      ││
│     │                     │     │║ Trattoria Da Mario ║│     │└────────────────────────────┘│
│15:00│                     │15:00│╚═══════════════════╝│15:00│┌────────────────────────────┐│
│     │                     │     │                     │     ││ 14:00 - 15:30              ││
│16:00│                     │16:00│                     │16:00││ Architecture Review       ││
│     │                     │     │                     │     │└────────────────────────────┘│
│17:00│                     │17:00│                     │17:00│                              │
│18:00│                     │18:00│                     │18:00│                              │
│19:00│                     │19:00│                     │19:00│                              │
│20:00│┌───────────────────┐│20:00│┌───────────────────┐│20:00│                              │
│     ││ 20:00 - 22:00     ││     ││ 20:00 - 21:30     ││     │                              │
│     ││ Drinks            ││     ││ Pizza with team   ││     │                              │
│     │└───────────────────┘│     │└───────────────────┘│     │                              │
├─────┴─────────────────────┴─────┴─────────────────────┴─────┴──────────────────────────────┤
│ [h/l] Switch Day  [j/k] Events  [Shift+J/K] Move (15m)  [Ctrl+j/k] Duration (15m)  [q] Quit │
└────────────────────────────────────────────────────────────────────────────────────────────┘
```

### MONTH View (Compact Grid with Selected Day Preview)
Displays all days of the month in a clean, smaller grid without cramming event text; includes an active day cursor and a side preview panel showing the selected day's events:
```text
┌ calres ── Month View ─────────────────────────────────────────────── [September 2026] ─────┐
│ [1] Day (3-Col)   [2] Week   *[3] Month*   [4] Year                      < h   Today   l > │
├───────────────────────────────────────────────────────────────────┬────────────────────────┤
│  Mon       Tue       Wed       Thu       Fri       Sat       Sun      │ Selected Day:          │
├─────────┬─────────┬─────────┬─────────┬─────────┬─────────┬─────────┤ Sun, 07 Sep 2026       │
│         │ 01   •  │ 02   •• │ 03   •  │ 04   •  │ 05   •  │ 06   •• │ [*TODAY*]              │
│         │         │         │         │         │         │         ├────────────────────────┤
│ 07 [•]  │ 08   •  │ 09   •• │ 10      │ 11   •  │ 12      │ 13      │ Events (2):            │
│[*ACTIVE*│         │         │         │         │         │         │ ┌────────────────────┐ │
│ 14   •  │ 15      │ 16   •  │ 17   •• │ 18   •  │ 19      │ 20   •  │ │ 13:00 - 15:30      │ │
│         │         │         │         │         │         │         │ │ Family Lunch       │ │
│ 21   •• │ 22   •  │ 23      │ 24   •  │ 25   •• │ 26      │ 27      │ └────────────────────┘ │
│         │         │         │         │         │         │         │ ┌────────────────────┐ │
│ 28   •  │ 29   •• │ 30      │         │         │         │         │ │ 20:00 - 21:30      │ │
│         │         │         │         │         │         │         │ │ Pizza with team    │ │
│         │         │         │         │         │         │         │ └────────────────────┘ │
├─────────┴─────────┴─────────┴─────────┴─────────┴─────────┴─────────┴────────────────────────┤
│ [h/j/k/l] Move Date  [w/b] Prev/Next Month  [Enter] Open Week  [a] Add Event  [q] Quit       │
└──────────────────────────────────────────────────────────────────────────────────────────────┘
```

### YEAR View (Compact 12-Month Matrix)
Overview of the full year showing 12 mini-months with day density badges and active date indicator:
```text
┌ calres ── Year View ──────────────────────────────────────────────────────────── [2026] ───┐
│ [1] Day (3-Col)   [2] Week   [3] Month   *[4] Year*                      < h   Today   l > │
├──────────────────────────┬──────────────────────────┬──────────────────────────────────────┤
│ January                  │ February                 │ March                                │
│ Mo Tu We Th Fr Sa Su     │ Mo Tu We Th Fr Sa Su     │ Mo Tu We Th Fr Sa Su                 │
│        1  2  3  4        │                    1     │                    1                 │
│  5  6  7  8  9 10 11     │  2  3  4  5  6  7  8     │  2  3  4  5  6  7  8                 │
│ 12 13 14 15 16 17 18     │  9 10 11 12 13 14 15     │  9 10 11 12 13 14 15                 │
│ 19 20 21 22 23 24 25     │ 16 17 18 19 20 21 22     │ 16 17 18 19 20 21 22                 │
│ 26 27 28 29 30 31        │ 23 24 25 26 27 28        │ 23 24 25 26 27 28 29 30 31           │
├──────────────────────────┼──────────────────────────┼──────────────────────────────────────┤
│ ...                      │ September                │ ...                                  │
│                          │ Mo Tu We Th Fr Sa Su     │                                      │
│                          │     1  2  3  4  5  6     │                                      │
│                          │ [*7*] 8  9 10 11 12 13   │                                      │
│                          │ 14 15 16 17 18 19 20     │                                      │
│                          │ 21 22 23 24 25 26 27     │                                      │
│                          │ 28 29 30                 │                                      │
├──────────────────────────┴──────────────────────────┴──────────────────────────────────────┤
│ [h/j/k/l] Navigate Months/Days  [Enter] Open Month  [w/b] Prev/Next Year  [q] Quit         │
└────────────────────────────────────────────────────────────────────────────────────────────┘
```

---

## 5. Navigation & Keybindings

### Global & Normal Mode
- `1` / `2` / `3` / `4`: Switch to Day / Week / Month / Year view (strictly preserves the active selected day across transitions).
- `h` / `l`: Move focus between day columns (Yesterday <-> Today <-> Tomorrow in Day View; Mon <-> Sun in Week View).
- `j` / `k`: Move between events on the selected day in Day and Week views (time on left remains fixed across the full vertical size of the window). In Month and Year views, move between weeks or quarters.
- `g` / `G`: Jump to the first / last event on the selected day (Month/Year: first / last day of month or year).
- `w` / `b`: Next / previous interval (3 days in Day View; 1 week in Week View; 1 month in Month View).
- `t`: Jump cursor to today.
- `a`: Add new event (opens quick-input modal).
- `e`: Edit currently selected event.
- `d`: Delete event (prompts confirmation).
- `Shift+J` / `Shift+K` (or `J` / `K`): Move/slide selected event down / up by 15 minutes (shifts both `DTSTART` and `DTEND`; visual rectangle moves along the timeline).
- `Shift+H` / `Shift+L` (or `H` / `L`): Shift selected event to previous / next day (preserving time of day).
- `Ctrl+j` / `Ctrl+k`: Increase / decrease selected event duration by 15 minutes (extends/shrinks `DTEND` downward/upward, minimum 15m).
- `/`: Filter / search events across calendars.
- `r` / `s`: Trigger calendar synchronization.
- `?`: Toggle help overlay.
- `q` / `Esc`: Close modal, clear search, or exit application.

---

## 6. Codebase Structure

```text
calres/
├── Cargo.toml
├── docs/                     # Living documentation suite
│   ├── ARCHITECTURE.md
│   ├── UI_SPECIFICATION.md
│   ├── CLI_REFERENCE.md
│   ├── KEYBINDINGS.md
│   ├── SYNC_PROVIDERS.md
│   ├── STORAGE_SPEC.md
│   └── adr/
├── src/
│   ├── main.rs               # Dispatcher: parse flags -> CLI headless mode OR TUI app
│   ├── cli/                  # Fast headless CLI commands
│   │   ├── mod.rs
│   │   ├── parser.rs         # Natural language date/time parser
│   │   └── stdout.rs         # Terminal stdout formatting (colored text / plain tables)
│   ├── tui/                  # Ratatui application
│   │   ├── mod.rs
│   │   ├── app.rs            # State machine, navigation state, modal state
│   │   ├── events.rs         # Terminal input & tick events
│   │   ├── ui.rs             # Main layout rendering
│   │   └── views/            # Individual view widgets
│   │       ├── day.rs
│   │       ├── week.rs
│   │       ├── month.rs
│   │       └── year.rs
│   ├── store/                # Local ICS storage & querying
│   │   ├── mod.rs
│   │   ├── ics.rs            # RFC 5545 parser/writer
│   │   ├── index.rs          # In-memory date-indexed interval tree for fast lookups
│   │   └── query.rs          # Filtering by calendar, date range, search query
│   ├── sync/                 # Remote synchronization engines
│   │   ├── mod.rs
│   │   ├── caldav.rs         # Nextcloud & generic CalDAV client
│   │   └── google.rs         # Google Calendar sync adapter
│   └── config.rs             # Configuration reader & validator
└── tests/
```

---

## 7. Testing & Quality Checklist

Before submitting code:
1. `cargo clippy -- -D warnings` passes without warnings.
2. `cargo test` passes all unit and integration tests.
3. Fast commands (`c -t`) benchmarked to verify instant execution.
4. Any change affecting CLI syntax, keybindings, or architecture is reflected in `docs/`.

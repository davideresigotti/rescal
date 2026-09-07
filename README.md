# calres 📅⚡

An ultra-fast, keyboard-driven terminal calendar (CLI + TUI) written in Rust, designed for Linux power users who live in tmux, Neovim, and the shell.

---

## Features

- **Sub-10ms Instantaneous CLI**:
  - `c -t` / `c --today`: Dumps today's agenda cleanly to stdout and exits instantly.
  - `c -w` / `c --week`: Dumps this week's agenda to stdout.
  - `c "Dinner tomorrow at 8pm"`: Fast natural-language event creation.
  - `c -work gym workout`: Quick event creation targeting a specific calendar (e.g., `-work`, `-sport`, `-university`).
  - `c add -d 2026-09-08 -t 14:00 -dur 1h "Architecture Review"`: Concise flag-driven event creation.
- **Vim-Ergonomic Interactive TUI**:
  - Simply run `c`, `cal`, or `calres`.
  - `j` / `k` moves focus directly between events on the selected day; `g` / `G` jumps to the first / last event.
  - The vertical hourly timeline on the left is fixed (does not scroll) and automatically utilizes all available vertical window height without empty space.
  - **WEEK View** (Default): 7-column layout (Monday to Sunday) with shared vertical hourly timeline and distinct rectangular event boxes.
  - **DAY View (3-Column Vertical)**: Side-by-side view (`Yesterday | Today/Selected [Focused] | Tomorrow`) with individual vertical timelines.
  - **MONTH View**: Clean compact grid with subtle activity indicators and a side preview panel for the selected day's events.
  - **YEAR View**: 3x4 mini-month matrix with yearly activity density badges.
- **In-Place Event Manipulation**:
  - `Shift+J` / `Shift+K`: Slide event down / up by 15 minutes in real-time.
  - `Shift+H` / `Shift+L`: Move event to previous / next day.
  - `Ctrl+j` / `Ctrl+k`: Increase / decrease duration by 15 minutes (minimum 15m).
- **Smart Creation & Editing Modals (`a` / `e`)**:
  - Auto-replacement on typing (no tedious backspacing of default values).
  - Defaults to current time with 60 min duration.
  - Real-time bidirectional synchronization between Start Time, End Time, and Duration.
- **Unified Date Cursor**: Seamless view transitions (`1` for Day, `2` for Week, `3` for Month, `4` for Year) preserving the active date globally.
- **Offline-First & RFC 5545 Compliant**: Local standard `.ics` files stored under `$XDG_DATA_HOME/calres/calendars/<calendar-id>/`.
- **Background Calendar Sync**: CalDAV (Nextcloud, Fastmail) and Google Calendar sync decoupled from the CLI/TUI render loop.
- **Strict XDG Base Directory Compliance** and secure credential handling.

---

## Quick Start

### Building & Running

```bash
cargo build --release
./target/release/calres --help
```

### Fast CLI Inspection & Commands

```bash
# Print comprehensive help with all commands, time formats, and examples
calres -h
calres --help

# Print today's events (<10ms)
calres -t
calres -work           # filtered for work calendar

# Print this week's events
calres -w
calres -work -w        # this week's events for work calendar

# Add an event using natural language (no quotes required!)
calres Team Standup tomorrow at 10am
calres Sprint Planning next monday at 10
calres Gym workout last sat at 17
calres Hangout with Alex last sat 2030-0120
calres test 2 today at 17
calres -work Project sync next mon 1730

# Add an event with explicit flags (no quotes required)
calres add Architecture Review -d 2026-09-08 -t 14:00 --dur 1h

# Search events (no quotes required)
calres search Team Standup

# Reload & Sync with Google Calendar / CalDAV (two-way pull & push)
calres reload
calres -r
calres sync

# Launch the interactive TUI
calres
```

---

## Documentation

Exhaustive living documentation is available in the [`docs/`](docs/) directory:

- [Architecture Guide](docs/ARCHITECTURE.md)
- [UI Specification & ASCII Mockups](docs/UI_SPECIFICATION.md)
- [CLI Reference Manual](docs/CLI_REFERENCE.md)
- [Keybindings Cheatsheet](docs/KEYBINDINGS.md)
- [Sync Providers Configuration](docs/SYNC_PROVIDERS.md)
- [Local Storage Specification](docs/STORAGE_SPEC.md)
- [Architecture Decision Records (ADRs)](docs/adr/)

---

## License

MIT OR Apache-2.0

# rescal

A Vim-driven terminal calendar written in **Rust** for people who live in the shell, tmux, and Neovim.

`rescal` pairs a full-screen interactive TUI—featuring four synchronized views, Vim motions, in-place timeline editing, and yank/paste—with a sub-10ms headless CLI for quick agenda lookups and natural-language event creation. All events live locally as standard RFC 5545 `.ics` files, with optional non-blocking two-way sync for Google Calendar and CalDAV (Radicale).

![Rust](https://img.shields.io/badge/rust-stable-orange?logo=rust)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](LICENSE-MIT)

<p align="center">
  <img src="docs/assets/demo.gif" alt="rescal interactive demo (TUI first, then headless CLI)" width="100%">
  <br>
  <sub><a href="docs/assets/demo.mp4">Full-resolution MP4 recording</a></sub>
</p>

---

## Why rescal?

I created `rescal` because I love moving with Vim motions everywhere—from my editor and browser to my window manager. I wanted a calendar where navigating days, sliding meetings, resizing blocks, and copying events across the week happen purely from the keyboard without touching a mouse or trackpad, backed by a sub-10ms headless CLI whenever I just want to glance at today's schedule or drop in an event from the shell.

---

## Features

- **Four Synchronized TUI Views**: Switch seamlessly between **Day (3-Col)**, **Week**, **Month**, and **Year** views while preserving the exact selected date.
- **Vim Motions & In-Place Manipulation**: Navigate with `h`/`j`/`k`/`l`, slide events ±15m (`Shift+J`/`K`), move them across days (`Shift+H`/`L`), or resize duration ±15m (`Ctrl+j`/`Ctrl+k`) directly on the timeline.
- **Vim-Style Yank & Paste**: Copy an event (`y`), glide its ghost preview across hours and days (`h`/`j`/`k`/`l`), and paste (`p`).
- **Instant Headless CLI (<10ms)**: Print today's or this week's agenda directly in your terminal without entering alternate-screen mode, optionally scoped to a single calendar.
- **Natural Language Creation (No Quotes Needed)**: Add events naturally (`c Team Standup tomorrow at 10am`, `c Client Call next mon 14:30 for 45m`, `c Dinner last sat 2030-0120`).
- **Offline-First & Two-Way Sync**: All events live locally as standard `.ics` files under XDG directories. Sync bidirectionally with **Google Calendar** or **CalDAV (Radicale)** in the background without blocking the UI.

---

## Screenshots

### Week View (Default)
Full 7-column timeline (Monday–Sunday) with 15-minute vertical precision and live in-place editing.

![Week View](docs/assets/week-view.png)

### Day View (3-Column Timeline)
Side-by-side timeline of yesterday, the focused day, and tomorrow.

![Day View](docs/assets/day-view.png)

### Month View
Compact month grid with activity density indicators and a live selected-day preview panel.

![Month View](docs/assets/month-view.png)

### Year View
12-month overview matrix highlighting active days and the current date cursor.

![Year View](docs/assets/year-view.png)

### Headless CLI
Instant agenda inspection, unquoted natural-language creation, calendar shortcuts, and full-text search.

![CLI Usage](docs/assets/cli-usage.png)

---

## Installation

### Build from Source

Requires the [Rust toolchain](https://rustup.rs/) (stable).

```bash
git clone https://github.com/davideresigotti/rescal.git
cd rescal
cargo install --path .
```

Or build the release binary manually:

```bash
cargo build --release
# Binary located at target/release/rescal
```

### Optional Short Alias

Add a short alias to your shell config (`~/.zshrc` or `~/.bashrc`):

```bash
alias c="rescal"
```

---

## Interactive TUI

Launch the interactive TUI (defaults to Week View):

```bash
rescal
# or with the optional alias:
c
```

### Views
| Key | View | Description |
| :---: | :--- | :--- |
| `1` | **Day** | 3-column vertical timeline (`Yesterday \| Focused \| Tomorrow`) |
| `2` | **Week** | 7-column timeline (Monday–Sunday, default) |
| `3` | **Month** | Month grid with activity dots and selected-day preview |
| `4` | **Year** | 12-month overview matrix with activity indicators |

### Navigation
| Key | Action | Description |
| :---: | :--- | :--- |
| `h` / `l` | Move Day | Previous / next day |
| `j` / `k` | Navigate Events | Move focus between events on the selected day |
| `Ctrl+e` / `Ctrl+y` | Scroll Fine | Scroll timeline down / up by 30m |
| `Ctrl+d` / `Ctrl+u` | Scroll Page | Scroll timeline down / up by 4 hours |
| `w` / `b` | Jump Interval | Next / previous week (or 3 days in Day, 1 month in Month, 1 year in Year) |
| `g` / `G` | First / Last | Jump to first / last event on the selected day |
| `t` | Today | Focus today and select the nearest event |

### In-Place Event Adjustments
| Key | Action | Description |
| :---: | :--- | :--- |
| `Shift+J` / `Shift+K` | Move Time (±15m) | Slide the selected event later / earlier in real time |
| `Shift+H` / `Shift+L` | Move Day (±1d) | Move the selected event to the previous / next day |
| `Ctrl+j` / `Ctrl+k` | Resize (±15m) | Extend / shrink duration (minimum 15m) |

### Yank & Paste Mode
| Key | Action | Description |
| :---: | :--- | :--- |
| `y` | **Yank** | Copy the selected event and enter Yank Mode with a live ghost preview |
| `j` / `k` | **Move Hour** | Slide the ghost preview up / down by 1-hour increments |
| `h` / `l` | **Move Day** | Shift the ghost preview to another day |
| `p` | **Paste** | Create a duplicate at the target date and time |
| `Esc` / `q` | **Cancel** | Exit Yank Mode |

### Actions & Modals
| Key | Action | Description |
| :---: | :--- | :--- |
| `a` | Add Event | Open creation modal (defaults to current time, 60m duration) |
| `e` | Edit Event | Edit title, date, start/end time, duration, and location |
| `d` / `c` | Duplicate | Duplicate the selected event in a prefilled modal |
| `x` / `Del` | Delete | Confirm deletion of the selected event |
| `/` | Search | Filter events in real time |
| `r` / `s` | Sync | Trigger background two-way remote sync |
| `?` | Help | Toggle keybindings overlay |
| `q` / `Esc` | Quit / Close | Dismiss modal or exit `rescal` |

---

## Headless CLI Usage

Both `rescal` and the optional alias `c` work identically without entering alternate-screen mode.

### Schedule Inspection
```bash
c -t                 # Today's schedule (<10ms)
c -w                 # Current week (Monday to Sunday)
c -work              # Today's schedule for the "work" calendar
c -work -w           # This week's schedule for the "work" calendar
```

### Natural Language Event Creation
Quotation marks are optional:

```bash
c Team Standup tomorrow at 10am
c Gym workout today at 17
c Coffee with Sarah tomorrow 1430
c Sprint Retro next mon 14:00 for 45m
c Dinner with friends last sat 20:30-22:00
c -work Client presentation tomorrow at 14:00
```

### Explicit Flags
```bash
c add Architecture Review -d 2026-09-10 -t 14:00 --dur 1h
c add Lunch with Alex -t 12:30 --dur 1h -l "Downtown Cafe" -m "Project catchup"
```

### Search, List, Copy & Delete
```bash
c search Standup
c list -d 2026-09-15
c list --from 2026-09-01 --to 2026-09-30
c copy <UID> -d tomorrow -t 14:00
c delete <UID>
```

### Two-Way Sync & Provider Setup
```bash
# Sync all configured remote calendars
c reload             # aliases: c sync, c -r

# Connect Google Calendar (interactive OAuth2)
c login

# Connect a CalDAV server (e.g. Radicale)
c login --caldav https://calendar.example.com --username user
c login --caldav https://calendar.example.com --username user --ca-cert ~/.local/share/rescal/ca/root.crt
```

### Help
```bash
c -h                 # Full CLI help with formats and examples
```

---

## Configuration & Storage

`rescal` strictly follows the XDG Base Directory Specification and keeps all data and secrets outside any repository:

| Purpose | Path |
| :--- | :--- |
| Configuration | `$XDG_CONFIG_HOME/rescal/config.toml` (`~/.config/rescal/config.toml`) |
| Local `.ics` Calendars | `$XDG_DATA_HOME/rescal/calendars/<calendar_id>/*.ics` |
| Google OAuth Tokens | `$XDG_DATA_HOME/rescal/google_tokens.json` (`0600`) |
| CalDAV Credentials | `$XDG_DATA_HOME/rescal/caldav_credentials.json` (`0600`) |
| Sync State & Queue | `$XDG_STATE_HOME/rescal/` |
| Cache | `$XDG_CACHE_HOME/rescal/` |

Credentials and OAuth tokens are never stored in plain text inside `config.toml`.

---

## Documentation

- [Architecture & Module Overview](ARCHITECTURE.md)
- [CLI Reference Manual](docs/CLI_REFERENCE.md)
- [Keybindings Cheatsheet](docs/KEYBINDINGS.md)
- [UI Specification](docs/UI_SPECIFICATION.md)
- [Local Storage Specification](docs/STORAGE_SPEC.md)
- [Sync Providers (Google Calendar & CalDAV/Radicale)](docs/SYNC_PROVIDERS.md)
- [Architectural Decision Records (ADRs)](docs/adr/)

---

## Contributing

Contributions are welcome! See [CONTRIBUTING.md](CONTRIBUTING.md) for development setup, coding guidelines, and pull request checks.

---

## License

Dual-licensed under **[MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE)**.

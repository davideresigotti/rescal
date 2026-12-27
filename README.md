# rescal

A Vim-driven terminal calendar written in **Rust** for people who live in the shell, tmux, and Neovim.

`rescal` pairs a full-screen interactive TUI—featuring four synchronized views, Vim motions, in-place timeline editing, and yank/paste—with a sub-10ms headless CLI for quick agenda lookups and natural-language event creation. All events live locally as standard RFC 5545 `.ics` files, with optional non-blocking two-way sync for **Google Calendar** and **self-hosted CalDAV servers** (Nextcloud, Radicale, Baïkal, SOGo, DAViCal, iCloud, Fastmail, …).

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
- **Natural Language Creation (No Quotes Needed)**: Add events naturally (`c Team Standup tomorrow at 10am`, `c Sprint planning next mon 10am for 1h`, `c Party last sat 2030-0120`).
- **Offline-First & Two-Way Sync**: All events live locally as standard `.ics` files under XDG directories. Sync bidirectionally with **Google Calendar** or any **CalDAV server** in the background without blocking the UI. Alarms, attendees, and other properties written by other clients are preserved when editing.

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

### Verify

```bash
rescal -t   # today's agenda, in well under 10ms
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
| `h` / `l` | Move Day / Month | Previous / next day (Year: previous / next month) |
| `j` / `k` | Navigate Events | Move focus between events (Month: ±7d, Year: ±3 months) |
| `w` / `b` | Jump Interval | Next / previous interval (3d Day, 1w Week, 1m Month, 1y Year) |
| `g` / `G` | First / Last | First / last event (Month/Year: first / last day) |
| `t` | Today | Focus today and select the nearest event |
| `Ctrl+d` / `Ctrl+u` | Scroll Page | Scroll timeline down / up by 4 hours |

### In-Place Event Adjustments
| Key | Action | Description |
| :---: | :--- | :--- |
| `Shift+J` / `Shift+K` | Move Time (±15m) | Slide the selected timed event later / earlier (also `Shift+↓`/`↑`) |
| `Shift+H` / `Shift+L` | Move Day (±1d) | Move the selected event to the previous / next day (also `Shift+←`/`→`) |
| `Ctrl+j` / `Ctrl+k` | Resize (±15m) | Extend / shrink duration (minimum 15m) |

Moving or resizing an occurrence of a recurring event detaches just that occurrence (leaving past and future occurrences untouched). All-day events move by days with `Shift+H`/`Shift+L`.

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
| `a` | Add Event | Form with title, date, start/end, duration, location, and calendar |
| `e` | Edit Event | Edit the selected event (including moving it to another calendar) |
| `d` / `c` | Duplicate | Duplicate the selected event in a prefilled form |
| `x` / `Del` | Delete | Confirm deletion of the selected event |
| `/` | Search | Search and jump to events |
| `r` / `s` | Sync | Two-way sync in the background (spinner in the header) |
| `?` | Help | Toggle keybindings overlay |
| `q` / `Esc` | Quit / Close | Dismiss modal, cancel yank, or exit `rescal` |

In forms, `Tab`/`Shift+Tab` move between fields, typing replaces a freshly focused value, `←`/`→` on the *Calendar* field cycle through writable calendars, and dates accept `tomorrow`, `next fri`, … as well as `YYYY-MM-DD`.

---

## Headless CLI Usage

Both `rescal` and the optional alias `c` work identically without entering alternate-screen mode.

### Schedule Inspection
```bash
c -t                 # today
c -w                 # this week (Monday to Sunday)
c -work              # today, only the "work" calendar
c -work -w           # this week, only "work"
c calendars          # all calendars with type, event count and access
```

### Natural Language Event Creation
Quotation marks are optional:

```bash
c Team Standup tomorrow at 10am
c Gym workout today at 17
c Coffee with Alex tomorrow 1430
c Sprint Retro next mon 14:00 for 45m
c Doctor appointment next mon 14:30 45m
c Dinner with friends last sat 20:30-22:00
c -work Client presentation tomorrow at 14:00
```

### Explicit Flags
```bash
c add Architecture Review -d 2026-09-10 -t 14:00 --dur 1h
c add Lunch with Alex -d tomorrow -t 12:30 --dur 1h -l Trattoria -m "Project catchup"
c add Holiday -d 2026-12-24 --all-day -c personal
```

### Search, List, Copy & Delete
```bash
c search Standup                          # titles, descriptions, locations (shows UIDs)
c list -d 2026-09-15
c list --from 2026-09-01 --to 2026-09-30
c copy 3fa85f64 -d next mon -t 10         # a unique UID prefix is enough
c delete 3fa85f64
```

### Accounts & Two-Way Sync
```bash
c login                                   # choose a provider interactively
c login google                            # browser login (loopback OAuth PKCE, your own client)
c login caldav cloud.example.com -u alex  # self-hosted CalDAV
c sync                                    # two-way sync (also: c reload, c -r)
c logout                                  # forget all credentials (events stay)
c logout caldav home                      # forget one CalDAV account
c logout --remove                         # also delete ALL local events (asks first)
```

#### Self-hosted calendars (CalDAV)

`c login caldav <URL> -u <USER>` asks for your password (hidden) and discovers every event calendar of the account automatically. The URL can be the server root, your principal URL, or a single calendar; `https://` is assumed when omitted. Examples:

| Server | URL to use |
| :--- | :--- |
| Nextcloud | `https://cloud.example.com` (or `…/remote.php/dav`) |
| Radicale | `https://dav.example.com` (or `https://dav.example.com/alex/`) |
| Baïkal | `https://dav.example.com/dav.php` |
| SOGo | `https://mail.example.com/SOGo/dav` |

Use an **app password** where your server offers one (Nextcloud: *Settings → Security → Devices & sessions*). For scripts: `pass show dav | c login caldav dav.example.com -u alex --password-stdin`. Servers with a certificate from a private CA work once the CA is trusted by the operating system (`/etc/pki/ca-trust/source/anchors/` + `update-ca-trust` on Fedora). Calendars you can only read are marked read-only and never written to.

#### Google Calendar

`c login google` opens your browser to Google's consent screen and finishes the moment you approve—no code to copy (the URL is printed too, for SSH sessions). Each user brings their own Google Cloud OAuth client (*Desktop app*); `c login` prompts for its Client ID and Client secret, or reads them from `--client-id`/`--client-secret` or `$GOOGLE_CLIENT_ID`/`$GOOGLE_CLIENT_SECRET`. No secret is ever bundled with `rescal`.

#### Logging out

`c logout` deletes stored credentials only—local `.ics` files, `config.toml`, and the calendar list stay. `--remove` additionally deletes **every** local event file (all calendars) plus the sync state after confirmation (`--yes` skips it). It never deletes anything on Google or your CalDAV server.

### Help
```bash
c -h                 # complete manual with examples and formats
```

---

## Configuration & Storage

`rescal` strictly follows the XDG Base Directory Specification and keeps all data and secrets outside any repository. `$XDG_CONFIG_HOME/rescal/config.toml` (created on first run) holds only non-secret settings:

```toml
default_calendar = "personal"   # where quick adds go
timeline_start_hour = 8         # TUI scroll position when nothing is focused
sync_on_startup = true          # background sync when the TUI opens

[[calendars]]                   # added automatically by `rescal login`
id = "personal"
name = "Personal"
color = "#33aa55"               # named color (blue, green, …) or #rrggbb
type = "caldav"                 # local | google | caldav
url = "https://dav.example.com/dav/calendars/alex/personal/"
account = "dav-example-com"
read_only = false

[[caldav]]
id = "dav-example-com"
url = "https://dav.example.com"
username = "alex"
```

Passwords, client secrets, and tokens live in `0600` files under `$XDG_DATA_HOME/rescal/`, never in `config.toml`. See [docs/STORAGE_SPEC.md](docs/STORAGE_SPEC.md).

---

## Documentation

- [Architecture & Module Overview](ARCHITECTURE.md)
- [CLI Reference Manual](docs/CLI_REFERENCE.md)
- [Keybindings Cheatsheet](docs/KEYBINDINGS.md)
- [UI Specification](docs/UI_SPECIFICATION.md)
- [Local Storage Specification](docs/STORAGE_SPEC.md)
- [Sync Providers (Google Calendar & CalDAV)](docs/SYNC_PROVIDERS.md)
- [Architectural Decision Records (ADRs)](docs/adr/)

---

## Contributing

Contributions are welcome! See [CONTRIBUTING.md](CONTRIBUTING.md) for development setup, coding guidelines, and pull request checks.

---

## License

Dual-licensed under **[MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE)**.

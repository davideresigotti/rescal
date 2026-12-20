# rescal 📅⚡

A blazing-fast, keyboard-driven terminal calendar designed for power users who live in the shell, tmux, and Neovim.

Built in **Rust**, `rescal` combines an instantaneous command-line interface (<10ms) for quick agenda lookups and natural-language event creation with a full-screen interactive Terminal User Interface (TUI). It is offline-first and can automatically synchronize two-way with Google Calendar and CalDAV servers such as Radicale.

---

## What It Does

- **Instant Agenda Inspection**: Check today's or this week's schedule right in your terminal in milliseconds, optionally filtered by calendar (e.g., work, personal, university).
- **Natural Language Creation**: Add events simply by typing what's happening—no quotation marks or rigid formats required (`c Gym tomorrow at 17`, `c Sprint planning next mon 10am for 1h`).
- **Interactive Full-Screen Calendar**: Four synchronized views—Week, Day, Month, and Year—powered by intuitive Vim keybindings.
- **In-Place Event Manipulation**: Move events earlier/later or extend/shrink their duration directly in the visual timeline without opening a form.
- **Vim-Style Yank & Paste**: Copy an event, navigate freely along the timeline across any day or hour with a live ghost preview, and paste it.
- **Offline-First with Remote Sync**: Create, edit, and manage your events completely offline; sync changes bidirectionally with Google Calendar or CalDAV (Radicale) when online.

---

## Important CLI Commands

The CLI supports both the full name `rescal` and the short alias `c`.

### 1. Checking Your Schedule
```bash
# View today's schedule (<10ms)
c -t

# View the full week's schedule (Monday to Sunday)
c -w

# View today's schedule for a specific calendar (e.g. work)
c -work

# View this week's schedule for a specific calendar
c -work -w
```

### 2. Creating Events (Natural Language — No Quotes Required)
```bash
# Relative days and simple times
c Team Standup tomorrow at 10am
c Gym workout today at 17
c Project Planning next monday at 10

# Flexible time formats (compact, 24h, or 12h)
c Coffee with Sarah tomorrow 1430
c Quick check-in today at 5pm

# Durations and time ranges
c Sprint Retro next mon 14:00 for 45m
c Dinner with friends last sat 20:30-22:00

# Target a specific calendar directly
c -work Client presentation tomorrow at 14:00
```

### 3. Creating Events with Explicit Flags
```bash
# Add with explicit date, start time, and duration
c add Architecture Review -d 2026-09-10 -t 14:00 --dur 1h

# Add with location and description
c add Lunch with Alex -t 12:30 --dur 1h -l Trattoria -m "Project catchup"
```

### 4. Searching & Managing Events
```bash
# Search events across titles, descriptions, and locations
c search Standup

# List events for a specific date or date range
c list -d 2026-09-15
c list --from 2026-09-01 --to 2026-09-30

# Duplicate / copy an event to another date or time
c copy <UID> -d tomorrow -t 14:00

# Delete an event by UID
c delete <UID>
```

### 5. Two-Way Synchronization & Reload
```bash
# Trigger two-way sync with remote calendars (Google Calendar / CalDAV)
c reload
c -r
c sync

# Interactive Google Calendar login & setup
c login

# Connect a CalDAV (Radicale) server (discovers VEVENT calendars)
c login --caldav https://calendar.example.com --username user --ca-cert ~/.local/share/rescal/ca/radicale-root.crt
```

### 6. Interactive TUI Mode & Help
```bash
# Launch the full interactive TUI (opens Week view by default)
c

# Comprehensive CLI manual with examples and formats
c -h
```

---

## Interactive TUI Keybindings

When running `c` in interactive mode, use standard Vim-inspired keys to navigate and manage events:

### Switching Views
| Key | View | Description |
| :---: | :--- | :--- |
| `1` | **Day View** | 3-column timeline view (`Yesterday \| Today [Focused] \| Tomorrow`) |
| `2` | **Week View** | Full 7-column timeline view (Monday to Sunday, default) |
| `3` | **Month View** | Month grid with activity indicators and selected-day preview |
| `4` | **Year View** | 12-month overview matrix with activity density badges |

*Note: Your selected date is preserved automatically when switching between views.*

### Navigation
| Key | Action | Description |
| :---: | :--- | :--- |
| `h` / `l` | Move Day | Navigate to the previous / next day column |
| `j` / `k` | Navigate Events | Move focus between events on the selected day |
| `w` / `b` | Next / Prev Interval | Jump 1 week in Week view, 3 days in Day view, or 1 month in Month view |
| `g` / `G` | First / Last | Jump to the first / last event on the selected day |
| `t` | Jump to Today | Focus today's column and select the nearest event |

### In-Place Event Adjustments
| Key | Action | Description |
| :---: | :--- | :--- |
| `Shift+J` / `Shift+K` | Move Time (±15m) | Slide the selected event 15 minutes earlier or later in real time |
| `Shift+H` / `Shift+L` | Move Day (±1d) | Move the selected event to the previous or next day at the same time |
| `Ctrl+j` / `Ctrl+k` | Resize Duration (±15m) | Extend or shrink the event duration by 15 minutes (minimum 15m) |

### Yank & Paste Mode
| Key | Action | Description |
| :---: | :--- | :--- |
| `y` | **Yank Event** | Copies the selected event and enters Yank Mode with a ghost preview |
| `j` / `k` (in Yank Mode) | **Move Hourly** | Move the ghost event up/down by 1-hour increments across the view |
| `h` / `l` (in Yank Mode) | **Change Day** | Shift the ghost event to another day |
| `p` | **Paste Event** | Places a new duplicate event at the target day and hour |

### Event Actions & Modals
| Key | Action | Description |
| :---: | :--- | :--- |
| `a` | Add Event | Open the event creation dialog (defaults to current time, 60m duration) |
| `e` | Edit Event | Edit title, date, start time, end time, duration, location, and description |
| `d` (or `c`) | Duplicate | Open duplicate dialog to copy event with new values |
| `x` (or `Del`) | Delete Event | Prompt confirmation to delete the selected event |
| `/` | Search | Search and filter events in real time |
| `r` / `s` | Reload & Sync | Trigger background synchronization with remote calendars |
| `?` | Help | Toggle the interactive help modal |
| `q` / `Esc` | Quit / Close | Close open modal, clear search, or exit the application |

---

## Language & Performance

`rescal` is written in **Rust** to provide:
- **Instant startup** (<10ms) without interpreter startup overhead or heavy background runtimes.
- **Zero UI stutter**: smooth 60fps terminal rendering and immediate keyboard responsiveness.
- **Single static binary**: no external language dependencies required.

---

## License

MIT OR Apache-2.0

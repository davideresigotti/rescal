# Keybindings Cheatsheet

`rescal` adopts Vim ergonomics for modal navigation, in-place timeline manipulations, and event management.

---

## 1. Global View Switching

| Key | Action | Description |
|-----|--------|-------------|
| `1` | Day View | Switch to 3-column vertical timeline view (maintains active day) |
| `2` | Week View | Switch to 7-column timeline view (maintains active day) |
| `3` | Month View | Switch to month grid view with side preview |
| `4` | Year View | Switch to 12 mini-month matrix view |

---

## 2. Navigation

| Key | Action |
|-----|--------|
| `h` / `l` | Move left / right between days, selecting the event that starts closest to the time of the previously selected one (kept across empty days; Year view: ±30 days) |
| `j` / `k` | Move down / up between events on selected day (scrolls the timeline at either end; Month view: ±1 week, Year view: ±90 days) |
| `Ctrl+e` / `Ctrl+y` | Scroll timeline down / up by 2 rows (30m) |
| `Ctrl+d` / `Ctrl+u` | Scroll timeline down / up by 4 hours (16 rows) |
| Mouse Wheel | Scroll timeline up / down smoothly |
| `g` / `G` | Jump to first / last event on selected day (Month/Year: first / last day of month or year) |
| `w` / `b` | Advance / rewind by interval (3 days in Day view, 1 week in Week view, 1 month in Month view, 1 year in Year view) |
| `t` | Jump cursor to Today |
| `Enter` | Drill down (Month → Week, Year → Month) |
| `PageDown` / `PageUp` | Scroll timeline by 4 hours |
| `Esc` / `q` | Exit modal, dismiss prompt, or quit application |

---

## 3. In-Place Event Manipulations

| Key | Action | Effect |
|-----|--------|--------|
| `Shift+J` / `J` / `Shift+↓` | Move Event Down | Shifts both `DTSTART` and `DTEND` forward by 15 minutes (timed events only) |
| `Shift+K` / `K` / `Shift+↑` | Move Event Up | Shifts both `DTSTART` and `DTEND` backward by 15 minutes (timed events only) |
| `Shift+H` / `H` / `Shift+←` | Move Event Left | Shifts event to the previous day at the same time (timed and all-day events) |
| `Shift+L` / `L` / `Shift+→` | Move Event Right | Shifts event to the next day at the same time (timed and all-day events) |
| `Ctrl+j` | Extend Duration | Adds 15 minutes to `DTEND` (extends box downward) |
| `Ctrl+k` | Shrink Duration | Subtracts 15 minutes from `DTEND` (minimum 15 minutes) |

All-day events cannot be shifted by minutes; use `Shift+H`/`Shift+L` (or `Shift+←`/`→`) to move them across days. Moving or resizing a single occurrence of a recurring event detaches just that occurrence as a `RECURRENCE-ID` override, leaving past and future occurrences untouched.

---

## 4. Yank & Paste (Moving in Timeline)

| Key | Action | Description |
|-----|--------|-------------|
| `y` | Yank Event | Copies selected event into clipboard and enters **Yank Mode** |
| `j` / `k` (in Yank Mode) | Move Hour Down / Up | Slides the interactive ghost preview hourly up/down across the whole view |
| `h` / `l` (in Yank Mode) | Move Day Prev / Next | Moves the interactive ghost preview to previous/next day |
| `p` | Paste Event | Pastes yanked event at the target day and hour (maintains duration and metadata) |
| `Esc` / `q` (in Yank Mode) | Cancel Yank | Exits Yank Mode and dismisses the placement cursor |

---

## 5. Event Operations

| Key | Action | Description |
|-----|--------|-------------|
| `d` / `c` | Duplicate Event | Opens form prefilled with event details (onto the selected day) to create a copy with a new UID |
| `x` / `Del` | Delete Event | Prompts confirmation (`y`/`Enter` delete, `n`/`Esc` cancel); deleting one occurrence of a recurring event hides just that occurrence |
| `a` | Add Event | Opens creation form (selected day, current time, 1h, default calendar) |
| `e` | Edit Event | Opens editing form for selected event (on a recurring event, prefills that occurrence's date and updates just that occurrence as a `RECURRENCE-ID` override) |
| `/` | Search | Search title, location and description; `↑`/`↓` select, `Enter` jumps to the event |
| `r` / `s` | Sync | Two-way sync with Google and CalDAV in the background; a spinner shows in the header |
| `?` | Help | Toggle help overlay |

---

## 6. Event Form (Add, Edit & Duplicate)

Fields: Title → Date → Start Time → End Time → Duration → Location → Calendar.

| Key | Action |
|-----|--------|
| `Tab` / `Shift+Tab` | Next / previous field (lenient times such as `9` or `1430` are normalized to `HH:MM`) |
| `<any char>` | On a freshly focused field, typing replaces the value; otherwise appends |
| `Backspace` | On a freshly focused field, clears it; otherwise deletes the last character |
| `←` / `→` on *Calendar* | Cycle through writable calendars |
| `←` / `→` / `↑` / `↓` elsewhere | Switch from "replace" to "append" editing |
| `Enter` | Save. Invalid input (e.g. an unknown date) keeps the form open with an error |
| `Esc` | Cancel |

Start, end and duration stay consistent while typing: changing the start or duration moves
the end; changing the end recomputes the duration (an end before the start means the next
day). Dates accept `YYYY-MM-DD` and relative forms like `tomorrow` or `next fri`. All-day
events show `all day` as start and end and a duration in days (`2d`).

Changes to events in remote calendars are uploaded in the background right after saving.
Events in read-only calendars cannot be edited, moved or deleted.

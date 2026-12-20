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
| `h` / `l` | Move left / right between days or columns |
| `j` / `k` | Move down / up between events on selected day (smoothly scrolls timeline at boundaries) |
| `Ctrl+e` / `Ctrl+y` | Scroll timeline down / up by 2 rows (30m) |
| `Ctrl+d` / `Ctrl+u` | Scroll timeline down / up by 4 hours (16 rows) |
| Mouse Wheel | Scroll timeline up / down smoothly |
| `g` / `G` | Jump to first / last event on selected day (Month/Year: first / last day of month or year) |
| `w` / `b` | Advance / rewind by interval (3 days in Day view, 1 week in Week view, 1 month in Month view) |
| `t` | Jump cursor to Today |
| `Enter` | Drill down (open day in Week or Month view) |
| `Esc` / `q` | Exit modal, dismiss prompt, or quit application |

---

## 3. In-Place Event Manipulations

| Key | Action | Effect |
|-----|--------|--------|
| `Shift+J` / `J` | Move Event Down | Shifts both `DTSTART` and `DTEND` forward by 15 minutes |
| `Shift+K` / `K` | Move Event Up | Shifts both `DTSTART` and `DTEND` backward by 15 minutes |
| `Shift+H` / `H` | Move Event Left | Shifts event to the previous day at the same time |
| `Shift+L` / `L` | Move Event Right | Shifts event to the next day at the same time |
| `Ctrl+j` | Extend Duration | Adds 15 minutes to `DTEND` (extends box downward) |
| `Ctrl+k` | Shrink Duration | Subtracts 15 minutes from `DTEND` (minimum 15 minutes) |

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
| `d` / `c` | Duplicate Event | Opens modal prefilled with event details to duplicate with new UID |
| `x` / `Del` | Delete Event | Prompts confirmation to delete selected event |
| `a` | Add Event | Opens creation modal (defaults to current time / 60m) |
| `e` | Edit Event | Opens editing modal for selected event |
| `/` | Search | Open search / filter input |
| `r` / `s` | Reload & Sync | Trigger two-way calendar sync (pull remote changes and push local edits) |
| `?` | Help | Toggle help overlay |

---

## 6. Modal Dialogs (Add, Edit & Duplicate Event)

| Key | Action |
|-----|--------|
| `Tab` | Move to next field (Title → Date → Start Time → End Time → Duration → Location) |
| `Shift+Tab` | Move to previous field |
| `<any char>` | When entering a field, typing immediately replaces the default text |
| `Backspace` | When field is pristine/selected, clears the entire field; otherwise deletes last char |
| `←` / `→` / `↑` / `↓` | Deselects pristine mode to allow fine-grained cursor editing |
| `Enter` | Save changes and close modal |
| `Esc` | Cancel and close modal |

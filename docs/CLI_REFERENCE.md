# CLI Reference Manual

`rescal` provides both fast headless commands for terminal scripts and prompt workflows, and an interactive TUI.

---

## 1. Built-in Help & Examples (`-h`, `--help`)

`rescal` provides exhaustive, context-aware help directly in the terminal via `-h` or `--help`. The help output lists all available commands, options, supported time formats, and TUI keybindings alongside practical examples:

```bash
# General CLI help with examples and time formats
rescal -h
rescal --help
c -h

# Subcommand-specific help with examples
rescal add --help
rescal list --help
rescal delete --help
rescal search --help
rescal sync --help
rescal login --help
```

---

## 2. Headless Read Commands

Commands executed in headless mode do not enter raw terminal mode or write alternate screen sequences. Startup latency is guaranteed under 10ms.

### Print Today's Schedule
```bash
rescal -t
rescal --today
```
Outputs the events scheduled for today in chronological order.

### Print This Week's Schedule
```bash
rescal -w
rescal --week
```
Outputs Monday through Sunday's schedule grouped by date.

### Print Specific Date or Range
```bash
rescal list --from 2026-09-01 --to 2026-09-07
rescal list --date 2026-09-08
```

---

## 3. Event Creation

### Natural Language Creation
If the first positional argument is a string that does not match a subcommand, `rescal` parses it using the natural language date/time parser. **Quotation marks (`"`) are completely optional**: you can type prompts freely with or without quotes:

```bash
# Unquoted (recommended for fast terminal usage):
rescal Team Standup tomorrow at 10am
rescal Sprint Planning next monday at 10
rescal Gym workout last sat at 17
rescal Hangout with Alex last sat 2030-0120
rescal test 2 today at 17
rescal test 2 today 1730
rescal test 2 today at 5pm
rescal Doctor appointment next mon 14:30 45m
rescal Dinner with friends last saturday at 20:00
rescal Lunch on next monday at 12:30

# Quoted also fully supported:
rescal "Team Standup tomorrow at 10am"
rescal "test 2" today at 17
```

#### Supported Date & Relative Weekday Formats:
- **Relative days**: `today`, `tomorrow`, `yesterday`
- **Past weekdays (`last`)**: `last sat`, `last saturday`, `last mon`, `last monday`, `last fri`, etc. (resolves to the most recent previous occurrence of that day).
- **Future weekdays (`next`)**: `next mon`, `next monday`, `next sat`, `next saturday`, `next wed`, etc. (resolves to the next upcoming occurrence of that day).
- **Current week weekdays (`this`)**: `this fri`, `this saturday`, `this mon`.
- **Preposition support**: Works naturally with or without `on` (e.g. `on next monday at 10`, `on last sat at 17`).
- **Standard ISO dates**: `2026-09-15`, `on 2026-09-15`.

#### Supported Time Formats & Ranges:
- **Pure hour numbers**: `at 17` (17:00), `at 9` (09:00), `today 17`, `next mon 10`
- **4-digit and 3-digit military/compact**: `1730` (17:30), `930` (09:30), `at 1730`, `last sat 1530`
- **12h notation**: `5pm` (17:00), `10am` (10:00), `5:30pm` (17:30)
- **24h with am/pm suffix**: `17pm` (17:00), `17:30pm` (17:30)
- **Standard 24h format**: `17:30`, `09:00`, `9:30`
- **Time Ranges & Midnight Crossing**:
  - Compact format: `2030-0120` (starts 20:30, ends 01:20 next day)
  - Colon format: `20:30-01:20` or `14:00-15:30`
  - Preposition format: `from 2030 to 0120`, `20:30 to 01:20`, `20:30 - 01:20`
  - 12h ranges: `8pm-2am` (ends 02:00 next day), `10am-12pm`
  - When the end time is less than or equal to start time, `rescal` automatically rolls the end date past midnight into the following day.
- **Quoted titles preserved**: `c "test 2" today at 17` cleanly extracts title `"test 2"` without splitting number suffixes into the time.

### Quick Calendar Selection (`-<calendar>`)
Directly target any configured calendar using `-<calendar>` prefix followed by the event description:
```bash
# Adds "gym workout" to the "work" calendar today:
c -work gym workout

# Adds "soccer practice" to the "sport" calendar tomorrow at 7pm:
c -sport soccer practice tomorrow at 7pm

# Target university calendar:
c -university exam next monday at 9am

# Also supported with explicit add subcommand:
c add -work gym workout

# View a specific calendar's schedule:
c -work        # today's events for work
c -work -w     # this week's events for work
```
Events added to remote calendars (such as Google Calendar or CalDAV/Radicale) are pushed to the remote server automatically.

### Flag-Driven Creation (`add`)
```bash
rescal add [OPTIONS] <TITLE>
```

#### Flags:
- `-d, --date <YYYY-MM-DD>`: Date of the event (default: today).
- `-t, --time <HH:MM>`: Start time (e.g., `14:00`, `2pm`).
- `--dur, --duration <DURATION>`: Event duration, e.g., `30m`, `1h`, `1h30m` (default: `1h`).
- `-c, --calendar <CALENDAR_ID>`: Destination calendar ID (default: default calendar in config).
- `-l, --location <LOCATION>`: Optional location string.
- `-m, --description <DESC>`: Optional description.

**Examples (quotes optional):**
```bash
rescal add Architecture Review -d 2026-09-08 -t 14:00 --dur 1h
rescal add Sprint Planning -t 10:00 --dur 45m -c work
rescal add test 2 today at 17
rescal add -work Client Demo -t 15:00 --dur 45m
```

---

## 4. Searching & Deletion

### Search Events (quotes optional)
```bash
rescal search standup
rescal search Architecture Review
```
Searches across all local calendars for matching summaries, locations, and descriptions.

### Copy / Duplicate Event
```bash
rescal copy <UID> [-d <DATE>] [-t <TIME>] [-c <CALENDAR_ID>]
```
Duplicates an existing event with a new UID. Optionally moves it to a different date, start time, or calendar while preserving its duration and details.

**Examples:**
```bash
rescal copy 3fa85f64
rescal copy 3fa85f64 -d tomorrow
rescal copy 3fa85f64 -d 2026-09-10 -t 14:00 -c work
```

### Delete Event
```bash
rescal delete <UID>
```
Permanently removes the event `.ics` file from the local calendar.

---

## 5. Calendar Authentication & Login

```bash
rescal login
```
Interactively authenticates with Google Calendar: generates a secure OAuth authorization link with account selection (`prompt=select_account`) and automatically launches your default web browser to select and authorize your Google account.

### CalDAV / Radicale Setup
```bash
rescal login --caldav <SERVER_URL> --username <USER>
rescal login --caldav https://calendar.example.com --username user --ca-cert /path/to/root.crt
rescal login --caldav https://calendar.example.com --username user --password-stdin < password.txt
```
Discovers all VEVENT calendar collections under the user home, stores credentials in `$XDG_DATA_HOME/rescal/caldav_credentials.json` (`0600`), writes `type = "caldav"` calendar entries, and performs the initial sync. `--ca-cert` adds trust for self-signed HTTPS certificates without disabling verification.

---

## 6. Remote Synchronization & Reload

```bash
rescal reload
rescal sync
rescal -r
rescal --reload
c reload
c -r
```
Performs an intelligent two-way synchronization across all configured remote calendars (Google Calendar and CalDAV/Radicale) using last-modified timestamps:
- **Pulls from Remote**: When an event was updated or created remotely more recently than locally, pulls the remote changes and updates the local `.ics` file.
- **Pushes to Remote**: When an event was created or updated locally in `rescal` (e.g. resized with `Ctrl+j/k`, shifted with `Shift+J/K`, edited with `e`, created offline) more recently than remotely, pushes the update to the remote server.
- **Remote Deletions**: Deletes local events when they were removed remotely.
- **Offline Deletions**: Queues offline deletions in `$XDG_STATE_HOME/rescal/` and purges them on the remote server once online.

---

## 7. Interactive Mode

Running `rescal` without command arguments launches the interactive TUI:
```bash
rescal
```

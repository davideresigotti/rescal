# CLI Reference Manual

`rescal` provides fast headless commands for scripts and prompts, and an interactive TUI.
Headless commands never enter raw terminal mode.

---

## 1. Built-in Help (`-h`, `--help`)

```bash
rescal -h                 # commands, examples, date/time formats, TUI keys
rescal add --help
rescal login --help
rescal login caldav --help
rescal logout --help
```

---

## 2. Headless Read Commands

```bash
rescal -t | --today       # today's events in chronological order (all-day first)
rescal -w | --week        # Monday–Sunday of the current week
rescal -work              # today, only the calendar matching "work"
rescal -work -w           # this week, only "work"
rescal list -d 2026-09-08
rescal list -d tomorrow
rescal list --from 2026-09-01 --to 2026-09-07
rescal search standup     # matches title, location and description; prints UIDs
rescal calendars          # id, name, type, event count, read-only flag; * = default
```

Events that span midnight show `(+1d)` after the end time.

---

## 3. Event Creation

### Natural Language
If the first argument is not a subcommand, the whole line is parsed as an event.
**Quotes are optional.**

```bash
rescal Team Standup tomorrow at 10am
rescal Sprint Planning next monday at 10
rescal Gym workout last sat at 17
rescal Hangout with Alex last sat 2030-0120
rescal test 2 today at 17
rescal Doctor appointment next mon 14:30 45m
rescal Workshop tomorrow at 9 for 2 hours
rescal Lunch on next monday at 12:30
rescal "test 2" today at 17
```

Without a time the event starts at 09:00; without a duration it lasts 1 hour.

#### Dates
- **Relative days**: `today`, `tomorrow`, `yesterday`
- **`last <weekday>`**: most recent previous occurrence (`last sat`, `last-sat`)
- **`next <weekday>`** / bare weekday: next occurrence after today (`next mon`, `friday`)
- **`this <weekday>`**: this week's occurrence, today included (`this fri`)
- **ISO**: `2026-09-15`; an optional leading `on` is ignored (`on next monday`)

#### Times, Ranges and Durations
- **Hours**: `at 17`, `at 9`, `today 17` (a bare number counts as a time only after `at` or a date)
- **Compact**: `1730`, `930`
- **12h**: `5pm`, `10am`, `5:30pm`; `17pm` is kept as 17:00
- **24h**: `17:30`, `9:30`
- **Ranges**: `2030-0120`, `20:30-01:20`, `8pm-2am`, `from 2030 to 0120`, `20:30 to 01:20`;
  an end at or before the start rolls over to the next day
- **Durations**: `for 2h`, `for 45m`, `for 1h30m`, `for 1h30`, `for 90min`, `for 2 hours`,
  or a duration with a unit right after a time (`14:30 45m`)

### Quick Calendar Selection (`-<calendar>`)
```bash
c -work gym workout                 # adds to "work"
c -sport soccer practice tomorrow at 7pm
c add -work gym workout
```
The calendar is matched case-insensitively by id, then name (spaces may be `-`/`_`), then
an id or name prefix of at least two letters. Unknown names are not intercepted.

### Flag-Driven Creation (`add`)
```bash
rescal add [OPTIONS] <TITLE...>
```
| Flag | Meaning |
| --- | --- |
| `-d, --date <DATE>` | `YYYY-MM-DD` or relative (`tomorrow`, `next fri`); default today |
| `-t, --time <TIME>` | Start time (`14:00`, `2pm`, `1730`, `17`) or range (`9-11`, `20:30-01:00`); default now |
| `--dur, --duration <DURATION>` | `30m`, `1h`, `1h30m`; default `1h` |
| `--all-day` | All-day event |
| `-c, --calendar <CALENDAR>` | Calendar id or name; default `default_calendar` |
| `-l, --location <TEXT>` | Location |
| `-m, --description <TEXT>` | Notes |

Without any flag, `add` behaves like natural-language creation.

```bash
rescal add Architecture Review -d 2026-09-08 -t 14:00 --dur 1h
rescal add Sprint Planning -t 10:00 --dur 45m -c work
rescal add Holiday -d 2026-12-24 --all-day
```

Unknown calendars and read-only calendars are rejected with an error.

---

## 4. Copy & Delete

```bash
rescal copy <UID> [-d <DATE>] [-t <TIME>] [-c <CALENDAR>]
rescal delete <UID> [-c <CALENDAR>]
```
A unique UID prefix is enough (ambiguous prefixes are rejected). `copy` keeps duration,
location, notes and alarms and gives the copy a new UID.

```bash
rescal copy 3fa85f64 -d tomorrow
rescal copy 3fa85f64 -d next mon -t 10 -c work
rescal delete 3fa85f64
```

Changes to remote calendars are uploaded right away. When offline, the command still
succeeds locally and reports that the change will sync later.

---

## 5. Accounts: Login & Logout

### `rescal login`
Without arguments, asks which provider to connect.

#### Google Calendar
```bash
rescal login google
rescal login google --client-id 123456789.apps.googleusercontent.com
rescal login --client-id 123456789.apps.googleusercontent.com --client-secret GOCSPX-dummy
```
OAuth 2.0 loopback flow with PKCE: your browser opens Google's consent screen and the
login finishes automatically; the URL is printed too (SSH). The listener is bound to
`127.0.0.1` on an OS-assigned port, accepts one connection and times out after 120 seconds.
The Client ID and secret of **your own** Desktop-app OAuth client come from the flags,
`$GOOGLE_CLIENT_ID` / `$GOOGLE_CLIENT_SECRET` (or the `RESCAL_`-prefixed variants), or a
prompt (Enter keeps stored values; a new Client ID requires its matching secret).

#### CalDAV
```bash
rescal login caldav https://cloud.example.com -u alex
rescal login caldav dav.example.com -u alex --name home
pass show dav | rescal login caldav dav.example.com -u alex --password-stdin
```
| Option | Meaning |
| --- | --- |
| `<URL>` | Server root, principal, calendar home, or a single calendar (`https://` assumed) |
| `-u, --user` | Username (prompted if missing) |
| `--name` | Account id in `config.toml` (default: derived from the host name) |
| `--password-stdin` | Read the password from stdin |

The password can also come from `$RESCAL_CALDAV_PASSWORD`; otherwise it is prompted
without echo. Calendars are discovered (RFC 6764) and registered; nothing is stored if the
login fails. Logging in again with the same URL and user updates the password.
A warning is printed for plain `http://` URLs that are not on localhost.

Both logins finish with an initial sync.

### `rescal logout`
```bash
rescal logout                     # all stored credentials
rescal logout google
rescal logout caldav              # every CalDAV account
rescal logout caldav home         # one account
rescal logout --remove            # also delete ALL local event files (asks y/N)
rescal logout --remove --yes
```
- Credentials only; `.ics` files, `config.toml` and the calendar list stay. Running it
  again prints a "not logged in" message.
- `--remove` deletes every `.ics` file in every calendar **and the sync state**, after a
  confirmation (declining aborts everything, credentials included). It never deletes
  remote data: events are removed remotely only by an explicit delete.

---

## 6. Synchronization

```bash
rescal sync        # also: rescal reload, rescal -r, rescal --reload
```
Refreshes each account's calendar list (new remote calendars appear automatically), then
reconciles every remote calendar two-way:

- **Pull**: events created or changed remotely are written locally.
- **Push**: events created, edited (e.g. moved with `Shift+J`), or deleted locally are sent.
- **Deletions** propagate in both directions.
- **Conflicts** (changed on both sides) keep the version with the newer `LAST-MODIFIED`.
- **Read-only** calendars are only pulled.

Each calendar prints a summary such as `↓2 ↑1 ✗1`. The command exits with an error if any
calendar failed (for example `credentials expired — run 'rescal login google' again`).

---

## 7. Interactive Mode

```bash
rescal
```
See [KEYBINDINGS.md](KEYBINDINGS.md).

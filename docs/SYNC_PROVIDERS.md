# Sync Providers Specification

`rescal` synchronizes local `.ics` calendars two-way with remote providers. Sync never runs
on the TUI render thread and never blocks headless reads; all local features keep working
offline.

---

## 1. How Sync Works

Every remote calendar maps to one local calendar directory
(`$XDG_DATA_HOME/rescal/calendars/<id>/`).

- **After every local change** (CLI add/copy/delete, TUI edit, move, resize, paste,
  delete) rescal uploads that calendar's pending changes immediately — from the TUI on a
  background thread. When offline, the change stays local and is uploaded by the next sync.
- **A full sync** (`rescal sync`, `r`/`s` in the TUI, and on TUI start-up when
  `sync_on_startup = true`) first refreshes each account's calendar list, then reconciles
  every calendar in both directions.
- **Change detection** uses per-calendar sync state (see
  [STORAGE_SPEC.md](STORAGE_SPEC.md) §4): local edits are detected by content
  fingerprint, remote edits by ETag, deletions on either side by absence. Clocks only matter
  for true conflicts (both sides changed), where the newer `LAST-MODIFIED` wins.
- **Writes are conditional** where the server supports it (`If-Match` /
  `If-None-Match`), so a change made elsewhere since the last sync is never silently
  overwritten; it is reconciled on the next full sync.
- **Read-only calendars** (holiday calendars, calendars shared with you read-only) are
  only downloaded; rescal refuses to edit them.
- Only one sync runs at a time (`$XDG_STATE_HOME/rescal/sync.lock`), even across a CLI
  command and a running TUI.

---

## 2. CalDAV (self-hosted and other servers)

Works with any CalDAV server (RFC 4791): Nextcloud, Radicale, Baïkal, SOGo, DAViCal,
Stalwart, mailbox.org, Fastmail, iCloud, and others.

### Connecting an account

```bash
rescal login caldav <URL> -u <username>
```

1. rescal asks for the password without echo (or reads `--password-stdin` /
   `$RESCAL_CALDAV_PASSWORD`). Prefer an **app password** if your server supports one.
2. It discovers your calendars (RFC 6764): it tries the URL you gave, then
   `<server>/.well-known/caldav`, follows `current-user-principal` → `calendar-home-set`,
   and lists every collection that holds events (task-only lists are skipped). If the URL
   is a single calendar, only that calendar is added.
3. On success only, the password is stored in `caldav_credentials.json` (`0600`) and the
   account and calendars are added to `config.toml`:

```toml
[[caldav]]
id = "cloud-example-com"           # --name overrides this
url = "https://cloud.example.com"
username = "alex"

[[calendars]]
id = "personal"
name = "Personal"                  # the calendar's display name on the server
color = "#0082c9"                  # the server's calendar color, if any
type = "caldav"
url = "https://cloud.example.com/remote.php/dav/calendars/alex/personal/"
account = "cloud-example-com"
read_only = false                  # from the server's privileges
```

Calendars created on the server later are added automatically on the next sync. To stop
syncing one, delete its `[[calendars]]` entry (and directory, if you want).

### Server URLs

| Server | URL |
| --- | --- |
| Nextcloud / ownCloud | `https://cloud.example.com` or `https://cloud.example.com/remote.php/dav` |
| Radicale | `https://dav.example.com` or `https://dav.example.com/<user>/` |
| Baïkal | `https://dav.example.com/dav.php` |
| SOGo | `https://mail.example.com/SOGo/dav` |
| DAViCal | `https://dav.example.com/caldav.php` |
| Fastmail | `https://caldav.fastmail.com` |
| iCloud | `https://caldav.icloud.com` (app-specific password required) |

If discovery fails, give the URL of the calendar home or a single calendar directly.

### Security notes

- Authentication is HTTP Basic, sent only over the connection to the server you logged
  in to (redirects to another host never receive it). Use HTTPS; rescal warns about plain
  `http://` URLs that are not on localhost.
- TLS certificates are verified against the operating system's trust store. For a
  self-signed or private-CA server, trust the CA system-wide, e.g. on Fedora:
  `sudo cp ca.pem /etc/pki/ca-trust/source/anchors/ && sudo update-ca-trust`.
- A rejected password during sync reports
  `CalDAV credentials expired or were revoked. Run 'rescal login caldav <URL>' again.`

### What is synchronized

Full iCalendar objects: title, times (with time zones), location, description, recurrence
rules, exceptions (`EXDATE`) and modified occurrences (`RECURRENCE-ID`), status — and every
property rescal does not interpret (alarms, attendees, categories, …), which is preserved
untouched when you edit an event in rescal.

---

## 3. Google Calendar

rescal authenticates with the OAuth 2.0 **loopback flow** (RFC 8252) with **PKCE**
(RFC 7636). `rescal login google` opens your browser to Google's consent screen and
finishes automatically when you approve; the URL is printed too, for SSH sessions. The
older out-of-band copy/paste flow was retired by Google and is not used.

### Setup: your own OAuth client

Each user creates their own Google Cloud OAuth client, so credentials and quota stay under
your control and **no secret is ever bundled with rescal**. Google requires the client
secret on the token exchange even for installed apps; PKCE is layered on top.

1. Open the [Google Cloud Console](https://console.cloud.google.com/) and create (or pick)
   a project.
2. **APIs & Services → Library** → **Google Calendar API** → **Enable**.
3. **APIs & Services → OAuth consent screen**: choose **External**, fill in the app name
   and your support email, add the scope `https://www.googleapis.com/auth/calendar`, and add
   your account under **Test users** while in *Testing*.
4. **APIs & Services → Credentials → Create credentials → OAuth client ID**, application
   type **Desktop app** (only Desktop clients may redirect to `127.0.0.1` on any port).
   Copy the **Client ID** and **Client secret**.
5. Run `rescal login google` and enter them (Enter keeps stored values; a new Client ID
   requires its matching secret). Non-interactive alternatives, highest priority first:
   `--client-id` / `--client-secret`; `$GOOGLE_CLIENT_ID` / `$RESCAL_GOOGLE_CLIENT_ID` and
   `$GOOGLE_CLIENT_SECRET` / `$RESCAL_GOOGLE_CLIENT_SECRET`; a `[google] client_id` in
   `config.toml` (the secret is prompted).

### Testing vs. Production (the 7-day refresh token trap)

With the consent screen's **Publishing status** left as **Testing**, Google expires the
refresh token after **7 days**. For a personal tool, set it to **In production** — this
does **not** require Google's app verification for personal use; the only cost is a
one-time "Google hasn't verified this app" warning to click through when logging in.

### What is synchronized

Events within **180 days back and 365 days ahead** are listed on each sync (older and
farther events you already have stay untouched). Recurring series arrive as individual
occurrences, so each can be moved or edited on its own. Title, times, all-day flag,
location and description are synchronized. Calendars where your role is *reader* are
read-only. All calendars of the account are registered automatically; the primary one
becomes the default calendar on first login.

### Token lifecycle

Access tokens are refreshed silently with the stored refresh token; a `401` triggers one
refresh and retry. A revoked or expired refresh token (`invalid_grant`) is reported as
`Google Calendar credentials expired or were revoked. Run 'rescal login google' again.`
— rescal never opens a browser on its own.

### Upgrading from older rescal versions

- The legacy `google_tokens.json` (copy/paste login) is migrated automatically into
  `config.toml` + `google_credentials.json` and then removed.
- Event files downloaded by rescal < 0.2 (named after Google event IDs, no sync state) are
  matched to their Google events on the first sync and adopted without re-uploading;
  a leftover `pending_deletions.json` queue is flushed once and removed.

---

## 4. Credentials & Logout

| Provider | Stored where | Content |
| --- | --- | --- |
| Google | `$XDG_DATA_HOME/rescal/google_credentials.json` (`0600`) | client secret, refresh + access token |
| CalDAV | `$XDG_DATA_HOME/rescal/caldav_credentials.json` (`0600`) | password per account |

Credentials are never written to `config.toml`, printed, or logged. `rescal logout`
removes them (all, or `google` / `caldav [ACCOUNT]`); events and configuration stay.
`rescal logout --remove` also deletes all local events and sync state, but never anything
on a server. An optional system-keyring backend is tracked in TASKS.md.

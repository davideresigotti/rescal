# Sync Providers Specification

`calres` provides two-way calendar synchronization with remote providers, completely decoupled from the local TUI and CLI rendering loops.

---

## 1. Local-First Architecture

All events are stored locally in standard RFC 5545 `.ics` files under `$XDG_DATA_HOME/calres/calendars/<calendar_id>/`.
The sync engine operates as an asynchronous background worker that reconciles local files with remote endpoints.

---

## 2. CalDAV Provider

Supports generic CalDAV servers, Nextcloud, Fastmail, and Radicale.

### Configuration (`config.toml`)
```toml
[[calendars]]
id = "personal"
name = "Personal"
type = "caldav"
url = "https://nextcloud.example.com/remote.php/dav/calendars/user/personal/"
user = "alice"
auth_service = "calres_nextcloud" # secret stored via keyring or command
color = "blue"
read_only = false
```

---

## 3. Google Calendar Provider

Supports Google Calendar via OAuth2 Device Authorization flow.

### Configuration (`config.toml`)
```toml
[[calendars]]
id = "work"
name = "Work"
type = "google"
calendar_id = "user@example.com"
client_id = "YOUR_CLIENT_ID"
auth_service = "calres_google_oauth"
color = "green"
read_only = false
```

---

## 4. Secret Storage & Credentials

Credentials and OAuth refresh tokens are **never** stored in plain text in `config.toml`.
Supported secret backends:
1. System Keyring (via FreeDesktop Secret Service / DBus on Linux).
2. Custom Command Hook (e.g., `pass`, `gopass`, `rbw`, `1password-cli`).

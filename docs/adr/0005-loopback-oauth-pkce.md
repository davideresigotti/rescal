# ADR 0005: Browser-Based OAuth via Loopback + PKCE

## Status
Accepted. The HTTP transport (`curl` subprocess) and the credential-file handling were
superseded by ADR 0006 (native `ureq` client, `sync/secrets.rs`); the login flow itself is unchanged.

## Context
The previous `rescal login` used Google's out-of-band (OOB) OAuth flow
(`urn:ietf:wg:oauth:2.0:oob`): the user opened a URL, copied the authorization code shown by
Google, and pasted it back into the terminal. This flow is slow, error-prone, and was removed
project-wide by Google in 2022, so it can no longer be relied upon.

A replacement must let a single-user, offline-first CLI obtain and renew a Google Calendar
access token without manual code handling, while keeping secrets out of `config.toml` and
without adding an async runtime or a heavyweight HTTP client.

## Decision
Adopt the OAuth 2.0 **loopback redirect** flow (RFC 8252) with **PKCE** (RFC 7636):

- `rescal login` opens the system default browser to Google's consent screen and, in parallel,
  binds a one-shot HTTP listener to `127.0.0.1:0` (OS-assigned ephemeral port, loopback only).
- The authorization request always includes a `code_challenge` (`S256`) and a random `state`
  value. The `state` is validated on the callback before any token exchange; a mismatch aborts.
- The listener accepts exactly one connection, then stops, and self-terminates after a 120
  second timeout so it is never left listening.
- The returned authorization code is exchanged for an access/refresh token pair via the
  existing `curl` subprocess pattern, and the browser is only ever opened by an explicit
  `rescal login` — background sync refreshes silently.
- Each user supplies their own Google Cloud **Desktop app** OAuth client; `rescal` bundles no
  client ID or secret (AGENTS.md §1.3). The values come from `--client-id` /
  `$GOOGLE_CLIENT_ID` / the `[google]` config table and `$GOOGLE_CLIENT_SECRET`, or are prompted
  once when missing. Google requires the client secret on the token exchange even for installed
  apps (`invalid_request: client_secret is missing`), with PKCE layered on top.
- The client secret, refresh token, and cached access token (when present) are stored in
  `$XDG_DATA_HOME/rescal/google_credentials.json` with `0600` permissions; only the non-secret
  client ID lives in `config.toml`.
- Existing users are upgraded transparently: on first use, `rescal` reads the legacy
  `google_tokens.json` (which already held the client ID, client secret, and refresh token) and
  seeds the new config table and credentials file, so no re-entry is required. Once migration
  succeeds the legacy file is removed.

New dependencies: `sha2` and `base64` for the PKCE challenge, and `webbrowser` to launch the
consent URL (it honours `$BROWSER`, which matters for tmux/SSH users).

## Consequences
- **Positive**:
  - Login is a single browser approval with no copy/paste, matching modern Google OAuth
    requirements.
  - Secrets never touch `config.toml` or the logs; the listener is loopback-only and ephemeral.
  - No async runtime or HTTP client crate is introduced; token requests reuse `curl`.
- **Negative**:
  - A custom override client must be created as a **Desktop app** type (documented in
    `docs/SYNC_PROVIDERS.md`); a Web-application client will not accept the loopback redirect.
    The built-in client is already registered as a Desktop app, so ordinary users are unaffected.
  - The browser round-trip itself cannot be unit tested; only the pure PKCE/URL/query pieces
    and the real callback listener are covered by automated tests.

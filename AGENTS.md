# AGENTS.md — rescal

Agent instructions for this repository. Read this file fully before proposing or making changes, then consult [ARCHITECTURE.md](ARCHITECTURE.md) for system architecture, data flows, and module structure, and `TASKS.md` (local backlog, if present) for what to work on right now. If something is ambiguous or conflicts with user requirements, ask the user instead of guessing.

---

## 1. Rules of Engagement

1. **Zero Guessing**
   If requirements, CLI syntax, keybindings, config schema, or user intent are underspecified or ambiguous, ask the user for clarification before implementing. This holds even mid-task: if a task in TASKS.md turns out to be more ambiguous once you're inside it than it looked from outside, stop and ask rather than picking an interpretation.

2. **Work from TASKS.md, one task at a time**
   TASKS.md tracks what to build next. Work the task marked 🔵 Active. Do not start anything from its "Backlog" section on your own initiative — even if it looks small, easy, or related to code you're already touching. That section exists specifically to hold ideas that need explicit user approval before work begins. When a task is finished, verified, and documented, update its status in TASKS.md as described there.

3. **Zero Secrets & Private Data Policy (MANDATORY)**
   - **Never** commit or push secrets: passwords (including CalDAV app passwords), OAuth client secrets, OAuth authorization codes, OAuth access/refresh tokens, PKCE code verifiers, API keys, or any other authentication credential.
   - **Never** commit or push private user data: personal email addresses, private calendar URLs or account IDs, private contact details, personal nicknames, or real user calendar `.ics` payloads.
   - **Synthetic examples only**: in all tests, documentation, and CLI examples, exclusively use RFC 2606 reserved domains (`user@example.com`, `example.com`), generic dummy identifiers, and neutral event titles (`Team Standup`, `Hangout with Alex`).
   - The OAuth client **ID** is not itself a secret — it's visible in the browser's address bar during every login — and may live in `config.toml`. The client **secret**, and anything obtained after login (authorization code, access token, refresh token), must never touch `config.toml`, a log file, or a commit. See §3.5 (Secret Protection) for where they do go.
   - Each user supplies their own Google Cloud OAuth client: `rescal` must never ship or commit a bundled client secret. There is no exception to this rule.
   - **Strict pre-commit review**: always inspect staged changes (`git diff --staged` / `git status`) to guarantee zero credentials, tokens, or personal identifiers are staged.

4. **Atomic Documentation Contract**
   Every new feature, CLI flag, view modification, or behavioral change must include corresponding updates to `README.md` and the living documentation suite under `docs/` in the same commit. Code and CLI examples in documentation must be verified and syntactically correct. When a task in TASKS.md lists specific docs to update, treat that list as a minimum, not a ceiling.

5. **Architectural Decision Records (ADRs)**
   Any pivot in storage formats, synchronization protocols, or core UI paradigms requires a new ADR in `docs/adr/`. Replacing the OAuth consent mechanism (TASK-001, ADR 0005) or the sync engine / adding a provider (TASK-005, ADR 0006) are synchronization-protocol changes and need one.

6. **Code Quality & Review**
   Maintain existing docstrings and comments. Do not commit dead code, scratch files, commented-out previous implementations, or unmanaged test artifacts.

---

## 2. Build, Test & Lint Commands

Run these before presenting or committing changes:

```bash
# Typecheck and compilation check
cargo check

# Run full test suite (unit + integration tests)
cargo test

# Strict lint check (must pass with zero warnings)
cargo clippy -- -D warnings

# Optimized release build
cargo build --release

# Benchmark / verify headless CLI startup latency (<10ms)
/usr/bin/time -v target/release/rescal -t
```

**Testing sync providers**: never call real servers from tests. `tests/common/mod.rs` provides an in-process HTTP server with a fake CalDAV server and the Google tests build a fake Calendar API + token endpoint; exercise providers and the sync engine through them (`tests/caldav_sync.rs`, `tests/google_sync.rs`), using `Paths::under(<temp dir>)` instead of mutating XDG environment variables.

**Testing anything that touches Google login**: the end-to-end browser round-trip cannot be unit tested — it needs a real browser and a real Google account clicking "Allow." That's a reason to isolate the untestable part, not a reason to skip testing:
- Unit-test the pure pieces in isolation: PKCE `code_verifier`/`code_challenge` generation, the authorization-URL builder, and the callback query-string parser all take and return plain values, with no network or browser involved.
- Integration-test the local callback listener directly: open a real TCP connection to it in the test and send a canned `GET /?state=...&code=... HTTP/1.1` request, then assert on what it extracts. This exercises the real networking code without touching Google.
- The one thing that can only be checked by hand is whether the browser actually opens and a real consent screen round-trip completes end to end. Call this out explicitly as a manual verification step wherever a task depends on it (see TASKS.md TASK-001).

---

## 3. Hard Coding Constraints & Invariants

1. **Rust (Latest Stable)**
   Single static binary. Minimal dependency bloat. No interpreted-language wrappers or heavy runtimes. Every new dependency must earn its place — see §3.10.

2. **Zero Unwrapped Panics**
   Use `anyhow` for top-level application error context and `thiserror` for structured domain errors (`CalendarError` in `src/error.rs`). **Never** call `.unwrap()` or `.expect()` on user input, disk operations, network payloads, or anything that touched a browser, a socket, or Google's servers.

3. **Dual Execution Paths (Headless vs. TUI)**
   - **Headless CLI path**: commands like `c -t`, `c -w`, `c -work`, `c calendars`, `c sync`, `c login`, `c logout`, or `c "event..."` must **never** enter raw terminal mode or initialize `crossterm` alternate screens. Keep startup latency under 10ms for the fast read paths (`c -t`, `c -w`); `c login` and `c sync` are exempt from the 10ms budget since they wait on the user, the browser or the network, but it must never block the TUI or any other headless command running elsewhere.
   - **TUI path**: built with `ratatui` + `crossterm`. Only compute layouts on resize or state change; do not clone large event lists per render frame. Cleanly restore terminal state on exit or error.

4. **Strict XDG Base Directory Compliance**
   - Configuration: `$XDG_CONFIG_HOME/rescal/config.toml` (default: `~/.config/rescal/config.toml`).
   - Data & calendars: `$XDG_DATA_HOME/rescal/calendars/<cal_id>/*.ics` (default: `~/.local/share/rescal/calendars/`).
   - Cache: `$XDG_CACHE_HOME/rescal/` (default: `~/.cache/rescal/`).
   - State & logs: `$XDG_STATE_HOME/rescal/` (default: `~/.local/state/rescal/`).
   - **Never** write unmanaged files or dotfiles directly into `$HOME`.

5. **Secret Protection**
   - Passwords, OAuth client secrets, and OAuth tokens must **never** be stored in plain text in `config.toml`.
   - Store them either in the system secret service (`keyring-rs` / `secret-service`) or in a token file under `$XDG_DATA_HOME/rescal/` with `0600` permissions.
   - This applies equally to the OAuth `client_secret`, the `refresh_token`, any cached `access_token`, and CalDAV passwords. All of them go through `src/sync/secrets.rs` (`0600` files, see ARCHITECTURE.md §3) — never into `config.toml`, never into a log, never into a child process's arguments.
   - For the current implementation, see ARCHITECTURE.md §3 for which of the two storage options (keyring vs. file) is actually used and why — this file states the invariant, ARCHITECTURE.md states the current concrete choice.

6. **Global State Consistency Across Views**
   The application state (`App` in `src/tui/app.rs`) owns a single canonical `selected_date: NaiveDate` (and active event ID). Views do not own disconnected date state. Switching between Day (`1`), Week (`2`), Month (`3`), and Year (`4`) must always preserve the exact same selected day.

7. **Offline-First Local Storage**
   Single source of truth is the local directory of standard RFC 5545 `.ics` files. Local operations (reading, adding, shifting, resizing, deleting) must function with zero network dependency. Being logged out of Google, or offline, must never prevent local-only use.

8. **Decoupled & Non-Blocking Remote Sync**
   Two-way background synchronization with remote providers (Google Calendar) must never block the TUI rendering loop or headless CLI reads. Background sync operations run on worker threads and communicate via `std::sync::mpsc`.

9. **OAuth Loopback Login Constraints** *(see ARCHITECTURE.md Flow 5 and TASKS.md TASK-001)*
   - The local callback listener binds **only** to the loopback interface (`127.0.0.1`) — **never** `0.0.0.0` or any externally reachable address.
   - Bind to an OS-assigned ephemeral port (`127.0.0.1:0`), never a fixed hardcoded port, to avoid clashing with anything else already running on the machine.
   - The listener accepts **exactly one** connection, then stops. It must not remain listening after the login attempt succeeds, fails, or times out.
   - Enforce a hard timeout (120 seconds) while waiting for the browser to redirect back. Never block indefinitely.
   - Always send PKCE (`code_challenge_method=S256`) with the authorization request, and validate the returned `state` parameter matches exactly what was sent before doing anything else with the response. A mismatch is an abort, not a warning.
   - Never write the authorization code, access token, or refresh token to stdout, stderr, or any log file. Success/failure messages describe the outcome, never the credential.

10. **Dependency Policy**
    Prefer the standard library and the dependencies already in `Cargo.toml` over adding new ones. When a new dependency is genuinely the simplest correct option (ARCHITECTURE.md §3 lists every dependency and why it is there), it must be small, single-purpose, pure Rust where possible, and actively maintained — not a framework, and not something that pulls in an async runtime the rest of the codebase doesn't use. Record any new dependency and its justification in ARCHITECTURE.md's dependency list in the same commit that adds it.

---

*For system architecture, data flows, and module structure, see [ARCHITECTURE.md](ARCHITECTURE.md).*

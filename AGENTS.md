# AGENTS.md — rescal

Agent instructions for this repository. Read fully before proposing or making changes.
If something is ambiguous or conflicts with user requirements, ask the user instead of guessing.

For system architecture, data flows, and module structure, consult [ARCHITECTURE.md](ARCHITECTURE.md).

---

## 1. Rules of Engagement

1. **Zero Guessing**:
   - If requirements, CLI syntax, keybindings, or user intent are underspecified or ambiguous, ask the user for clarification before implementing.
2. **Zero Secrets & Private Data Policy (MANDATORY)**:
   - **NEVER** commit or push secrets: Passwords, OAuth client secrets, OAuth access/refresh tokens, API keys, private tokens, or authentication credentials must never be committed to git or pushed to remote repositories under any circumstances.
   - **NEVER** commit or push private user data: Personal email addresses, private calendar URLs or account IDs, private contact details, personal nicknames, or real user calendar `.ics` payloads must never be added to code, test fixtures, documentation, or commit messages.
   - **Synthetic Examples Only**: In all tests, documentation, and CLI examples, exclusively use RFC 2606 reserved domains (`user@example.com`, `example.com`), generic dummy identifiers, and neutral event titles (`Team Standup`, `Hangout with Alex`).
   - **Strict Pre-Commit Review**: Always inspect staged changes (`git diff --staged` / `git status`) to guarantee zero credentials, tokens, or personal identifiers are staged.
3. **Atomic Documentation Contract**:
   - Every new feature, CLI flag, view modification, or behavioral change must include corresponding updates to `README.md` and the living documentation suite under `docs/` within the same commit.
   - Code and CLI examples in documentation must be verified and syntactically correct.
4. **Architectural Decision Records (ADRs)**:
   - Any pivot in storage formats, synchronization protocols, or core UI paradigms requires a new ADR in `docs/adr/`.
5. **Code Quality & Review**:
   - Maintain existing docstrings and comments.
   - Do not commit dead code, scratch files, or unmanaged test artifacts.

---

## 2. Build, Test & Lint Commands

Run these verification commands before presenting or committing changes:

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

---

## 3. Hard Coding Constraints & Invariants

1. **Rust (Latest Stable)**:
   - Single static binary.
   - Minimal dependency bloat. No interpreted-language wrappers or heavy runtimes.
2. **Zero Unwrapped Panics**:
   - Use `anyhow` for top-level application error context and `thiserror` for structured domain errors (`CalendarError` in `src/error.rs`).
   - **Never** call `.unwrap()` or `.expect()` on user input, disk operations, or network payloads. Handle all errors gracefully with `?`, `match`, or fallback defaults.
3. **Dual Execution Paths (Headless vs. TUI)**:
   - **Headless CLI Path**: Commands like `c -t`, `c -w`, `c -work`, or `c "event..."` must **never** enter raw terminal mode or initialize `crossterm` alternate screens. Keep startup latency under 10ms.
   - **TUI Path**: Built with `ratatui` + `crossterm`. Only compute layouts on resize or state change; do not clone large event lists per render frame. Cleanly restore terminal state on exit or error.
4. **Strict XDG Base Directory Compliance**:
   - Configuration: `$XDG_CONFIG_HOME/rescal/config.toml` (default: `~/.config/rescal/config.toml`).
   - Data & Calendars: `$XDG_DATA_HOME/rescal/calendars/<cal_id>/*.ics` (default: `~/.local/share/rescal/calendars/`).
   - Cache: `$XDG_CACHE_HOME/rescal/` (default: `~/.cache/rescal/`).
   - State & Logs: `$XDG_STATE_HOME/rescal/` (default: `~/.local/state/rescal/`).
   - **Never** write unmanaged files or dotfiles directly into `$HOME`.
5. **Secret Protection**:
   - Passwords, OAuth tokens, and client secrets must **never** be stored in plain text in `config.toml`.
   - Store credentials in the system secret service (`keyring-rs`, `secret-service`, or token files in `$XDG_DATA_HOME/rescal/` with `0600` permissions).
6. **Global State Consistency Across Views**:
   - The application state (`App` in `src/tui/app.rs`) owns a single canonical `selected_date: NaiveDate` (and active event ID).
   - Views do not own disconnected date state. Switching between Day (`1`), Week (`2`), Month (`3`), and Year (`4`) must always preserve the exact same selected day.
7. **Offline-First Local Storage**:
   - Single source of truth is the local directory of standard RFC 5545 `.ics` files.
   - Local operations (reading, adding, shifting, resizing, deleting) must function with zero network dependency.
8. **Decoupled & Non-Blocking Remote Sync**:
   - Two-way background synchronization with remote providers (Google Calendar, CalDAV/Radicale) must never block the TUI rendering loop or headless CLI reads.
   - Background sync operations run on worker threads and communicate via `std::sync::mpsc`.

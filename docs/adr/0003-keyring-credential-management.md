# ADR 0003: Keyring & Secret Service Credential Management

## Status
Partially superseded: the "no secrets in `config.toml`" rule stands, but credentials are
stored in `0600` files under `$XDG_DATA_HOME/rescal/` (ADR 0005, ADR 0006) because a D-Bus
secret service is often unavailable on headless and minimal setups. Optional keyring
support is tracked in TASKS.md.

## Context
Remote calendar synchronization with remote providers (e.g. Google Calendar) requires storing sensitive authentication tokens, refresh tokens, or OAuth credentials. Storing credentials as plaintext inside `config.toml` is a severe security vulnerability.

## Decision
Enforce zero plaintext secrets in `config.toml`:
- Delegate secret retrieval to the OS secret service (via Linux FreeDesktop Secret Service / DBus) or user-configured command hooks (e.g., `pass`, `gopass`, `rbw`).
- The configuration file only stores key identifiers (`auth_service = "..."`), never the raw token or password.

## Consequences
- **Positive**: Strict security hardening; protected credentials against accidental git commits or shoulder surfing.
- **Negative**: Requires system secret service daemon (e.g., `gnome-keyring`, `keepassxc`, or pass CLI) to be configured in headless or minimalist setups.

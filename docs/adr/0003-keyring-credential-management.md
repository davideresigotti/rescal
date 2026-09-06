# ADR 0003: Keyring & Secret Service Credential Management

## Status
Accepted

## Context
Remote calendar synchronization with CalDAV (e.g. Nextcloud, Fastmail) or Google Calendar requires storing sensitive authentication tokens, app passwords, or OAuth credentials. Storing credentials as plaintext inside `config.toml` is a severe security vulnerability.

## Decision
Enforce zero plaintext secrets in `config.toml`:
- Delegate secret retrieval to the OS secret service (via Linux FreeDesktop Secret Service / DBus) or user-configured command hooks (e.g., `pass`, `gopass`, `rbw`).
- The configuration file only stores key identifiers (`auth_service = "..."`), never the raw token or password.

## Consequences
- **Positive**: Strict security hardening; protected credentials against accidental git commits or shoulder surfing.
- **Negative**: Requires system secret service daemon (e.g., `gnome-keyring`, `keepassxc`, or pass CLI) to be configured in headless or minimalist setups.

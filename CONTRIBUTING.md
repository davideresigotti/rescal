# Contributing to rescal

Thank you for your interest in contributing to `rescal`! Bug reports, feature requests, documentation improvements, and pull requests are all welcome.

## Reporting Issues & Proposing Features

- Open an issue on GitHub with a clear title and description.
- For bugs, include your OS, terminal emulator, Rust version, and minimal steps to reproduce.
- For significant changes (storage format, sync protocol, or UI paradigm), please open an issue to discuss the approach first.

## Development Setup

`rescal` is written in Rust (stable toolchain). Clone the repository and run the checks before submitting a pull request:

```bash
# Typecheck and compile
cargo check

# Run unit and integration tests
cargo test

# Lint (must pass with zero warnings)
cargo clippy -- -D warnings

# Build optimized release binary
cargo build --release
```

## Guidelines

- **Offline-first storage**: Local RFC 5545 `.ics` files are the single source of truth. Local operations must work without network access.
- **Strict XDG compliance**: Configuration, data, cache, and state live under XDG base directories (`~/.config/rescal`, `~/.local/share/rescal`, `~/.cache/rescal`, `~/.local/state/rescal`). Never write unmanaged dotfiles directly into `$HOME`.
- **Error handling**: Avoid `.unwrap()` and `.expect()` on user input, disk operations, or network payloads. Use `anyhow` / `thiserror` and handle errors gracefully.
- **Privacy & secrets**: Never commit credentials, OAuth tokens, personal email addresses, private URLs, or real calendar `.ics` data. Use synthetic examples with RFC 2606 domains (`user@example.com`, `example.com`).
- **Keep docs in sync**: When adding or changing flags, keybindings, views, or behavior, update `README.md` and the relevant file under `docs/` in the same pull request.

## Licensing

By submitting a contribution to `rescal`, you agree that your contribution is dual-licensed under **MIT OR Apache-2.0**, as described in [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE).

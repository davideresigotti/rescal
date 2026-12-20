# ADR 0001: Rust & Ratatui for rescal

## Status
Accepted

## Context
A terminal calendar must fulfill two distinct user requirements:
1. Instantaneous CLI commands (`rescal -t`, `rescal "Dinner tomorrow at 8pm"`) with sub-10ms latency.
2. An interactive, smooth, keyboard-driven terminal user interface (TUI) running inside tmux/Neovim on Linux.

Interpreted language stacks (Python, Node) introduce runtime overhead, JIT/startup latency (>50-200ms), and complex packaging. C/C++ offers raw speed but lacks memory safety and modern UI ecosystem primitives.

## Decision
Implement `rescal` entirely in safe **Rust** using:
- **Rust (Stable)**: Compiles to a single, statically linked native binary without runtime dependencies.
- **Ratatui + Crossterm**: State-of-the-art terminal rendering engine providing immediate-mode rendering, robust diffing, and cross-terminal ANSI compatibility.
- **Clap (Derive)**: Highly optimized CLI parsing.

## Consequences
- **Positive**: Sub-10ms startup time for headless queries; rock-solid memory safety; zero unwrapped panics; high-density TUI widget capabilities.
- **Negative**: Compile times are longer than dynamic languages; UI layout and state logic require explicit architectural structuring.

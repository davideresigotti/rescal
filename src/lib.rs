//! rescal — offline-first terminal calendar (CLI + TUI) with Google Calendar
//! and CalDAV synchronization. See ARCHITECTURE.md for the module map.

pub mod cli;
pub mod config;
pub mod error;
pub mod paths;
pub mod store;
pub mod sync;
pub mod tui;

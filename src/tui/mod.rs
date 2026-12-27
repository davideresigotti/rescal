//! Interactive terminal UI (ratatui + crossterm).
//!
//! The terminal is always restored — on normal exit, on error, and on panic
//! (ratatui installs a panic hook that leaves raw mode and the alternate
//! screen before the panic message is printed).

pub mod app;
pub mod events;
pub mod form;
pub mod layout;
pub mod ui;
pub mod views;

use crate::store::Store;
use crate::sync;
use anyhow::{Context, Result};
use app::App;
use crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use crossterm::execute;
use std::time::Duration;

/// Input poll interval; also the spinner / status refresh rate.
const TICK: Duration = Duration::from_millis(100);

pub fn run(store: Store) -> Result<()> {
    let mut app = App::new(store);
    if !app.store.skipped.is_empty() {
        app.set_status(format!(
            "{} calendar file(s) could not be read (e.g. {})",
            app.store.skipped.len(),
            app.store.skipped[0].0
        ));
    }
    if app.store.config.sync_on_startup
        && app.has_remote_calendars()
        && sync::has_credentials(&app.store.paths)
    {
        app.request_sync();
    }

    let mut terminal = ratatui::try_init().context("Failed to initialize the terminal")?;
    execute!(std::io::stdout(), EnableMouseCapture).ok();
    let result = run_loop(&mut terminal, &mut app);
    execute!(std::io::stdout(), DisableMouseCapture).ok();
    ratatui::restore();
    result
}

fn run_loop(terminal: &mut ratatui::DefaultTerminal, app: &mut App) -> Result<()> {
    while app.running {
        let size = terminal.size()?;
        // Header + footer, the day columns' borders, and the all-day strip.
        let chrome = ui::CHROME_ROWS + 2 + views::timeline::ALL_DAY_ROWS;
        app.set_viewport_rows(size.height.saturating_sub(chrome));
        terminal
            .draw(|f| ui::render(f, app))
            .context("Failed to draw the TUI")?;
        events::handle_input(app, TICK)?;
        app.poll_sync();
    }
    Ok(())
}

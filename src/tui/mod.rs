pub mod app;
pub mod events;
pub mod layout;
pub mod ui;
pub mod views;

use app::App;
use events::handle_event;
use ui::render_ui;

use anyhow::{Context, Result};
use crossterm::{
    event::{DisableMouseCapture, EnableMouseCapture},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::io;
use std::time::Duration;

pub struct TuiApp;

impl TuiApp {
    pub fn run(mut app: App) -> Result<()> {
        enable_raw_mode().context("Failed to enable terminal raw mode")?;
        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen, EnableMouseCapture)
            .context("Failed to enter alternate screen")?;

        let backend = CrosstermBackend::new(stdout);
        let mut terminal = Terminal::new(backend).context("Failed to create terminal backend")?;
        terminal.clear().context("Failed to clear terminal")?;

        if let Ok(size) = terminal.size() {
            app.set_visible_timeline_height(size.height.saturating_sub(6));
        }

        let res = run_loop(&mut terminal, &mut app);

        // Always restore terminal state cleanly
        disable_raw_mode().ok();
        execute!(
            terminal.backend_mut(),
            LeaveAlternateScreen,
            DisableMouseCapture
        )
        .ok();
        terminal.show_cursor().ok();

        res
    }
}

fn run_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
) -> Result<()> {
    use chrono::Timelike;

    let mut needs_redraw = true;
    let mut last_minute = chrono::Local::now().minute();
    let mut had_status = app.status().is_some();

    while app.running {
        if let Ok(size) = terminal.size() {
            let timeline_h = size.height.saturating_sub(6);
            if timeline_h != app.visible_timeline_height {
                app.set_visible_timeline_height(timeline_h);
                needs_redraw = true;
            }
        }

        if needs_redraw {
            terminal
                .draw(|f| render_ui(f, app))
                .map_err(|e| anyhow::anyhow!("Failed to render TUI frame: {}", e))?;
            needs_redraw = false;
            had_status = app.status().is_some();
        }

        let tick_rate = if app.is_syncing {
            Duration::from_millis(100)
        } else {
            Duration::from_millis(250)
        };

        let prev_syncing = app.is_syncing;
        let prev_spinner = app.sync_spinner_idx;
        let got_event = handle_event(app, tick_rate)?;

        if got_event
            || app.is_syncing != prev_syncing
            || app.sync_spinner_idx != prev_spinner
        {
            needs_redraw = true;
        }

        let has_status = app.status().is_some();
        if has_status != had_status {
            needs_redraw = true;
        }

        let cur_minute = chrono::Local::now().minute();
        if cur_minute != last_minute {
            last_minute = cur_minute;
            needs_redraw = true;
        }
    }

    Ok(())
}

//! Keyboard and mouse handling (Vim-style, modal).

use super::app::{App, Modal, ViewMode};
use super::form::CALENDAR;
use crossterm::event::{
    self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEventKind,
};
use std::time::Duration;

/// Waits up to `timeout` for input and dispatches it.
pub fn handle_input(app: &mut App, timeout: Duration) -> anyhow::Result<()> {
    if event::poll(timeout)? {
        match event::read()? {
            Event::Key(key) if key.kind != KeyEventKind::Release => handle_key(app, key),
            Event::Mouse(mouse) => match mouse.kind {
                MouseEventKind::ScrollDown => app.scroll_down(2),
                MouseEventKind::ScrollUp => app.scroll_up(2),
                _ => {}
            },
            _ => {}
        }
    }
    Ok(())
}

pub fn handle_key(app: &mut App, key: KeyEvent) {
    match &mut app.modal {
        Modal::None => handle_normal(app, key),
        Modal::Help => {
            if matches!(key.code, KeyCode::Esc | KeyCode::Char('q' | '?')) {
                app.modal = Modal::None;
            }
        }
        Modal::ConfirmDelete { .. } => match key.code {
            KeyCode::Char('y') | KeyCode::Enter => app.confirm_delete(),
            KeyCode::Char('n') | KeyCode::Esc => app.modal = Modal::None,
            _ => {}
        },
        Modal::Search { query, selected } => match key.code {
            KeyCode::Esc => app.modal = Modal::None,
            KeyCode::Up => app.move_search_selection(-1),
            KeyCode::Down => app.move_search_selection(1),
            KeyCode::Enter => app.jump_to_search_result(),
            KeyCode::Backspace => {
                query.pop();
                *selected = 0;
            }
            KeyCode::Char(c) => {
                query.push(c);
                *selected = 0;
            }
            _ => {}
        },
        Modal::Form(form) => match key.code {
            KeyCode::Esc => app.modal = Modal::None,
            KeyCode::Enter => app.save_form(),
            KeyCode::Tab => form.next_field(),
            KeyCode::BackTab => form.prev_field(),
            KeyCode::Left | KeyCode::Right if form.active == CALENDAR => {
                let forward = key.code == KeyCode::Right;
                let writable: Vec<String> = app
                    .store
                    .config
                    .calendars
                    .iter()
                    .filter(|c| !c.read_only)
                    .map(|c| c.id.clone())
                    .collect();
                if let Modal::Form(form) = &mut app.modal
                    && !writable.is_empty()
                {
                    let pos = writable.iter().position(|id| *id == form.fields[CALENDAR]);
                    let next = match (pos, forward) {
                        (None, _) => 0,
                        (Some(i), true) => (i + 1) % writable.len(),
                        (Some(i), false) => (i + writable.len() - 1) % writable.len(),
                    };
                    form.fields[CALENDAR] = writable[next].clone();
                    form.pristine = true;
                    form.error = None;
                }
            }
            KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down => form.unpristine(),
            KeyCode::Backspace => form.backspace(),
            KeyCode::Char(c)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                form.type_char(c)
            }
            _ => {}
        },
    }
}

fn handle_yank(app: &mut App, key: KeyEvent) -> bool {
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => app.cancel_yank(),
        KeyCode::Char('p') | KeyCode::Enter => app.paste(),
        KeyCode::Char('j') | KeyCode::Down => app.move_yank_hours(1),
        KeyCode::Char('k') | KeyCode::Up => app.move_yank_hours(-1),
        KeyCode::Char('h') | KeyCode::Left => app.prev_day(),
        KeyCode::Char('l') | KeyCode::Right => app.next_day(),
        KeyCode::Char('w') => app.next_interval(),
        KeyCode::Char('b') => app.prev_interval(),
        KeyCode::Char('t') => {
            app.selected_date = chrono::Local::now().date_naive();
            app.auto_select();
        }
        _ => return false,
    }
    app.follow_yank_cursor();
    true
}

fn handle_normal(app: &mut App, key: KeyEvent) {
    if app.is_yank_mode() && handle_yank(app, key) {
        return;
    }
    let page = app.rows_per_hour() * 4;

    if key.modifiers.contains(KeyModifiers::CONTROL) {
        match key.code {
            KeyCode::Char('j') => app.resize_selected(15),
            KeyCode::Char('k') => app.resize_selected(-15),
            KeyCode::Char('d') => app.scroll_down(page),
            KeyCode::Char('u') => app.scroll_up(page),
            KeyCode::Char('e') => app.scroll_down(2),
            KeyCode::Char('y') => app.scroll_up(2),
            KeyCode::Char('c') => app.running = false,
            _ => {}
        }
        return;
    }

    if key.modifiers.contains(KeyModifiers::SHIFT) {
        match key.code {
            KeyCode::Char('J' | 'j') | KeyCode::Down => {
                app.shift_selected_minutes(15);
                return;
            }
            KeyCode::Char('K' | 'k') | KeyCode::Up => {
                app.shift_selected_minutes(-15);
                return;
            }
            KeyCode::Char('H' | 'h') | KeyCode::Left => {
                app.shift_selected_days(-1);
                return;
            }
            KeyCode::Char('L' | 'l') | KeyCode::Right => {
                app.shift_selected_days(1);
                return;
            }
            _ => {}
        }
    }

    let timeline = matches!(app.view, ViewMode::Day | ViewMode::Week);
    match key.code {
        KeyCode::Char('q') | KeyCode::Esc => app.running = false,
        KeyCode::Char('1') => app.switch_view(ViewMode::Day),
        KeyCode::Char('2') => app.switch_view(ViewMode::Week),
        KeyCode::Char('3') => app.switch_view(ViewMode::Month),
        KeyCode::Char('4') => app.switch_view(ViewMode::Year),

        KeyCode::Char('J') => app.shift_selected_minutes(15),
        KeyCode::Char('K') => app.shift_selected_minutes(-15),
        KeyCode::Char('H') => app.shift_selected_days(-1),
        KeyCode::Char('L') => app.shift_selected_days(1),

        KeyCode::Char('h') | KeyCode::Left => match app.view {
            ViewMode::Year => app.shift_months(-1),
            _ => app.prev_day(),
        },
        KeyCode::Char('l') | KeyCode::Right => match app.view {
            ViewMode::Year => app.shift_months(1),
            _ => app.next_day(),
        },
        KeyCode::Char('j') | KeyCode::Down => match app.view {
            ViewMode::Month => app.move_days(7),
            ViewMode::Year => app.shift_months(3),
            _ => app.select_next_event(),
        },
        KeyCode::Char('k') | KeyCode::Up => match app.view {
            ViewMode::Month => app.move_days(-7),
            ViewMode::Year => app.shift_months(-3),
            _ => app.select_prev_event(),
        },
        KeyCode::Char('w') => app.next_interval(),
        KeyCode::Char('b') => app.prev_interval(),
        KeyCode::Char('t') => app.jump_today(),
        KeyCode::PageDown => app.scroll_down(page),
        KeyCode::PageUp => app.scroll_up(page),
        KeyCode::Char('g') if timeline => app.select_edge_event(false),
        KeyCode::Char('G') if timeline => app.select_edge_event(true),
        KeyCode::Char('g') => app.jump_to_period_edge(false),
        KeyCode::Char('G') => app.jump_to_period_edge(true),
        KeyCode::Enter => match app.view {
            ViewMode::Month => app.switch_view(ViewMode::Week),
            ViewMode::Year => app.switch_view(ViewMode::Month),
            _ => {}
        },

        KeyCode::Char('a') => app.open_add_form(),
        KeyCode::Char('e') => app.open_edit_form(),
        KeyCode::Char('d' | 'c') => app.open_duplicate_form(),
        KeyCode::Char('x') | KeyCode::Delete => app.request_delete(),
        KeyCode::Char('y') => app.yank_selected(),
        KeyCode::Char('p') => app.paste(),
        KeyCode::Char('/') => app.open_search(),
        KeyCode::Char('?') => app.modal = Modal::Help,
        KeyCode::Char('r' | 's') => app.request_sync(),
        _ => {}
    }
}

use crate::tui::app::{App, ModalState, ViewMode};
use chrono::Datelike;
use crossterm::event::{self, Event as CrosstermEvent, KeyCode, KeyEvent, KeyModifiers};
use std::time::Duration;

pub enum AppEvent {
    Input(KeyEvent),
    Tick,
}

pub fn handle_event(app: &mut App, timeout: Duration) -> anyhow::Result<bool> {
    app.check_sync_status();
    let mut handled = false;
    if event::poll(timeout)? {
        match event::read()? {
            CrosstermEvent::Key(key) => {
                handle_key(app, key);
                handled = true;
            }
            CrosstermEvent::Mouse(mouse) => {
                handle_mouse(app, mouse);
                handled = true;
            }
            CrosstermEvent::Resize(_, _) => {
                handled = true;
            }
            _ => {}
        }
    }
    app.check_sync_status();
    Ok(handled)
}

/// Shift a `NaiveDate` by `delta_months` calendar months, clamping the day to the target month's length.
fn shift_months(date: chrono::NaiveDate, delta_months: i32) -> chrono::NaiveDate {
    let total = date.year() * 12 + (date.month() as i32 - 1) + delta_months;
    let year = total.div_euclid(12);
    let month = (total.rem_euclid(12) + 1) as u32;
    let max_day = crate::store::recurrence::days_in_month(year, month);
    let day = date.day().min(max_day);
    chrono::NaiveDate::from_ymd_opt(year, month, day).unwrap_or(date)
}

fn handle_mouse(app: &mut App, mouse: crossterm::event::MouseEvent) {
    use crossterm::event::MouseEventKind;
    match mouse.kind {
        MouseEventKind::ScrollDown => {
            app.scroll_down(2);
        }
        MouseEventKind::ScrollUp => {
            app.scroll_up(2);
        }
        _ => {}
    }
}

pub fn handle_key(app: &mut App, key: KeyEvent) {
    match &mut app.modal {
        ModalState::Help => match key.code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('?') => {
                app.modal = ModalState::None;
            }
            _ => {}
        },
        ModalState::DeleteConfirm { .. } => match key.code {
            KeyCode::Char('y') | KeyCode::Enter => {
                app.confirm_delete();
            }
            KeyCode::Char('n') | KeyCode::Esc => {
                app.modal = ModalState::None;
            }
            _ => {}
        },
        ModalState::Search {
            query,
            selected_index,
        } => match key.code {
            KeyCode::Esc => {
                app.modal = ModalState::None;
            }
            KeyCode::Up => {
                *selected_index = selected_index.saturating_sub(1);
            }
            KeyCode::Down => {
                let count = app.store.index.search(query).len();
                if count > 0 {
                    *selected_index = (*selected_index + 1).min(count - 1);
                } else {
                    *selected_index = 0;
                }
            }
            KeyCode::Enter => {
                let matches = app.store.index.search(query);

                if !matches.is_empty() {
                    let idx = (*selected_index).min(matches.len() - 1);
                    let target = matches[idx];
                    app.selected_date = target.start.date();
                    app.selected_event_uid = Some(target.uid.clone());
                    app.set_status(format!("Focused: \"{}\"", target.summary));
                    app.ensure_selected_event_visible();
                }
                app.modal = ModalState::None;
            }
            KeyCode::Backspace => {
                query.pop();
                *selected_index = 0;
            }
            KeyCode::Char(c) => {
                query.push(c);
                *selected_index = 0;
            }
            _ => {}
        },
        ModalState::AddEvent {
            title,
            date_str,
            time_str,
            end_time_str,
            duration_str,
            location_str,
            active_field,
            field_pristine,
        } => match key.code {
            KeyCode::Esc => {
                app.modal = ModalState::None;
            }
            KeyCode::Enter => {
                normalize_field_on_leave(*active_field, time_str, end_time_str, duration_str);
                app.save_add_modal();
            }
            KeyCode::Tab => {
                normalize_field_on_leave(*active_field, time_str, end_time_str, duration_str);
                *active_field = (*active_field + 1) % 6;
                *field_pristine = true;
            }
            KeyCode::BackTab => {
                normalize_field_on_leave(*active_field, time_str, end_time_str, duration_str);
                *active_field = if *active_field == 0 { 5 } else { *active_field - 1 };
                *field_pristine = true;
            }
            KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down => {
                *field_pristine = false;
            }
            KeyCode::Backspace => {
                let target = match active_field {
                    0 => title,
                    1 => date_str,
                    2 => time_str,
                    3 => end_time_str,
                    4 => duration_str,
                    _ => location_str,
                };
                if *field_pristine {
                    target.clear();
                    *field_pristine = false;
                } else {
                    target.pop();
                }
                sync_times_after_edit(*active_field, time_str, end_time_str, duration_str);
            }
            KeyCode::Char(c) => {
                let target = match active_field {
                    0 => title,
                    1 => date_str,
                    2 => time_str,
                    3 => end_time_str,
                    4 => duration_str,
                    _ => location_str,
                };
                if *field_pristine {
                    target.clear();
                    *field_pristine = false;
                }
                target.push(c);
                sync_times_after_edit(*active_field, time_str, end_time_str, duration_str);
            }
            _ => {}
        },
        ModalState::CopyEvent {
            title,
            date_str,
            time_str,
            end_time_str,
            duration_str,
            location_str,
            active_field,
            field_pristine,
            ..
        }
        | ModalState::DuplicateEvent {
            title,
            date_str,
            time_str,
            end_time_str,
            duration_str,
            location_str,
            active_field,
            field_pristine,
            ..
        } => match key.code {
            KeyCode::Esc => {
                app.modal = ModalState::None;
            }
            KeyCode::Enter => {
                normalize_field_on_leave(*active_field, time_str, end_time_str, duration_str);
                app.save_duplicate_modal();
            }
            KeyCode::Tab => {
                normalize_field_on_leave(*active_field, time_str, end_time_str, duration_str);
                *active_field = (*active_field + 1) % 6;
                *field_pristine = true;
            }
            KeyCode::BackTab => {
                normalize_field_on_leave(*active_field, time_str, end_time_str, duration_str);
                *active_field = if *active_field == 0 { 5 } else { *active_field - 1 };
                *field_pristine = true;
            }
            KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down => {
                *field_pristine = false;
            }
            KeyCode::Backspace => {
                let target = match active_field {
                    0 => title,
                    1 => date_str,
                    2 => time_str,
                    3 => end_time_str,
                    4 => duration_str,
                    _ => location_str,
                };
                if *field_pristine {
                    target.clear();
                    *field_pristine = false;
                } else {
                    target.pop();
                }
                sync_times_after_edit(*active_field, time_str, end_time_str, duration_str);
            }
            KeyCode::Char(c) => {
                let target = match active_field {
                    0 => title,
                    1 => date_str,
                    2 => time_str,
                    3 => end_time_str,
                    4 => duration_str,
                    _ => location_str,
                };
                if *field_pristine {
                    target.clear();
                    *field_pristine = false;
                }
                target.push(c);
                sync_times_after_edit(*active_field, time_str, end_time_str, duration_str);
            }
            _ => {}
        },
        ModalState::EditEvent {
            title,
            date_str,
            time_str,
            end_time_str,
            duration_str,
            location_str,
            active_field,
            field_pristine,
            ..
        } => match key.code {
            KeyCode::Esc => {
                app.modal = ModalState::None;
            }
            KeyCode::Enter => {
                normalize_field_on_leave(*active_field, time_str, end_time_str, duration_str);
                app.save_edit_modal();
            }
            KeyCode::Tab => {
                normalize_field_on_leave(*active_field, time_str, end_time_str, duration_str);
                *active_field = (*active_field + 1) % 6;
                *field_pristine = true;
            }
            KeyCode::BackTab => {
                normalize_field_on_leave(*active_field, time_str, end_time_str, duration_str);
                *active_field = if *active_field == 0 { 5 } else { *active_field - 1 };
                *field_pristine = true;
            }
            KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down => {
                *field_pristine = false;
            }
            KeyCode::Backspace => {
                let target = match active_field {
                    0 => title,
                    1 => date_str,
                    2 => time_str,
                    3 => end_time_str,
                    4 => duration_str,
                    _ => location_str,
                };
                if *field_pristine {
                    target.clear();
                    *field_pristine = false;
                } else {
                    target.pop();
                }
                sync_times_after_edit(*active_field, time_str, end_time_str, duration_str);
            }
            KeyCode::Char(c) => {
                let target = match active_field {
                    0 => title,
                    1 => date_str,
                    2 => time_str,
                    3 => end_time_str,
                    4 => duration_str,
                    _ => location_str,
                };
                if *field_pristine {
                    target.clear();
                    *field_pristine = false;
                }
                target.push(c);
                sync_times_after_edit(*active_field, time_str, end_time_str, duration_str);
            }
            _ => {}
        },
        ModalState::None => {
            handle_normal_mode(app, key);
        }
    }
}

fn handle_normal_mode(app: &mut App, key: KeyEvent) {
    // Intercept keys when in Yank / Paste Mode (interactive timeline placement)
    if app.is_yank_mode() {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                app.cancel_yank_mode();
                return;
            }
            KeyCode::Char('p') | KeyCode::Enter => {
                app.paste_yanked_event();
                return;
            }
            KeyCode::Char('j') | KeyCode::Down => {
                app.move_paste_cursor_hours(1);
                return;
            }
            KeyCode::Char('k') | KeyCode::Up => {
                app.move_paste_cursor_hours(-1);
                return;
            }
            KeyCode::Char('h') | KeyCode::Left => {
                app.prev_day();
                if let Some(t) = app.paste_cursor_time {
                    app.ensure_time_visible(t);
                }
                return;
            }
            KeyCode::Char('l') | KeyCode::Right => {
                app.next_day();
                if let Some(t) = app.paste_cursor_time {
                    app.ensure_time_visible(t);
                }
                return;
            }
            KeyCode::Char('w') => {
                app.next_interval();
                if let Some(t) = app.paste_cursor_time {
                    app.ensure_time_visible(t);
                }
                return;
            }
            KeyCode::Char('b') => {
                app.prev_interval();
                if let Some(t) = app.paste_cursor_time {
                    app.ensure_time_visible(t);
                }
                return;
            }
            KeyCode::Char('t') => {
                app.jump_today();
                if let Some(t) = app.paste_cursor_time {
                    app.ensure_time_visible(t);
                }
                return;
            }
            _ => {}
        }
    }

    // Check Control key combinations
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        match key.code {
            KeyCode::Char('j') => {
                app.resize_selected_duration(15);
                return;
            }
            KeyCode::Char('k') => {
                app.resize_selected_duration(-15);
                return;
            }
            KeyCode::Char('d') => {
                let step = app.rows_per_hour() * 4;
                app.scroll_down(step);
                return;
            }
            KeyCode::Char('u') => {
                let step = app.rows_per_hour() * 4;
                app.scroll_up(step);
                return;
            }
            KeyCode::Char('e') => {
                app.scroll_down(2);
                return;
            }
            KeyCode::Char('y') => {
                app.scroll_up(2);
                return;
            }
            KeyCode::Char('c') => {
                app.running = false;
                return;
            }
            _ => {}
        }
    }

    // Check Shift key combinations or capital letters
    if key.modifiers.contains(KeyModifiers::SHIFT) || matches!(key.code, KeyCode::Char('J' | 'K' | 'H' | 'L')) {
        match key.code {
            KeyCode::Char('J') => {
                app.shift_selected_time(15);
                return;
            }
            KeyCode::Char('K') => {
                app.shift_selected_time(-15);
                return;
            }
            KeyCode::Char('H') => {
                app.shift_selected_days(-1);
                return;
            }
            KeyCode::Char('L') => {
                app.shift_selected_days(1);
                return;
            }
            _ => {}
        }
    }

    // Normal single keys
    match key.code {
        KeyCode::Char('q') | KeyCode::Esc => {
            app.running = false;
        }
        KeyCode::Char('1') => {
            app.switch_view(ViewMode::Day);
        }
        KeyCode::Char('2') => {
            app.switch_view(ViewMode::Week);
        }
        KeyCode::Char('3') => {
            app.switch_view(ViewMode::Month);
        }
        KeyCode::Char('4') => {
            app.switch_view(ViewMode::Year);
        }
        KeyCode::Char('h') | KeyCode::Left => match app.view_mode {
            ViewMode::Year => {
                app.selected_date = shift_months(app.selected_date, -1);
                app.auto_select_event();
            }
            _ => app.prev_day(),
        },
        KeyCode::Char('l') | KeyCode::Right => match app.view_mode {
            ViewMode::Year => {
                app.selected_date = shift_months(app.selected_date, 1);
                app.auto_select_event();
            }
            _ => app.next_day(),
        },
        KeyCode::Char('j') | KeyCode::Down => match app.view_mode {
            ViewMode::Month => {
                app.selected_date += chrono::Duration::days(7);
                app.auto_select_event();
            }
            ViewMode::Year => {
                app.selected_date = shift_months(app.selected_date, 3);
                app.auto_select_event();
            }
            _ => {
                app.select_next_event();
            }
        },
        KeyCode::Char('k') | KeyCode::Up => match app.view_mode {
            ViewMode::Month => {
                app.selected_date -= chrono::Duration::days(7);
                app.auto_select_event();
            }
            ViewMode::Year => {
                app.selected_date = shift_months(app.selected_date, -3);
                app.auto_select_event();
            }
            _ => {
                app.select_prev_event();
            }
        },
        KeyCode::Char('w') => {
            app.next_interval();
        }
        KeyCode::Char('b') => {
            app.prev_interval();
        }
        KeyCode::Char('t') => {
            app.jump_today();
        }
        KeyCode::PageDown => {
            let step = app.rows_per_hour() * 4;
            app.scroll_down(step);
        }
        KeyCode::PageUp => {
            let step = app.rows_per_hour() * 4;
            app.scroll_up(step);
        }
        KeyCode::Char('g') => match app.view_mode {
            ViewMode::Month => {
                let y = app.selected_date.year();
                let m = app.selected_date.month();
                if let Some(first) = chrono::NaiveDate::from_ymd_opt(y, m, 1) {
                    app.selected_date = first;
                    app.auto_select_event();
                }
            }
            ViewMode::Year => {
                let y = app.selected_date.year();
                if let Some(first) = chrono::NaiveDate::from_ymd_opt(y, 1, 1) {
                    app.selected_date = first;
                    app.auto_select_event();
                }
            }
            _ => {
                let events = app.store.index.events_for_date(app.selected_date);
                if let Some(first) = events.first() {
                    app.selected_event_uid = Some(first.uid.clone());
                    app.set_status(format!("Focused first event: \"{}\"", first.summary));
                }
            }
        },
        KeyCode::Char('G') => match app.view_mode {
            ViewMode::Month => {
                let y = app.selected_date.year();
                let m = app.selected_date.month();
                let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
                if let Some(first_next) = chrono::NaiveDate::from_ymd_opt(ny, nm, 1) {
                    app.selected_date = first_next - chrono::Duration::days(1);
                    app.auto_select_event();
                }
            }
            ViewMode::Year => {
                let y = app.selected_date.year();
                if let Some(last) = chrono::NaiveDate::from_ymd_opt(y, 12, 31) {
                    app.selected_date = last;
                    app.auto_select_event();
                }
            }
            _ => {
                let events = app.store.index.events_for_date(app.selected_date);
                if let Some(last) = events.last() {
                    app.selected_event_uid = Some(last.uid.clone());
                    app.set_status(format!("Focused last event: \"{}\"", last.summary));
                }
            }
        },
        KeyCode::Enter => match app.view_mode {
            ViewMode::Month => app.switch_view(ViewMode::Week),
            ViewMode::Year => app.switch_view(ViewMode::Month),
            _ => {}
        },
        KeyCode::Char('a') => {
            app.open_add_modal();
        }
        KeyCode::Char('y') => {
            app.yank_selected_event();
        }
        KeyCode::Char('p') => {
            app.paste_yanked_event();
        }
        KeyCode::Char('d') => {
            app.open_duplicate_modal();
        }
        KeyCode::Char('c') => {
            app.open_duplicate_modal();
        }
        KeyCode::Char('e') => {
            app.open_edit_modal();
        }
        KeyCode::Char('x') | KeyCode::Delete => {
            app.request_delete();
        }
        KeyCode::Char('/') => {
            app.modal = ModalState::Search {
                query: String::new(),
                selected_index: 0,
            };
        }
        KeyCode::Char('?') => {
            app.modal = ModalState::Help;
        }
        KeyCode::Char('r') | KeyCode::Char('s') => {
            app.trigger_sync();
        }
        _ => {}
    }
}

fn sync_times_after_edit(
    active_field: usize,
    time_str: &str,
    end_time_str: &mut String,
    duration_str: &mut String,
) {
    if active_field == 2 {
        // Start time was edited
        if let Ok(start_t) = crate::cli::parser::parse_time_lenient(time_str)
            && let Ok(dur) = crate::cli::parser::parse_duration(duration_str)
        {
            let end_t = start_t + dur;
            *end_time_str = end_t.format("%H:%M").to_string();
        }
    } else if active_field == 3 {
        // End time was edited
        if let (Ok(start_t), Ok(end_t)) = (
            crate::cli::parser::parse_time_lenient(time_str),
            crate::cli::parser::parse_time_lenient(end_time_str),
        ) {
            let diff_mins = if end_t >= start_t {
                (end_t - start_t).num_minutes()
            } else {
                (chrono::Duration::hours(24) - (start_t - end_t)).num_minutes()
            };
            if diff_mins > 0 {
                *duration_str = if diff_mins % 60 == 0 {
                    format!("{}h", diff_mins / 60)
                } else {
                    format!("{}m", diff_mins)
                };
            }
        }
    } else if active_field == 4 {
        // Duration was edited
        if let (Ok(start_t), Ok(dur)) = (
            crate::cli::parser::parse_time_lenient(time_str),
            crate::cli::parser::parse_duration(duration_str),
        ) {
            let end_t = start_t + dur;
            *end_time_str = end_t.format("%H:%M").to_string();
        }
    }
}

fn normalize_field_on_leave(
    field_idx: usize,
    time_str: &mut String,
    end_time_str: &mut String,
    duration_str: &mut String,
) {
    match field_idx {
        2 => {
            if let Ok(t) = crate::cli::parser::parse_time_lenient(time_str) {
                *time_str = t.format("%H:%M").to_string();
                if let Ok(dur) = crate::cli::parser::parse_duration(duration_str) {
                    let end_t = t + dur;
                    *end_time_str = end_t.format("%H:%M").to_string();
                }
            }
        }
        3 => {
            if let Ok(end_t) = crate::cli::parser::parse_time_lenient(end_time_str) {
                *end_time_str = end_t.format("%H:%M").to_string();
                if let Ok(start_t) = crate::cli::parser::parse_time_lenient(time_str) {
                    let diff_mins = if end_t >= start_t {
                        (end_t - start_t).num_minutes()
                    } else {
                        (chrono::Duration::hours(24) - (start_t - end_t)).num_minutes()
                    };
                    if diff_mins > 0 {
                        *duration_str = if diff_mins % 60 == 0 {
                            format!("{}h", diff_mins / 60)
                        } else {
                            format!("{}m", diff_mins)
                        };
                    }
                }
            }
        }
        4 => {
            if let (Ok(start_t), Ok(dur)) = (
                crate::cli::parser::parse_time_lenient(time_str),
                crate::cli::parser::parse_duration(duration_str),
            ) {
                let end_t = start_t + dur;
                *end_time_str = end_t.format("%H:%M").to_string();
            }
        }
        _ => {}
    }
}

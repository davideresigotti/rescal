use crate::tui::app::{App, ModalState, ViewMode};
use crate::tui::views::{render_day_view, render_month_view, render_week_view, render_year_view};
use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph},
    Frame,
};

pub fn render_ui(f: &mut Frame, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // Header & view selector
            Constraint::Min(0),    // Main view
            Constraint::Length(1), // Footer keybinding / status
        ])
        .split(f.area());

    render_header(f, app, chunks[0]);

    match app.view_mode {
        ViewMode::Day => render_day_view(f, app, chunks[1]),
        ViewMode::Week => render_week_view(f, app, chunks[1]),
        ViewMode::Month => render_month_view(f, app, chunks[1]),
        ViewMode::Year => render_year_view(f, app, chunks[1]),
    }

    render_footer(f, app, chunks[2]);

    render_modals(f, app);
}

fn render_header(f: &mut Frame, app: &App, area: Rect) {
    let tab_style = |mode: ViewMode| {
        if app.view_mode == mode {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::DarkGray)
        }
    };

    let title_prefix = Span::styled(" calres ", Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD));
    let tabs = vec![
        Span::raw(" ["),
        Span::styled("1 Day (3-Col)", tab_style(ViewMode::Day)),
        Span::raw("]  ["),
        Span::styled("2 Week", tab_style(ViewMode::Week)),
        Span::raw("]  ["),
        Span::styled("3 Month", tab_style(ViewMode::Month)),
        Span::raw("]  ["),
        Span::styled("4 Year", tab_style(ViewMode::Year)),
        Span::raw("]"),
    ];

    let header_line = Line::from([vec![title_prefix], tabs].concat());

    let right_info = format!(
        "< h  {}  l >",
        app.selected_date.format("%a, %d %b %Y")
    );

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan))
        .title(header_line)
        .title_alignment(Alignment::Left);

    f.render_widget(block, area);

    let right_area = Rect {
        x: area.x + area.width.saturating_sub(right_info.len() as u16 + 3),
        y: area.y + 1,
        width: (right_info.len() + 2) as u16,
        height: 1,
    };
    f.render_widget(
        Paragraph::new(Span::styled(
            right_info,
            Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
        )),
        right_area,
    );
}

fn render_footer(f: &mut Frame, app: &App, area: Rect) {
    if app.is_syncing {
        const SPINNER: &[char] = &['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
        let spin = SPINNER[app.sync_spinner_idx % SPINNER.len()];
        let p = Paragraph::new(Span::styled(
            format!(" {} Syncing calendars with Google...", spin),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ));
        f.render_widget(p, area);
        return;
    }

    if app.is_yank_mode() {
        let p = Paragraph::new(Span::styled(
            " ⎘ YANK MODE: [h/l] Move Day  [j/k] Move Hour (whole view)  [p] Paste Event  [Esc] Cancel",
            Style::default()
                .fg(Color::Black)
                .bg(Color::Magenta)
                .add_modifier(Modifier::BOLD),
        ));
        f.render_widget(p, area);
        return;
    }

    if let Some(msg) = app.status() {
        let p = Paragraph::new(Span::styled(
            format!(" ℹ {}", msg),
            Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
        ));
        f.render_widget(p, area);
        return;
    }

    let shortcuts = match app.view_mode {
        ViewMode::Day => {
            "[h/l] Day  [j/k] Events  [y] Yank  [p] Paste  [d] Dup  [x] Del  [a] Add  [e] Edit  [r] Reload  [q] Quit"
        }
        ViewMode::Week => {
            "[h/l] Day  [j/k] Events  [y] Yank  [p] Paste  [d] Dup  [x] Del  [a] Add  [e] Edit  [r] Reload  [t] Today  [q] Quit"
        }
        ViewMode::Month => {
            "[h/j/k/l] Move  [y] Yank  [p] Paste  [d] Dup  [x] Del  [a] Add  [e] Edit  [r] Reload  [t] Today  [q] Quit"
        }
        ViewMode::Year => {
            "[h/j/k/l] Navigate  [w/b] Prev/Next Year  [Enter] Month  [r] Reload  [q] Quit"
        }
    };

    let p = Paragraph::new(Span::styled(
        format!(" {}", shortcuts),
        Style::default().fg(Color::DarkGray),
    ));
    f.render_widget(p, area);
}

fn render_modals(f: &mut Frame, app: &App) {
    match &app.modal {
        ModalState::None => {}
        ModalState::Help => {
            let area = centered_rect(65, 68, f.area());
            f.render_widget(Clear, area);

            let block = Block::default()
                .title(" Help & Keybindings ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Yellow));

            let lines = vec![
                Line::from(Span::styled("Navigation:", Style::default().add_modifier(Modifier::BOLD))),
                Line::from("  1 / 2 / 3 / 4     - Switch Day / Week / Month / Year"),
                Line::from("  h / l             - Move left / right between days"),
                Line::from("  j / k             - Move down / up between events on selected day"),
                Line::from("  g / G             - Jump to first / last event on selected day"),
                Line::from("  w / b             - Next / previous interval (week/month)"),
                Line::from("  t                 - Jump cursor to today"),
                Line::from(""),
                Line::from(Span::styled("Yank & Paste (Moving in Timeline):", Style::default().add_modifier(Modifier::BOLD))),
                Line::from("  y                 - Yank (copy) selected event into clipboard (enters Yank Mode)"),
                Line::from("  j / k (Yank Mode) - Move event preview hourly up/down across whole view"),
                Line::from("  h / l (Yank Mode) - Move event preview across days"),
                Line::from("  p                 - Paste yanked event at target day and hour"),
                Line::from("  Esc (Yank Mode)   - Cancel yank placement"),
                Line::from(""),
                Line::from(Span::styled("Event Operations:", Style::default().add_modifier(Modifier::BOLD))),
                Line::from("  d                 - Duplicate selected event (prefilled modal)"),
                Line::from("  x / Del           - Delete selected event (prompts confirmation)"),
                Line::from("  a / e             - Add event / Edit event"),
                Line::from("  r / s             - Reload & synchronize with Google Calendar"),
                Line::from("  Shift+J / Shift+K - Move event later / earlier by 15m (in-place)"),
                Line::from("  Shift+H / Shift+L - Move event to prev / next day"),
                Line::from("  Ctrl+j / Ctrl+k   - Extend / shrink duration by 15m (min 15m)"),
                Line::from(""),
                Line::from(Span::styled("Press [Esc] or [q] to close this window", Style::default().fg(Color::DarkGray))),
            ];

            let p = Paragraph::new(lines).block(block);
            f.render_widget(p, area);
        }
        ModalState::DeleteConfirm { title, .. } => {
            let area = centered_rect(50, 20, f.area());
            f.render_widget(Clear, area);

            let block = Block::default()
                .title(" Confirm Deletion ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Red));

            let lines = vec![
                Line::from("Are you sure you want to delete:"),
                Line::from(Span::styled(
                    format!("\"{}\"?", title),
                    Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
                )),
                Line::from(""),
                Line::from(Span::styled("[y/Enter] Confirm    [n/Esc] Cancel", Style::default().fg(Color::White))),
            ];

            let p = Paragraph::new(lines).block(block);
            f.render_widget(p, area);
        }
        ModalState::AddEvent {
            title,
            date_str,
            time_str,
            end_time_str,
            duration_str,
            location_str,
            active_field,
            field_pristine,
        }
        | ModalState::CopyEvent {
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
        } => {
            let (modal_title, border_color) = match app.modal {
                ModalState::DuplicateEvent { .. } => (" Duplicate Event ", Color::Magenta),
                ModalState::CopyEvent { .. } => (" Copy Event ", Color::Magenta),
                _ => (" Add Event ", Color::Cyan),
            };
            let area = centered_rect(60, 52, f.area());
            f.render_widget(Clear, area);

            let block = Block::default()
                .title(modal_title)
                .borders(Borders::ALL)
                .border_style(Style::default().fg(border_color));

            let field_style = |idx: usize| {
                if *active_field == idx {
                    Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::White)
                }
            };

            let value_style = |idx: usize, val: &str| {
                if *active_field == idx {
                    if *field_pristine && !val.is_empty() {
                        Style::default().fg(Color::Black).bg(Color::Yellow).add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)
                    }
                } else {
                    Style::default().fg(Color::White)
                }
            };

            let lines = vec![
                Line::from(vec![
                    Span::styled("Title:      ", field_style(0)),
                    Span::raw("[ "),
                    Span::styled(title, value_style(0, title)),
                    Span::raw(" ]"),
                ]),
                Line::from(vec![
                    Span::styled("Date:       ", field_style(1)),
                    Span::raw("[ "),
                    Span::styled(date_str, value_style(1, date_str)),
                    Span::raw(" ]"),
                ]),
                Line::from(vec![
                    Span::styled("Start Time: ", field_style(2)),
                    Span::raw("[ "),
                    Span::styled(time_str, value_style(2, time_str)),
                    Span::raw(" ]"),
                ]),
                Line::from(vec![
                    Span::styled("End Time:   ", field_style(3)),
                    Span::raw("[ "),
                    Span::styled(end_time_str, value_style(3, end_time_str)),
                    Span::raw(" ]"),
                ]),
                Line::from(vec![
                    Span::styled("Duration:   ", field_style(4)),
                    Span::raw("[ "),
                    Span::styled(duration_str, value_style(4, duration_str)),
                    Span::raw(" ]"),
                ]),
                Line::from(vec![
                    Span::styled("Location:   ", field_style(5)),
                    Span::raw("[ "),
                    Span::styled(location_str, value_style(5, location_str)),
                    Span::raw(" ]"),
                ]),
                Line::from(""),
                Line::from(Span::styled(
                    "[Tab] Next field   [Enter] Save   [Esc] Cancel",
                    Style::default().fg(Color::DarkGray),
                )),
            ];

            let p = Paragraph::new(lines).block(block);
            f.render_widget(p, area);
        }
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
        } => {
            let area = centered_rect(60, 52, f.area());
            f.render_widget(Clear, area);

            let block = Block::default()
                .title(" Edit Event ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Yellow));

            let field_style = |idx: usize| {
                if *active_field == idx {
                    Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::White)
                }
            };

            let value_style = |idx: usize, val: &str| {
                if *active_field == idx {
                    if *field_pristine && !val.is_empty() {
                        Style::default().fg(Color::Black).bg(Color::Yellow).add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)
                    }
                } else {
                    Style::default().fg(Color::White)
                }
            };

            let lines = vec![
                Line::from(vec![
                    Span::styled("Title:      ", field_style(0)),
                    Span::raw("[ "),
                    Span::styled(title, value_style(0, title)),
                    Span::raw(" ]"),
                ]),
                Line::from(vec![
                    Span::styled("Date:       ", field_style(1)),
                    Span::raw("[ "),
                    Span::styled(date_str, value_style(1, date_str)),
                    Span::raw(" ]"),
                ]),
                Line::from(vec![
                    Span::styled("Start Time: ", field_style(2)),
                    Span::raw("[ "),
                    Span::styled(time_str, value_style(2, time_str)),
                    Span::raw(" ]"),
                ]),
                Line::from(vec![
                    Span::styled("End Time:   ", field_style(3)),
                    Span::raw("[ "),
                    Span::styled(end_time_str, value_style(3, end_time_str)),
                    Span::raw(" ]"),
                ]),
                Line::from(vec![
                    Span::styled("Duration:   ", field_style(4)),
                    Span::raw("[ "),
                    Span::styled(duration_str, value_style(4, duration_str)),
                    Span::raw(" ]"),
                ]),
                Line::from(vec![
                    Span::styled("Location:   ", field_style(5)),
                    Span::raw("[ "),
                    Span::styled(location_str, value_style(5, location_str)),
                    Span::raw(" ]"),
                ]),
                Line::from(""),
                Line::from(Span::styled(
                    "[Tab] Next field   [Enter] Save Changes   [Esc] Cancel",
                    Style::default().fg(Color::DarkGray),
                )),
            ];

            let p = Paragraph::new(lines).block(block);
            f.render_widget(p, area);
        }
        ModalState::Search {
            query,
            selected_index,
        } => {
            let area = centered_rect(60, 50, f.area());
            f.render_widget(Clear, area);

            let block = Block::default()
                .title(" Search Events ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Cyan));

            let mut lines = vec![
                Line::from(vec![
                    Span::styled("Search: ", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                    Span::raw(query.clone()),
                    Span::styled("█", Style::default().fg(Color::DarkGray)),
                ]),
                Line::from(Span::styled("─".repeat(area.width as usize - 4), Style::default().fg(Color::DarkGray))),
            ];

            let q_lower = query.to_lowercase();
            let matches: Vec<_> = app
                .store
                .index
                .all_events()
                .into_iter()
                .filter(|e| {
                    query.is_empty()
                        || e.summary.to_lowercase().contains(&q_lower)
                        || e.location
                            .as_ref()
                            .map(|l| l.to_lowercase().contains(&q_lower))
                            .unwrap_or(false)
                })
                .take(10)
                .collect();

            if matches.is_empty() {
                lines.push(Line::from(Span::styled(
                    "  No matching events found.",
                    Style::default().fg(Color::DarkGray),
                )));
            } else {
                for (i, ev) in matches.iter().enumerate() {
                    let is_sel = i == *selected_index;
                    let cursor = if is_sel { "> " } else { "  " };
                    let style = if is_sel {
                        Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(Color::White)
                    };
                    lines.push(Line::from(vec![
                        Span::styled(cursor, style),
                        Span::styled(
                            format!("{:<10} {:<5} ", ev.start.format("%Y-%m-%d"), ev.start.format("%H:%M")),
                            Style::default().fg(Color::DarkGray),
                        ),
                        Span::styled(ev.summary.clone(), style),
                    ]));
                }
            }

            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                "[↑/↓] Navigate   [Enter] Jump to Event   [Esc] Close",
                Style::default().fg(Color::DarkGray),
            )));

            let p = Paragraph::new(lines).block(block);
            f.render_widget(p, area);
        }
    }
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}

use crate::tui::app::App;
use chrono::{Datelike, Duration, Local, NaiveDate};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
    Frame,
};

pub fn render_month_view(f: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(70), Constraint::Percentage(30)])
        .split(area);

    render_month_grid(f, app, chunks[0]);
    render_day_preview(f, app, chunks[1]);
}

fn render_month_grid(f: &mut Frame, app: &App, area: Rect) {
    let sel = app.selected_date;
    let title = sel.format(" %B %Y ").to_string();

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::DarkGray))
        .title(Span::styled(
            title,
            Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD),
        ));
    f.render_widget(block, area);

    let inner = Rect {
        x: area.x + 1,
        y: area.y + 1,
        width: area.width.saturating_sub(2),
        height: area.height.saturating_sub(2),
    };

    let today = Local::now().date_naive();
    let year = sel.year();
    let month = sel.month();

    let first_day = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or(sel);
    let days_from_mon = first_day.weekday().num_days_from_monday();
    let grid_start = first_day - Duration::days(days_from_mon as i64);

    let col_width = (inner.width / 7).max(6);
    let mut lines = Vec::new();

    // Weekday headers
    let days_hdr = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let hdr_spans: Vec<Span> = days_hdr
        .iter()
        .map(|d| {
            Span::styled(
                format!("{:<width$}", d, width = col_width as usize),
                Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
            )
        })
        .collect();
    lines.push(Line::from(hdr_spans));
    lines.push(Line::from(Span::raw("")));

    // 6 weeks of days
    let mut curr_date = grid_start;
    for _week in 0..6 {
        let mut row_spans = Vec::new();
        for _col in 0..7 {
            let is_this_month = curr_date.month() == month;
            let is_selected = curr_date == sel;
            let is_today = curr_date == today;
            let count = app.store.index.count_for_date(curr_date);

            let dots = match count {
                0 => "   ",
                1 => " • ",
                2 => " ••",
                _ => "•••",
            };

            let text = if is_this_month {
                format!("{:02}{}", curr_date.day(), dots)
            } else {
                format!("  {}", dots)
            };

            let mut style = if is_selected {
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Yellow)
                    .add_modifier(Modifier::BOLD)
            } else if is_today {
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else if is_this_month {
                Style::default().fg(Color::White)
            } else {
                Style::default().fg(Color::DarkGray)
            };

            if count > 0 && !is_selected {
                style = style.add_modifier(Modifier::BOLD);
            }

            row_spans.push(Span::styled(
                format!("{:<width$}", text, width = col_width as usize),
                style,
            ));

            curr_date += Duration::days(1);
        }
        lines.push(Line::from(row_spans));
        lines.push(Line::from(Span::raw("")));
    }

    f.render_widget(Paragraph::new(lines), inner);
}

fn render_day_preview(f: &mut Frame, app: &App, area: Rect) {
    let sel = app.selected_date;
    let today = Local::now().date_naive();

    let title = if sel == today {
        format!(" {} [*TODAY*] ", sel.format("%a, %d %b %Y"))
    } else {
        format!(" {} ", sel.format("%a, %d %b %Y"))
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Yellow))
        .title(Span::styled(
            title,
            Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
        ));
    f.render_widget(block, area);

    let inner = Rect {
        x: area.x + 1,
        y: area.y + 1,
        width: area.width.saturating_sub(2),
        height: area.height.saturating_sub(2),
    };

    let events = app.store.index.events_for_date(sel);
    let mut cur_y = inner.y;

    if let (Some(yanked), Some(paste_time)) = (&app.yanked_event, app.paste_cursor_time) {
        if cur_y + 3 <= inner.y + inner.height {
            let dur_mins = yanked.duration_minutes().max(15);
            let end_time = paste_time + Duration::minutes(dur_mins);
            let ghost_rect = Rect {
                x: inner.x,
                y: cur_y,
                width: inner.width,
                height: 3,
            };
            let ghost_block = Block::default()
                .borders(Borders::ALL)
                .border_style(
                    Style::default()
                        .fg(Color::Magenta)
                        .add_modifier(Modifier::BOLD),
                )
                .title(Span::styled(
                    format!(
                        " [PASTE 'p'] {}-{} ",
                        paste_time.format("%H:%M"),
                        end_time.format("%H:%M")
                    ),
                    Style::default()
                        .fg(Color::Magenta)
                        .add_modifier(Modifier::BOLD),
                ));
            let p = Paragraph::new(vec![
                Line::from(Span::styled(
                    yanked.summary.clone(),
                    Style::default()
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD),
                )),
                Line::from(Span::styled(
                    "Press 'p' to paste here",
                    Style::default().fg(Color::Yellow),
                )),
            ])
            .block(ghost_block);
            f.render_widget(p, ghost_rect);
            cur_y += 3;
        }
    }

    if events.is_empty() && !app.is_yank_mode() {
        let p = Paragraph::new(Line::from(Span::styled(
            "No events scheduled.",
            Style::default().fg(Color::DarkGray),
        )));
        f.render_widget(p, inner);
        return;
    }

    for ev in events {
        if cur_y + 3 > inner.y + inner.height {
            break;
        }

        let is_selected_event = app
            .selected_event_uid
            .as_ref()
            .map(|uid| uid == &ev.uid)
            .unwrap_or(false);

        let box_height = 3.min(inner.y + inner.height - cur_y);
        let ev_rect = Rect {
            x: inner.x,
            y: cur_y,
            width: inner.width,
            height: box_height,
        };

        let ev_block = Block::default()
            .borders(Borders::ALL)
            .border_style(if is_selected_event {
                Style::default().fg(Color::Yellow)
            } else {
                Style::default().fg(Color::Cyan)
            });
        f.render_widget(ev_block, ev_rect);

        let time_str = if ev.all_day {
            "All Day".to_string()
        } else {
            format!(
                "{} - {}",
                ev.start.format("%H:%M"),
                ev.end.format("%H:%M")
            )
        };

        let content_rect = Rect {
            x: ev_rect.x + 1,
            y: ev_rect.y,
            width: ev_rect.width.saturating_sub(2),
            height: ev_rect.height,
        };

        let lines = vec![
            Line::from(Span::styled(
                time_str,
                Style::default().fg(Color::DarkGray),
            )),
            Line::from(Span::styled(
                ev.summary.clone(),
                if is_selected_event {
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::White)
                },
            )),
        ];

        f.render_widget(Paragraph::new(lines), content_rect);
        cur_y += box_height;
    }
}

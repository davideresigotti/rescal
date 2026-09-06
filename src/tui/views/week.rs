use crate::tui::app::App;
use chrono::{Datelike, Duration, Local, NaiveDate, Timelike};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
    Frame,
};

pub fn render_week_view(f: &mut Frame, app: &App, area: Rect) {
    let today = Local::now().date_naive();
    let days_from_mon = app.selected_date.weekday().num_days_from_monday();
    let monday = app.selected_date - Duration::days(days_from_mon as i64);

    // Timeline column + 7 day columns
    let col_constraints = vec![
        Constraint::Length(7), // Time axis
        Constraint::Ratio(1, 7),
        Constraint::Ratio(1, 7),
        Constraint::Ratio(1, 7),
        Constraint::Ratio(1, 7),
        Constraint::Ratio(1, 7),
        Constraint::Ratio(1, 7),
        Constraint::Ratio(1, 7),
    ];

    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints(col_constraints)
        .split(area);

    // Render Time Axis
    render_time_axis(f, app, columns[0]);

    // Render 7 Day Columns (Monday to Sunday)
    for (i, col_rect) in columns.iter().skip(1).enumerate() {
        let day_date = monday + Duration::days(i as i64);
        render_day_column(f, app, *col_rect, day_date, day_date == today);
    }
}

fn render_time_axis(f: &mut Frame, app: &App, area: Rect) {
    let block = Block::default()
        .borders(Borders::RIGHT)
        .border_style(Style::default().fg(Color::DarkGray));
    f.render_widget(block, area);

    let inner_area = Rect {
        x: area.x,
        y: area.y + 1, // Skip header row to align with day column inner area
        width: area.width.saturating_sub(1),
        height: area.height.saturating_sub(2), // Match day column borders (top + bottom)
    };

    if inner_area.height == 0 {
        return;
    }

    let start_hour = crate::tui::layout::TimelineLayout::calculate_start_hour(
        inner_area.height,
        app.store.config.timeline_start_hour,
    );
    let rows_per_hour = crate::tui::layout::TimelineLayout::ROWS_PER_HOUR as usize;
    let mut lines = Vec::with_capacity(inner_area.height as usize);

    for row in 0..inner_area.height as usize {
        if row % rows_per_hour == 0 {
            let hour = start_hour + (row / rows_per_hour) as u32;
            let display_hour = hour % 24;
            lines.push(Line::from(Span::styled(
                format!("{:02}:00", display_hour),
                Style::default().fg(Color::DarkGray),
            )));
        } else {
            lines.push(Line::from(Span::styled(
                "  ·",
                Style::default().fg(Color::Rgb(80, 80, 80)),
            )));
        }
    }

    let p = Paragraph::new(lines);
    f.render_widget(p, inner_area);
}

fn render_day_column(
    f: &mut Frame,
    app: &App,
    area: Rect,
    date: NaiveDate,
    is_today: bool,
) {
    let is_selected_day = date == app.selected_date;

    let header_text = if is_today {
        format!("{} (TODAY)", date.format("%a %d"))
    } else {
        date.format("%a %d").to_string()
    };

    let header_style = if is_selected_day {
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD)
    } else if is_today {
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::White)
    };

    let col_block = Block::default()
        .borders(Borders::ALL)
        .border_style(if is_selected_day {
            Style::default().fg(Color::Yellow)
        } else {
            Style::default().fg(Color::DarkGray)
        })
        .title(Span::styled(format!(" {} ", header_text), header_style));

    f.render_widget(col_block, area);

    // Inner area for events
    let inner = Rect {
        x: area.x + 1,
        y: area.y + 1,
        width: area.width.saturating_sub(2),
        height: area.height.saturating_sub(2),
    };

    let start_hour = crate::tui::layout::TimelineLayout::calculate_start_hour(
        inner.height,
        app.store.config.timeline_start_hour,
    );

    let events = app.store.index.events_for_date(date);
    let positioned = crate::tui::layout::TimelineLayout::layout_day_events(
        &events,
        inner,
        start_hour,
    );

    // If today, render subtle current time line indicator
    if is_today {
        let now = Local::now().time();
        if now.hour() >= start_hour {
            let mins_from_start = ((now.hour() - start_hour) as i64) * 60 + (now.minute() as i64);
            let time_row = (mins_from_start * (crate::tui::layout::TimelineLayout::ROWS_PER_HOUR as i64)) / 60;
            let now_y = inner.y as i64 + time_row;
            if now_y >= inner.y as i64 && now_y < (inner.y + inner.height) as i64 {
                let line_rect = Rect {
                    x: inner.x,
                    y: now_y as u16,
                    width: inner.width,
                    height: 1,
                };
                let now_line = Paragraph::new(Line::from(Span::styled(
                    format!("─ {:02}:{:02} ─", now.hour(), now.minute()),
                    Style::default().fg(Color::Red),
                )));
                f.render_widget(now_line, line_rect);
            }
        }
    }

    for item in positioned {
        if !item.is_visible || item.rect.height < 2 {
            continue;
        }

        let ev = item.event;
        let is_selected_event = is_selected_day
            && app
                .selected_event_uid
                .as_ref()
                .map(|uid| uid == &ev.uid)
                .unwrap_or(false);

        let border_style = if is_selected_event {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Cyan)
        };

        let ev_block = Block::default()
            .borders(Borders::ALL)
            .border_style(border_style);

        f.render_widget(ev_block, item.rect);

        let content_rect = Rect {
            x: item.rect.x + 1,
            y: item.rect.y,
            width: item.rect.width.saturating_sub(2),
            height: item.rect.height,
        };

        let time_str = if ev.all_day {
            "All Day".to_string()
        } else {
            format!(
                "{} - {}",
                ev.start.format("%H:%M"),
                ev.end.format("%H:%M")
            )
        };

        let mut lines = vec![Line::from(Span::styled(
            time_str,
            Style::default().fg(Color::DarkGray),
        ))];

        if item.rect.height >= 2 {
            lines.push(Line::from(Span::styled(
                ev.summary.clone(),
                if is_selected_event {
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::White)
                },
            )));
        }

        let p = Paragraph::new(lines);
        f.render_widget(p, content_rect);
    }
}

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

    // Snap view height to exact hour rows so day columns end cleanly right after 23:00
    let available_inner_h = area.height.saturating_sub(2);
    let rows_per_hour = (available_inner_h / 24).max(1);
    let snapped_total_h = (24 * rows_per_hour + 2).min(area.height);
    let view_area = Rect {
        x: area.x,
        y: area.y,
        width: area.width,
        height: snapped_total_h,
    };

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
        .split(view_area);

    // Render Time Axis
    render_time_axis(f, app, columns[0]);

    // Render 7 Day Columns (Monday to Sunday)
    for (i, col_rect) in columns.iter().skip(1).enumerate() {
        let day_date = monday + Duration::days(i as i64);
        render_day_column(f, app, *col_rect, day_date, day_date == today);
    }
}

fn render_time_axis(f: &mut Frame, _app: &App, area: Rect) {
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

    let lines = crate::tui::layout::TimelineLayout::build_timeline_lines(inner_area.height);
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

    let events = app.store.index.events_for_date(date);
    let positioned = crate::tui::layout::TimelineLayout::layout_day_events(
        &events,
        inner,
    );

    // If today, render subtle current time line indicator
    if is_today {
        let now = Local::now().time();
        let now_mins = (now.hour() as i64) * 60 + (now.minute() as i64);
        let rows_per_hour = (inner.height / 24).max(1);
        let time_row = (now_mins * rows_per_hour as i64) / 60;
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

        let title_style = if is_selected_event {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Cyan)
        };

        let summary_style = if is_selected_event {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };

        let time_header = format_event_time_header(ev, item.rect.width);

        let mut ev_block = Block::default()
            .borders(Borders::ALL)
            .border_style(border_style)
            .title(Span::styled(time_header, title_style));

        if item.rect.height <= 2 {
            let summary_title = if item.rect.width >= 6 {
                format!(" {} ", ev.summary)
            } else {
                ev.summary.clone()
            };
            ev_block = ev_block.title_bottom(Span::styled(summary_title, summary_style));
            f.render_widget(ev_block, item.rect);
        } else {
            f.render_widget(ev_block, item.rect);

            let inner_rect = Rect {
                x: item.rect.x + 1,
                y: item.rect.y + 1,
                width: item.rect.width.saturating_sub(2),
                height: item.rect.height.saturating_sub(2),
            };

            let mut lines = vec![Line::from(Span::styled(
                ev.summary.clone(),
                summary_style,
            ))];

            if inner_rect.height >= 2 {
                let dur_str = format!("({}m)", ev.duration_minutes());
                let sub_text = if let Some(loc) = &ev.location {
                    if !loc.is_empty() {
                        format!("{} {}", loc, dur_str)
                    } else {
                        dur_str
                    }
                } else {
                    dur_str
                };
                lines.push(Line::from(Span::styled(
                    sub_text,
                    if is_selected_event {
                        Style::default().fg(Color::Yellow)
                    } else {
                        Style::default().fg(Color::DarkGray)
                    },
                )));
            }

            let p = Paragraph::new(lines);
            f.render_widget(p, inner_rect);
        }
    }
}

fn format_event_time_header(ev: &crate::store::Event, width: u16) -> String {
    if ev.all_day {
        return " All Day ".to_string();
    }
    let start_str = ev.start.format("%H:%M");
    let end_str = ev.end.format("%H:%M");
    let avail = width.saturating_sub(2) as usize;

    if avail >= 15 {
        format!(" {} - {} ", start_str, end_str)
    } else if avail >= 13 {
        format!(" {}-{} ", start_str, end_str)
    } else if avail >= 11 {
        format!("{}-{}", start_str, end_str)
    } else if avail >= 9 {
        format!("{}+{}m", start_str, ev.duration_minutes())
    } else {
        format!("{}", start_str)
    }
}

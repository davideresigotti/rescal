use crate::tui::app::App;
use chrono::{Duration, Local, NaiveDate, Timelike};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
    Frame,
};

pub fn render_day_view(f: &mut Frame, app: &App, area: Rect) {
    let today = Local::now().date_naive();
    let sel = app.selected_date;

    let d_prev = sel - Duration::days(1);
    let d_curr = sel;
    let d_next = sel + Duration::days(1);

    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Ratio(1, 3),
            Constraint::Ratio(1, 3),
            Constraint::Ratio(1, 3),
        ])
        .split(area);

    render_single_day(f, app, columns[0], d_prev, d_prev == today, false);
    render_single_day(f, app, columns[1], d_curr, d_curr == today, true);
    render_single_day(f, app, columns[2], d_next, d_next == today, false);
}

fn render_single_day(
    f: &mut Frame,
    app: &App,
    area: Rect,
    date: NaiveDate,
    is_today: bool,
    is_focused: bool,
) {
    let header_text = if is_today {
        format!("{} [*TODAY*]", date.format("%a, %d %b"))
    } else {
        date.format("%a, %d %b").to_string()
    };

    let border_color = if is_focused {
        Color::Yellow
    } else {
        Color::DarkGray
    };

    let title_style = if is_focused {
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

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(border_color))
        .title(Span::styled(format!(" {} ", header_text), title_style));

    f.render_widget(block, area);

    let inner = Rect {
        x: area.x + 1,
        y: area.y + 1,
        width: area.width.saturating_sub(2),
        height: area.height.saturating_sub(2),
    };

    let col_split = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(6), Constraint::Min(0)])
        .split(inner);

    // Render local hourly timeline
    let time_area = col_split[0];
    let events_area = col_split[1];

    let start_hour = app.scroll_hour;
    let mut time_lines = Vec::new();
    let max_hours = (time_area.height as usize / 2).min(24 - start_hour as usize);

    for h_offset in 0..max_hours {
        let hour = start_hour + h_offset as u32;
        time_lines.push(Line::from(Span::styled(
            format!("{:02}:00", hour),
            Style::default().fg(Color::DarkGray),
        )));
        time_lines.push(Line::from(Span::raw("")));
    }
    f.render_widget(Paragraph::new(time_lines), time_area);

    // Render events list using TimelineLayout
    let events = app.store.index.events_for_date(date);
    let positioned = crate::tui::layout::TimelineLayout::layout_day_events(
        &events,
        events_area,
        app.scroll_hour,
    );

    // If today, render subtle current time line indicator
    if is_today {
        let now = Local::now().time();
        if now.hour() >= app.scroll_hour {
            let mins_from_scroll = ((now.hour() - app.scroll_hour) as i64) * 60 + (now.minute() as i64);
            let time_row = (mins_from_scroll * 2) / 60;
            let now_y = events_area.y as i64 + time_row;
            if now_y >= events_area.y as i64 && now_y < (events_area.y + events_area.height) as i64 {
                let line_rect = Rect {
                    x: events_area.x,
                    y: now_y as u16,
                    width: events_area.width,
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
        let is_selected_event = is_focused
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
            x: item.rect.x + 1,
            y: item.rect.y,
            width: item.rect.width.saturating_sub(2),
            height: item.rect.height,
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

        f.render_widget(Paragraph::new(lines), content_rect);
    }
}

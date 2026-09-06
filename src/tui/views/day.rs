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

    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Ratio(1, 3),
            Constraint::Ratio(1, 3),
            Constraint::Ratio(1, 3),
        ])
        .split(view_area);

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

    let time_lines = crate::tui::layout::TimelineLayout::build_timeline_lines(time_area.height);
    f.render_widget(Paragraph::new(time_lines), time_area);

    // Render events list using TimelineLayout
    let events = app.store.index.events_for_date(date);
    let positioned = crate::tui::layout::TimelineLayout::layout_day_events(
        &events,
        events_area,
    );

    // If today, render subtle current time line indicator
    if is_today {
        let now = Local::now().time();
        let now_mins = (now.hour() as i64) * 60 + (now.minute() as i64);
        let rows_per_hour = (events_area.height / 24).max(1);
        let time_row = (now_mins * rows_per_hour as i64) / 60;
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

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

    let time_lines = crate::tui::layout::TimelineLayout::build_timeline_lines(time_area.height, app.scroll_row, app.rows_per_hour());
    f.render_widget(Paragraph::new(time_lines), time_area);

    // Render events list using TimelineLayout
    let events = app.store.index.events_for_date(date);
    let positioned = crate::tui::layout::TimelineLayout::layout_day_events(
        &events,
        events_area,
        app.scroll_row,
        app.rows_per_hour(),
    );

    // If today, render subtle current time line indicator
    if is_today {
        let now = Local::now().time();
        let now_mins = (now.hour() as i64) * 60 + (now.minute() as i64);
        let rph = app.rows_per_hour() as i64;
        let now_row = (now_mins * rph / 60) - (app.scroll_row as i64);
        let now_y = events_area.y as i64 + now_row;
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

    // Render interactive ghost preview when in Yank Mode on the focused day
    if is_focused
        && let (Some(yanked), Some(paste_time)) = (&app.yanked_event, app.paste_cursor_time)
    {
        let rph = app.rows_per_hour() as i64;
        let start_mins = (paste_time.hour() as i64) * 60 + (paste_time.minute() as i64);
        let dur_mins = yanked.duration_minutes().max(15);
        let start_row = (start_mins * rph) / 60;
        let dur_rows = ((dur_mins * rph) / 60).max(2);
        let y_offset = start_row - (app.scroll_row as i64);
        let end_row = y_offset + dur_rows;

        if end_row > 0 && y_offset < events_area.height as i64 {
            let clamped_y = y_offset.max(0) as u16;
            let clamped_height = (dur_rows as u16)
                .min(events_area.height.saturating_sub(clamped_y))
                .max(2);

            let ghost_rect = Rect {
                x: events_area.x,
                y: events_area.y + clamped_y,
                width: events_area.width,
                height: clamped_height,
            };

            let end_time = paste_time + Duration::minutes(dur_mins);
            let time_header = format!(
                " [PASTE 'p'] {}-{} ",
                paste_time.format("%H:%M"),
                end_time.format("%H:%M")
            );

            let ghost_block = Block::default()
                .borders(Borders::ALL)
                .border_style(
                    Style::default()
                        .fg(Color::Magenta)
                        .add_modifier(Modifier::BOLD),
                )
                .title(Span::styled(
                    time_header,
                    Style::default()
                        .fg(Color::Magenta)
                        .add_modifier(Modifier::BOLD),
                ));

            if ghost_rect.height <= 2 {
                let ghost_block = ghost_block.title_bottom(Span::styled(
                    format!(" {} ", yanked.summary),
                    Style::default()
                        .fg(Color::White)
                        .add_modifier(Modifier::BOLD),
                ));
                f.render_widget(ghost_block, ghost_rect);
            } else {
                f.render_widget(ghost_block, ghost_rect);
                let text_rect = Rect {
                    x: ghost_rect.x + 1,
                    y: ghost_rect.y + 1,
                    width: ghost_rect.width.saturating_sub(2),
                    height: ghost_rect.height.saturating_sub(2),
                };
                let p = Paragraph::new(vec![
                    Line::from(Span::styled(
                        yanked.summary.clone(),
                        Style::default()
                            .fg(Color::White)
                            .add_modifier(Modifier::BOLD),
                    )),
                    Line::from(Span::styled(
                        "Press 'p' to place",
                        Style::default().fg(Color::Yellow),
                    )),
                ]);
                f.render_widget(p, text_rect);
            }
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

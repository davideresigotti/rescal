//! YEAR view: twelve mini-months in a 3×4 grid; days with events are
//! highlighted.

use crate::tui::app::App;
use chrono::{Datelike, Duration, Local, NaiveDate};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
};

pub fn render_year_view(f: &mut Frame, app: &App, area: Rect) {
    let year = app.selected_date.year();
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::DarkGray))
        .title(Span::styled(
            format!(" Year Overview [{}] ", year),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let rows = Layout::vertical([Constraint::Ratio(1, 4); 4]).split(inner);
    for (r, row) in rows.iter().enumerate() {
        let cols = Layout::horizontal([Constraint::Ratio(1, 3); 3]).split(*row);
        for (c, col) in cols.iter().enumerate() {
            render_mini_month(f, app, *col, year, (r * 3 + c + 1) as u32);
        }
    }
}

fn render_mini_month(f: &mut Frame, app: &App, area: Rect, year: i32, month: u32) {
    let Some(first) = NaiveDate::from_ymd_opt(year, month, 1) else {
        return;
    };
    let today = Local::now().date_naive();
    let sel = app.selected_date;
    let is_selected_month = sel.year() == year && sel.month() == month;
    let accent = if is_selected_month {
        Color::Yellow
    } else {
        Color::DarkGray
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(accent))
        .title(Span::styled(
            first.format(" %B ").to_string(),
            if is_selected_month {
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::White)
            },
        ));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let mut lines = vec![Line::from(Span::styled(
        "Mo Tu We Th Fr Sa Su",
        Style::default().fg(Color::DarkGray),
    ))];
    let last = (first + Duration::days(31))
        .with_day(1)
        .and_then(|d| d.pred_opt())
        .unwrap_or(first);
    let mut week = first - Duration::days(first.weekday().num_days_from_monday().into());
    while week <= last {
        let spans = (0..7)
            .map(|offset| {
                let d = week + Duration::days(offset);
                if d.month() != month {
                    return Span::raw("   ");
                }
                let style = if d == sel {
                    Style::default()
                        .fg(Color::Black)
                        .bg(Color::Yellow)
                        .add_modifier(Modifier::BOLD)
                } else if d == today {
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD)
                } else if app.store.index().count_on(d) > 0 {
                    Style::default()
                        .fg(Color::Magenta)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(Color::White)
                };
                Span::styled(format!("{:2} ", d.day()), style)
            })
            .collect::<Vec<_>>();
        lines.push(Line::from(spans));
        week += Duration::days(7);
    }
    f.render_widget(Paragraph::new(lines), inner);
}

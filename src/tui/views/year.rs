use crate::tui::app::App;
use chrono::{Datelike, Duration, Local, NaiveDate};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
    Frame,
};

pub fn render_year_view(f: &mut Frame, app: &App, area: Rect) {
    let year = app.selected_date.year();
    let title = format!(" Year Overview [{}] ", year);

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

    // 4 rows of 3 months each
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Ratio(1, 4),
            Constraint::Ratio(1, 4),
            Constraint::Ratio(1, 4),
            Constraint::Ratio(1, 4),
        ])
        .split(inner);

    let today = Local::now().date_naive();
    for r in 0..4 {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Ratio(1, 3),
                Constraint::Ratio(1, 3),
                Constraint::Ratio(1, 3),
            ])
            .split(rows[r]);

        for c in 0..3 {
            let month = (r * 3 + c + 1) as u32;
            render_mini_month(f, app, cols[c], year, month, today);
        }
    }
}

fn render_mini_month(f: &mut Frame, app: &App, area: Rect, year: i32, month: u32, today: NaiveDate) {
    let sel = app.selected_date;

    let month_name = match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "",
    };

    let is_sel_month = sel.year() == year && sel.month() == month;
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(if is_sel_month {
            Style::default().fg(Color::Yellow)
        } else {
            Style::default().fg(Color::DarkGray)
        })
        .title(Span::styled(
            format!(" {} ", month_name),
            if is_sel_month {
                Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::White)
            },
        ));
    f.render_widget(block, area);

    let inner = Rect {
        x: area.x + 1,
        y: area.y + 1,
        width: area.width.saturating_sub(2),
        height: area.height.saturating_sub(2),
    };

    let first_day = NaiveDate::from_ymd_opt(year, month, 1).unwrap_or(sel);
    let days_from_mon = first_day.weekday().num_days_from_monday();
    let grid_start = first_day - Duration::days(days_from_mon as i64);

    let mut lines = Vec::new();
    lines.push(Line::from(Span::styled(
        "Mo Tu We Th Fr Sa Su",
        Style::default().fg(Color::DarkGray),
    )));

    let mut curr_date = grid_start;
    for _week in 0..6 {
        let mut row_spans = Vec::new();
        let mut has_month_days = false;

        for _col in 0..7 {
            let is_this_month = curr_date.month() == month;
            if is_this_month {
                has_month_days = true;
            }
            let is_selected = curr_date == sel;
            let is_today = curr_date == today;
            let count = app.store.index.count_for_date(curr_date);

            let cell_text = if is_this_month {
                format!("{:2} ", curr_date.day())
            } else {
                "   ".to_string()
            };

            let style = if is_selected {
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Yellow)
                    .add_modifier(Modifier::BOLD)
            } else if is_today {
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else if is_this_month && count > 0 {
                Style::default().fg(Color::Magenta).add_modifier(Modifier::BOLD)
            } else if is_this_month {
                Style::default().fg(Color::White)
            } else {
                Style::default().fg(Color::DarkGray)
            };

            row_spans.push(Span::styled(cell_text, style));
            curr_date += Duration::days(1);
        }

        if has_month_days {
            lines.push(Line::from(row_spans));
        }
    }

    f.render_widget(Paragraph::new(lines), inner);
}

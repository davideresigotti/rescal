//! WEEK view (default): Monday–Sunday columns sharing one hour axis.

use super::timeline::{render_axis, render_column};
use crate::tui::app::App;
use chrono::{Datelike, Duration, Local};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Style},
    widgets::{Block, Borders},
};

pub fn render_week_view(f: &mut Frame, app: &App, area: Rect) {
    let today = Local::now().date_naive();
    let monday = app.selected_date
        - Duration::days(app.selected_date.weekday().num_days_from_monday().into());
    let mut constraints = vec![Constraint::Length(7)];
    constraints.extend([Constraint::Ratio(1, 7); 7]);
    let columns = Layout::horizontal(constraints).split(area);

    // Shared axis, aligned with the columns' inner area (below their top border).
    let axis_block = Block::default()
        .borders(Borders::RIGHT)
        .border_style(Style::default().fg(Color::DarkGray));
    f.render_widget(axis_block, columns[0]);
    let axis = Rect {
        x: columns[0].x,
        y: columns[0].y + 1,
        width: columns[0].width.saturating_sub(1),
        height: columns[0].height.saturating_sub(2),
    };
    render_axis(f, app, axis);

    for (i, col) in columns.iter().skip(1).enumerate() {
        let date = monday + Duration::days(i as i64);
        let mut header = date.format("%a %d").to_string();
        if date == today {
            header.push_str(" (TODAY)");
        }
        render_column(f, app, *col, date, header, false);
    }
}

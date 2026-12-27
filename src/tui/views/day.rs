//! DAY view: three consecutive days (previous | selected | next), each with
//! its own hour axis.

use super::timeline::render_column;
use crate::tui::app::App;
use chrono::{Duration, Local};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
};

pub fn render_day_view(f: &mut Frame, app: &App, area: Rect) {
    let today = Local::now().date_naive();
    let columns = Layout::horizontal([Constraint::Ratio(1, 3); 3]).split(area);
    for (i, col) in columns.iter().enumerate() {
        let date = app.selected_date + Duration::days(i as i64 - 1);
        let mut header = date.format("%a, %d %b").to_string();
        if date == today {
            header.push_str(" [*TODAY*]");
        }
        render_column(f, app, *col, date, header, true);
    }
}

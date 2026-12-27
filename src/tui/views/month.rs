//! MONTH view: compact grid with activity dots and a preview of the
//! selected day.

use super::calendar_color;
use crate::tui::app::App;
use chrono::{Datelike, Duration, Local, NaiveDate};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
};

pub fn render_month_view(f: &mut Frame, app: &App, area: Rect) {
    let [grid, preview] =
        Layout::horizontal([Constraint::Percentage(70), Constraint::Percentage(30)]).areas(area);
    render_grid(f, app, grid);
    render_preview(f, app, preview);
}

fn render_grid(f: &mut Frame, app: &App, area: Rect) {
    let sel = app.selected_date;
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::DarkGray))
        .title(Span::styled(
            sel.format(" %B %Y ").to_string(),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let today = Local::now().date_naive();
    let first = sel.with_day(1).unwrap_or(sel);
    let grid_start = first - Duration::days(first.weekday().num_days_from_monday().into());
    let width = (inner.width / 7).max(6) as usize;

    let header = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
        .iter()
        .map(|d| {
            Span::styled(
                format!("{:<width$}", d),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            )
        })
        .collect::<Vec<_>>();
    let mut lines = vec![Line::from(header), Line::from("")];
    // Spread six weeks over the available height.
    let gap = (inner.height.saturating_sub(2) / 6)
        .saturating_sub(1)
        .min(2);
    for week in 0..6 {
        let spans = (0..7)
            .map(|d| {
                let date = grid_start + Duration::days(week * 7 + d);
                cell(app, date, sel, today, width)
            })
            .collect::<Vec<_>>();
        lines.push(Line::from(spans));
        lines.extend((0..gap).map(|_| Line::from("")));
    }
    f.render_widget(Paragraph::new(lines), inner);
}

fn cell(
    app: &App,
    date: NaiveDate,
    sel: NaiveDate,
    today: NaiveDate,
    width: usize,
) -> Span<'static> {
    let in_month = date.month() == sel.month();
    let count = app.store.index().count_on(date);
    let dots = match count {
        0 => "   ",
        1 => " • ",
        2 => " ••",
        _ => "•••",
    };
    let text = if in_month {
        format!("{:02}{}", date.day(), dots)
    } else {
        format!("  {}", dots)
    };
    let mut style = if date == sel {
        Style::default()
            .fg(Color::Black)
            .bg(Color::Yellow)
            .add_modifier(Modifier::BOLD)
    } else if date == today {
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD)
    } else if in_month {
        Style::default().fg(Color::White)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    if count > 0 && date != sel {
        style = style.add_modifier(Modifier::BOLD);
    }
    Span::styled(format!("{:<width$}", text), style)
}

fn render_preview(f: &mut Frame, app: &App, area: Rect) {
    let sel = app.selected_date;
    let mut title = sel.format(" %a, %d %b %Y ").to_string();
    if sel == Local::now().date_naive() {
        title.push_str("[*TODAY*] ");
    }
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Yellow))
        .title(Span::styled(
            title,
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let mut y = inner.y;
    let bottom = inner.y + inner.height;
    if let Some(yank) = &app.yank
        && y + 3 <= bottom
    {
        let end = yank.cursor + Duration::minutes(yank.event.duration_minutes().max(15));
        let ghost = Block::default()
            .borders(Borders::ALL)
            .border_style(
                Style::default()
                    .fg(Color::Magenta)
                    .add_modifier(Modifier::BOLD),
            )
            .title(Span::styled(
                format!(
                    " [PASTE 'p'] {}-{} ",
                    yank.cursor.format("%H:%M"),
                    end.format("%H:%M")
                ),
                Style::default()
                    .fg(Color::Magenta)
                    .add_modifier(Modifier::BOLD),
            ));
        f.render_widget(
            Paragraph::new(Span::styled(
                yank.event.clean_summary(),
                Style::default().add_modifier(Modifier::BOLD),
            ))
            .block(ghost),
            Rect {
                y,
                height: 3,
                ..inner
            },
        );
        y += 3;
    }

    let occurrences = app.occurrences(sel);
    if occurrences.is_empty() && app.yank.is_none() {
        f.render_widget(
            Paragraph::new(Span::styled(
                "No events scheduled.",
                Style::default().fg(Color::DarkGray),
            )),
            inner,
        );
        return;
    }
    for occ in &occurrences {
        if y + 3 > bottom {
            break;
        }
        let selected = app.selected.as_ref() == Some(&occ.id());
        let color = if selected {
            Color::Yellow
        } else {
            calendar_color(app, &occ.event.calendar_id)
        };
        let card = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(color));
        let rect = Rect {
            y,
            height: 3,
            ..inner
        };
        let content = card.inner(rect);
        f.render_widget(card, rect);
        let summary_style = if selected {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::White)
        };
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(
                    format!("{} ", occ.time_range()),
                    Style::default().fg(Color::DarkGray),
                ),
                Span::styled(occ.event.clean_summary(), summary_style),
            ])),
            content,
        );
        y += 3;
    }
}

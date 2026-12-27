//! One day rendered as a bordered column with an all-day strip and an
//! hourly timeline of event cards. Used by the Day and Week views.

use super::calendar_color;
use crate::store::Occurrence;
use crate::tui::app::App;
use crate::tui::layout;
use chrono::{Duration, Local, NaiveDate, Timelike};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph},
};

const SELECTED: Color = Color::Yellow;

/// Height of the all-day strip at the top of every column.
pub const ALL_DAY_ROWS: u16 = 1;

fn bold(color: Color) -> Style {
    Style::default().fg(color).add_modifier(Modifier::BOLD)
}

/// Time label sized to the card width.
fn time_header(occ: &Occurrence, width: u16) -> String {
    let (s, e) = (occ.start.format("%H:%M"), occ.end.format("%H:%M"));
    match width.saturating_sub(2) {
        15.. => format!(" {} - {} ", s, e),
        13..=14 => format!(" {}-{} ", s, e),
        11..=12 => format!("{}-{}", s, e),
        9..=10 => format!("{}+{}m", s, occ.duration_minutes()),
        _ => s.to_string(),
    }
}

/// Splits a column's inner area into `(all-day strip, timeline)`.
pub fn split_inner(inner: Rect) -> (Rect, Rect) {
    let strip = Rect {
        height: ALL_DAY_ROWS.min(inner.height),
        ..inner
    };
    let timeline = Rect {
        y: inner.y + strip.height,
        height: inner.height.saturating_sub(strip.height),
        ..inner
    };
    (strip, timeline)
}

/// Hour axis for a timeline region (an empty row for the all-day strip first).
pub fn render_axis(f: &mut Frame, app: &App, area: Rect) {
    let (strip, timeline) = split_inner(area);
    f.render_widget(
        Paragraph::new(Span::styled("  ◆", Style::default().fg(Color::DarkGray))),
        strip,
    );
    let lines = layout::axis_lines(timeline.height, app.scroll_row, app.rows_per_hour());
    f.render_widget(Paragraph::new(lines), timeline);
}

/// Renders the column for `date`. `focused` marks the selected day; `axis`
/// draws a local hour axis inside the column (Day view).
pub fn render_column(
    f: &mut Frame,
    app: &App,
    area: Rect,
    date: NaiveDate,
    header: String,
    axis: bool,
) {
    let today = Local::now().date_naive();
    let focused = date == app.selected_date;
    let header_style = if focused {
        bold(SELECTED)
    } else if date == today {
        bold(Color::Cyan)
    } else {
        Style::default().fg(Color::White)
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(if focused { SELECTED } else { Color::DarkGray }))
        .title(Span::styled(format!(" {} ", header), header_style));
    let mut inner = block.inner(area);
    f.render_widget(block, area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }
    if axis {
        let axis_width = 6.min(inner.width);
        render_axis(
            f,
            app,
            Rect {
                width: axis_width,
                ..inner
            },
        );
        inner = Rect {
            x: inner.x + axis_width,
            width: inner.width - axis_width,
            ..inner
        };
    }
    let (strip, timeline) = split_inner(inner);
    let occurrences = app.occurrences(date);
    let selected = |o: &Occurrence| focused && app.selected.as_ref() == Some(&o.id());

    // All-day strip.
    let all_day: Vec<&Occurrence> = occurrences.iter().filter(|o| o.event.all_day).collect();
    if let Some(first) = all_day.iter().find(|o| selected(o)).or(all_day.first()) {
        let style = if selected(first) {
            Style::default()
                .fg(Color::Black)
                .bg(SELECTED)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(calendar_color(app, &first.event.calendar_id))
        };
        let mut spans = vec![Span::styled(
            format!("◆ {}", first.event.clean_summary()),
            style,
        )];
        if all_day.len() > 1 {
            spans.push(Span::styled(
                format!(" +{}", all_day.len() - 1),
                Style::default().fg(Color::DarkGray),
            ));
        }
        f.render_widget(Paragraph::new(Line::from(spans)), strip);
    }

    // Current time marker.
    let rph = app.rows_per_hour();
    if date == today {
        let now = Local::now().time();
        let row = layout::row_of(i64::from(now.hour()) * 60 + i64::from(now.minute()), rph)
            - i64::from(app.scroll_row);
        if (0..i64::from(timeline.height)).contains(&row) {
            f.render_widget(
                Paragraph::new(Span::styled(
                    format!("─ {} ─", now.format("%H:%M")),
                    Style::default().fg(Color::Red),
                )),
                Rect {
                    y: timeline.y + row as u16,
                    height: 1,
                    ..timeline
                },
            );
        }
    }

    for placed in layout::layout_day(&occurrences, date, timeline, app.scroll_row, rph) {
        let occ = &occurrences[placed.index];
        let is_selected = selected(occ);
        let color = if is_selected {
            SELECTED
        } else {
            calendar_color(app, &occ.event.calendar_id)
        };
        let title_style = if is_selected {
            bold(SELECTED)
        } else {
            Style::default().fg(Color::White)
        };
        draw_card(
            f,
            placed.rect,
            &time_header(occ, placed.rect.width),
            &occ.event.clean_summary(),
            Some(format!(
                "{}({}m)",
                occ.event
                    .clean_location()
                    .map(|l| format!("{} ", l))
                    .unwrap_or_default(),
                occ.duration_minutes()
            )),
            bold(color),
            title_style,
            if is_selected {
                Style::default().fg(SELECTED)
            } else {
                Style::default().fg(Color::DarkGray)
            },
        );
    }

    // Yank ghost preview on the focused day.
    if focused && let Some(yank) = &app.yank {
        let minutes = yank.event.duration_minutes().max(15);
        let start = i64::from(yank.cursor.hour()) * 60 + i64::from(yank.cursor.minute());
        let top = layout::row_of(start, rph) - i64::from(app.scroll_row);
        let bottom =
            (layout::row_of(start + minutes, rph) - i64::from(app.scroll_row)).max(top + 2);
        let (clip_top, clip_bottom) = (top.max(0), bottom.min(i64::from(timeline.height)));
        if clip_bottom - clip_top >= 1 {
            let rect = Rect {
                y: timeline.y + clip_top as u16,
                height: (clip_bottom - clip_top) as u16,
                ..timeline
            };
            let end = yank.cursor + Duration::minutes(minutes);
            draw_card(
                f,
                rect,
                &format!(
                    " [PASTE 'p'] {}-{} ",
                    yank.cursor.format("%H:%M"),
                    end.format("%H:%M")
                ),
                &yank.event.clean_summary(),
                Some("Press 'p' to place".to_string()),
                bold(Color::Magenta),
                bold(Color::White),
                Style::default().fg(SELECTED),
            );
        }
    }
}

/// A bordered card: time in the top border, title inside (or in the bottom
/// border when only two rows tall), and a detail line if there is room.
#[allow(clippy::too_many_arguments)]
fn draw_card(
    f: &mut Frame,
    rect: Rect,
    header: &str,
    title: &str,
    detail: Option<String>,
    border: Style,
    title_style: Style,
    detail_style: Style,
) {
    if rect.height == 0 || rect.width == 0 {
        return;
    }
    f.render_widget(Clear, rect);
    if rect.height == 1 {
        let compact = Line::from(vec![
            Span::styled("│", border),
            Span::styled(header.trim().to_string(), border),
            Span::raw(" "),
            Span::styled(title.to_string(), title_style),
        ]);
        f.render_widget(Paragraph::new(compact), rect);
        return;
    }
    let mut block = Block::default()
        .borders(Borders::ALL)
        .border_style(border)
        .title(Span::styled(header.to_string(), border));
    if rect.height <= 2 {
        block = block.title_bottom(Span::styled(format!(" {} ", title), title_style));
        f.render_widget(block, rect);
        return;
    }
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    let mut lines = vec![Line::from(Span::styled(title.to_string(), title_style))];
    if inner.height >= 2
        && let Some(detail) = detail
    {
        lines.push(Line::from(Span::styled(detail, detail_style)));
    }
    f.render_widget(Paragraph::new(lines), inner);
}

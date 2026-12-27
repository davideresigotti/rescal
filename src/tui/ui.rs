//! Root renderer: header with view tabs, the active view, footer with
//! status / key hints, and modal overlays.

use super::app::{App, Modal, ViewMode};
use super::form::{EventForm, FIELDS, LABELS};
use super::views::{render_day_view, render_month_view, render_week_view, render_year_view};
use ratatui::{
    Frame,
    layout::{Constraint, Flex, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
};

const SPINNER: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];

/// Rows taken by the header (3) and footer (1).
pub const CHROME_ROWS: u16 = 4;

pub fn render(f: &mut Frame, app: &App) {
    let [header, body, footer] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(f.area());
    render_header(f, app, header);
    match app.view {
        ViewMode::Day => render_day_view(f, app, body),
        ViewMode::Week => render_week_view(f, app, body),
        ViewMode::Month => render_month_view(f, app, body),
        ViewMode::Year => render_year_view(f, app, body),
    }
    render_footer(f, app, footer);
    render_modal(f, app);
}

fn bold(color: Color) -> Style {
    Style::default().fg(color).add_modifier(Modifier::BOLD)
}

fn render_header(f: &mut Frame, app: &App, area: Rect) {
    let tab = |mode: ViewMode, label: &'static str| {
        let style = if app.view == mode {
            bold(Color::Yellow)
        } else {
            Style::default().fg(Color::DarkGray)
        };
        [Span::raw(" ["), Span::styled(label, style), Span::raw("]")]
    };
    let mut title = vec![Span::styled(" rescal ", bold(Color::Cyan))];
    title.extend(tab(ViewMode::Day, "1 Day (3-Col)"));
    title.extend(tab(ViewMode::Week, "2 Week"));
    title.extend(tab(ViewMode::Month, "3 Month"));
    title.extend(tab(ViewMode::Year, "4 Year"));
    title.push(Span::raw(" "));
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan))
        .title(Line::from(title));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let mut right = Vec::new();
    if app.sync.busy() {
        let label = if app.sync.full_sync_running() {
            "syncing"
        } else {
            "uploading"
        };
        right.push(Span::styled(
            format!("{} {}  ", SPINNER[app.spinner % SPINNER.len()], label),
            bold(Color::Cyan),
        ));
    }
    right.push(Span::styled(
        format!("< h  {}  l >", app.selected_date.format("%a, %d %b %Y")),
        bold(Color::Yellow),
    ));
    f.render_widget(Paragraph::new(Line::from(right)).right_aligned(), inner);
}

fn render_footer(f: &mut Frame, app: &App, area: Rect) {
    let (text, style) = if app.is_yank_mode() {
        (
            " ⎘ YANK MODE: [h/l] Day  [j/k] Hour  [w/b] Week  [p] Paste  [Esc] Cancel".to_string(),
            Style::default()
                .fg(Color::Black)
                .bg(Color::Magenta)
                .add_modifier(Modifier::BOLD),
        )
    } else if let Some(msg) = app.status() {
        (format!(" ℹ {}", msg), bold(Color::Yellow))
    } else {
        let hints = match app.view {
            ViewMode::Day | ViewMode::Week => {
                "[h/l] Day  [j/k] Events  [H/J/K/L] Move  [^j/^k] Resize  [y/p] Yank/Paste  [a] Add  [e] Edit  [d] Dup  [x] Del  [r] Sync  [?] Help  [q] Quit"
            }
            ViewMode::Month => {
                "[h/j/k/l] Move  [w/b] Month  [Enter] Week  [a] Add  [e] Edit  [x] Del  [r] Sync  [?] Help  [q] Quit"
            }
            ViewMode::Year => {
                "[h/j/k/l] Navigate  [w/b] Year  [Enter] Month  [r] Sync  [?] Help  [q] Quit"
            }
        };
        (format!(" {}", hints), Style::default().fg(Color::DarkGray))
    };
    f.render_widget(Paragraph::new(Span::styled(text, style)), area);
}

/// A centered box of at most `width` × `height` cells.
fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let [row] = Layout::vertical([Constraint::Length(height.min(area.height))])
        .flex(Flex::Center)
        .areas(area);
    let [cell] = Layout::horizontal([Constraint::Length(width.min(area.width))])
        .flex(Flex::Center)
        .areas(row);
    cell
}

fn modal_block(title: &str, color: Color) -> Block<'_> {
    Block::default()
        .title(Span::styled(title, bold(color)))
        .borders(Borders::ALL)
        .border_style(Style::default().fg(color))
}

fn render_modal(f: &mut Frame, app: &App) {
    match &app.modal {
        Modal::None => {}
        Modal::Help => {
            let section = |s: &'static str| {
                Line::from(Span::styled(
                    s,
                    Style::default().add_modifier(Modifier::BOLD),
                ))
            };
            let lines = vec![
                section("Navigation"),
                Line::from("  1 / 2 / 3 / 4     Day / Week / Month / Year view"),
                Line::from("  h / l             Previous / next day"),
                Line::from("  j / k             Next / previous event on the selected day"),
                Line::from("  g / G             First / last event (Month/Year: first / last day)"),
                Line::from("  w / b             Next / previous 3 days, week, month or year"),
                Line::from("  t                 Today"),
                Line::from("  Ctrl+d / Ctrl+u   Scroll timeline 4 hours"),
                Line::from("  Ctrl+e / Ctrl+y   Scroll timeline 30 minutes"),
                Line::from(""),
                section("Editing in place"),
                Line::from("  Shift+J / Shift+K Move event 15 minutes later / earlier (also Shift+↓/↑)"),
                Line::from("  Shift+H / Shift+L Move event to previous / next day (also Shift+←/→)"),
                Line::from("  Ctrl+j / Ctrl+k   Extend / shrink by 15 minutes (min 15m)"),
                Line::from("  y, then j/k/h/l   Yank and move the copy; p pastes, Esc cancels"),
                Line::from(""),
                section("Events"),
                Line::from(
                    "  a / e / d         Add / edit / duplicate (form: Tab moves, ←/→ picks calendar)",
                ),
                Line::from("  x / Del           Delete (asks first)"),
                Line::from("  /                 Search"),
                Line::from("  r / s             Sync with Google Calendar and CalDAV servers"),
                Line::from(""),
                Line::from(Span::styled(
                    "[Esc] / [q] close",
                    Style::default().fg(Color::DarkGray),
                )),
            ];
            let area = centered(f.area(), 84, lines.len() as u16 + 2);
            f.render_widget(Clear, area);
            f.render_widget(
                Paragraph::new(lines).block(modal_block(" Help & Keybindings ", Color::Yellow)),
                area,
            );
        }
        Modal::ConfirmDelete {
            title,
            id,
            occurrence_start,
        } => {
            let calendar = app
                .store
                .config
                .calendar(&id.calendar_id)
                .map_or(id.calendar_id.as_str(), |c| c.name.as_str());
            let prompt = if occurrence_start.is_some() || id.recurrence_id.is_some() {
                "Delete this occurrence?"
            } else {
                "Delete this event?"
            };
            let lines = vec![
                Line::from(prompt),
                Line::from(Span::styled(format!("\"{}\"", title), bold(Color::Yellow))),
                Line::from(Span::styled(
                    format!("Calendar: {}", calendar),
                    Style::default().fg(Color::DarkGray),
                )),
                Line::from(""),
                Line::from("[y/Enter] Delete    [n/Esc] Cancel"),
            ];
            let area = centered(f.area(), 60, 7);
            f.render_widget(Clear, area);
            f.render_widget(
                Paragraph::new(lines)
                    .wrap(Wrap { trim: true })
                    .block(modal_block(" Confirm Deletion ", Color::Red)),
                area,
            );
        }
        Modal::Form(form) => render_form(f, app, form),
        Modal::Search { query, selected } => {
            let area = centered(f.area(), 90, 16);
            f.render_widget(Clear, area);
            let mut lines = vec![
                Line::from(vec![
                    Span::styled("Search: ", bold(Color::Yellow)),
                    Span::raw(query.clone()),
                    Span::styled("█", Style::default().fg(Color::DarkGray)),
                ]),
                Line::from(Span::styled(
                    "─".repeat(area.width.saturating_sub(4) as usize),
                    Style::default().fg(Color::DarkGray),
                )),
            ];
            let results = app.search_results(query);
            let shown = area.height.saturating_sub(6) as usize;
            let selected = (*selected).min(results.len().saturating_sub(1));
            let first = selected.saturating_sub(shown.saturating_sub(1));
            if results.is_empty() {
                lines.push(Line::from(Span::styled(
                    "  No matching events.",
                    Style::default().fg(Color::DarkGray),
                )));
            }
            for (i, ev) in results.iter().enumerate().skip(first).take(shown) {
                let style = if i == selected {
                    bold(Color::Yellow)
                } else {
                    Style::default().fg(Color::White)
                };
                lines.push(Line::from(vec![
                    Span::styled(if i == selected { "> " } else { "  " }, style),
                    Span::styled(
                        format!("{} ", ev.start.format("%Y-%m-%d %H:%M")),
                        Style::default().fg(Color::DarkGray),
                    ),
                    Span::styled(ev.clean_summary(), style),
                    Span::styled(
                        format!("  [{}]", ev.calendar_id),
                        Style::default().fg(Color::DarkGray),
                    ),
                ]));
            }
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                format!(
                    "{} result(s)   [↑/↓] Select   [Enter] Jump   [Esc] Close",
                    results.len()
                ),
                Style::default().fg(Color::DarkGray),
            )));
            f.render_widget(
                Paragraph::new(lines).block(modal_block(" Search Events ", Color::Cyan)),
                area,
            );
        }
    }
}

fn render_form(f: &mut Frame, app: &App, form: &EventForm) {
    let color = match form.kind {
        super::form::FormKind::Add => Color::Cyan,
        super::form::FormKind::Edit { .. } => Color::Yellow,
        super::form::FormKind::Duplicate(_) => Color::Magenta,
    };
    let area = centered(f.area(), 64, FIELDS as u16 + 6);
    f.render_widget(Clear, area);
    let mut lines: Vec<Line> = (0..FIELDS)
        .map(|i| {
            let active = i == form.active;
            let label_style = if active {
                bold(Color::Yellow)
            } else {
                Style::default().fg(Color::White)
            };
            let value_style = match (active, form.pristine && !form.fields[i].is_empty()) {
                (true, true) => Style::default()
                    .fg(Color::Black)
                    .bg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
                (true, false) => bold(Color::Yellow),
                _ => Style::default().fg(Color::White),
            };
            let mut spans = vec![
                Span::styled(format!("{:<12}", format!("{}:", LABELS[i])), label_style),
                Span::raw("[ "),
                Span::styled(form.fields[i].clone(), value_style),
                Span::raw(" ]"),
            ];
            if i == super::form::CALENDAR
                && let Some(cal) = app.store.config.find_calendar(&form.fields[i])
            {
                spans.push(Span::styled(
                    format!("  {}", cal.name),
                    Style::default().fg(super::views::parse_color(&cal.color)),
                ));
            }
            Line::from(spans)
        })
        .collect();
    lines.push(Line::from(""));
    lines.push(match &form.error {
        Some(e) => Line::from(Span::styled(format!("✗ {}", e), bold(Color::Red))),
        None => Line::from(""),
    });
    lines.push(Line::from(Span::styled(
        "[Tab] Next field  [←/→] Calendar  [Enter] Save  [Esc] Cancel",
        Style::default().fg(Color::DarkGray),
    )));
    f.render_widget(
        Paragraph::new(lines).block(modal_block(form.heading(), color)),
        area,
    );
}

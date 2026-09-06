use crate::store::ics::Event;
use chrono::Timelike;
use ratatui::layout::Rect;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PositionedEvent<'a> {
    pub event: &'a Event,
    pub rect: Rect,
    pub is_visible: bool,
}

pub struct TimelineLayout;

impl TimelineLayout {
    pub const ROWS_PER_HOUR: u16 = 4; // Each terminal row is exactly 15 minutes!
    pub const TOTAL_ROWS: u16 = 24 * Self::ROWS_PER_HOUR; // 96 rows
    pub const TOTAL_MINUTES: i64 = 1440; // 24 hours * 60 minutes

    /// Builds the lines for the timeline given visible height and scroll row offset.
    /// Each row is EXACTLY 15 minutes.
    /// Every hour has 4 rows: `HH:00`, `  ·` (:15), `  ·` (:30), `  ·` (:45).
    /// All hour gaps are 100% identical!
    pub fn build_timeline_lines(visible_height: u16, scroll_row: u16) -> Vec<ratatui::text::Line<'static>> {
        let mut lines = Vec::with_capacity(visible_height as usize);
        for i in 0..visible_height {
            let row = scroll_row + i;
            if row >= Self::TOTAL_ROWS {
                lines.push(ratatui::text::Line::from(ratatui::text::Span::raw("   ")));
                continue;
            }
            let hour = row / Self::ROWS_PER_HOUR;
            let slot = row % Self::ROWS_PER_HOUR;
            match slot {
                0 => {
                    lines.push(ratatui::text::Line::from(ratatui::text::Span::styled(
                        format!("{:02}:00", hour),
                        ratatui::style::Style::default().fg(ratatui::style::Color::DarkGray),
                    )));
                }
                1 | 3 => {
                    lines.push(ratatui::text::Line::from(ratatui::text::Span::styled(
                        "  ·",
                        ratatui::style::Style::default().fg(ratatui::style::Color::Rgb(70, 70, 70)),
                    )));
                }
                2 => {
                    lines.push(ratatui::text::Line::from(ratatui::text::Span::styled(
                        "  ·",
                        ratatui::style::Style::default().fg(ratatui::style::Color::Rgb(95, 95, 95)),
                    )));
                }
                _ => unreachable!(),
            }
        }
        lines
    }

    /// Calculate Rect for each event within a day column mapped to the 15-minute row timeline.
    /// Each terminal row is exactly 15 minutes.
    /// Supports multi-event overlap clustering (columns split width).
    /// Guarantees minimum height of 2 rows so time and title are always clearly visible.
    pub fn layout_day_events<'a>(
        events: &[&'a Event],
        column_inner: Rect,
        scroll_row: u16,
    ) -> Vec<PositionedEvent<'a>> {
        if events.is_empty() || column_inner.height == 0 || column_inner.width == 0 {
            return Vec::new();
        }

        // Filter out all-day events
        let timed_events: Vec<&'a Event> = events.iter().copied().filter(|e| !e.all_day).collect();

        // 1. Group overlapping events into clusters
        let mut clusters: Vec<Vec<&'a Event>> = Vec::new();
        for ev in &timed_events {
            let mut placed = false;
            for cluster in &mut clusters {
                if cluster.iter().any(|other| events_overlap(ev, other)) {
                    cluster.push(ev);
                    placed = true;
                    break;
                }
            }
            if !placed {
                clusters.push(vec![ev]);
            }
        }

        let mut positioned = Vec::new();

        for cluster in clusters {
            let cluster_len = cluster.len() as u16;
            let sub_col_width = column_inner.width / cluster_len.max(1);

            for (slot_idx, ev) in cluster.into_iter().enumerate() {
                let start_mins = (ev.start.time().hour() as i64) * 60 + (ev.start.time().minute() as i64);
                let dur_mins = ev.duration_minutes().max(15);

                let start_row = start_mins / 15;
                let dur_rows = (dur_mins / 15).max(1);

                let rel_row = start_row - (scroll_row as i64);
                let y = column_inner.y as i64 + rel_row;
                let max_y = (column_inner.y + column_inner.height) as i64;
                let height_rows = dur_rows.max(2) as u16;

                let (clamped_y, clamped_h, is_visible) = if y + (height_rows as i64) <= (column_inner.y as i64) || y >= max_y {
                    (column_inner.y, 0, false)
                } else {
                    let top = y.max(column_inner.y as i64) as u16;
                    let bottom = (y + height_rows as i64).min(max_y) as u16;
                    let h = bottom.saturating_sub(top);
                    (top, h, h >= 1)
                };

                let x = column_inner.x + (slot_idx as u16 * sub_col_width);
                let w = if slot_idx == (cluster_len as usize - 1) {
                    column_inner.width.saturating_sub(slot_idx as u16 * sub_col_width)
                } else {
                    sub_col_width
                };

                positioned.push(PositionedEvent {
                    event: ev,
                    rect: Rect {
                        x,
                        y: clamped_y,
                        width: w.max(1),
                        height: clamped_h,
                    },
                    is_visible,
                });
            }
        }

        positioned
    }
}

fn events_overlap(a: &Event, b: &Event) -> bool {
    let a_start = a.start.time();
    let a_end = a.end.time();
    let b_start = b.start.time();
    let b_end = b.end.time();

    !(a_end <= b_start || a_start >= b_end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDate, NaiveDateTime, NaiveTime};

    #[test]
    fn test_timeline_positioning_basic() {
        let d = NaiveDate::from_ymd_opt(2026, 9, 8).unwrap();
        let ev1 = Event::new(
            "1".to_string(),
            "default".to_string(),
            "Morning Run".to_string(),
            NaiveDateTime::new(d, NaiveTime::from_hms_opt(8, 0, 0).unwrap()),
            NaiveDateTime::new(d, NaiveTime::from_hms_opt(9, 0, 0).unwrap()),
        );

        let col = Rect {
            x: 10,
            y: 5,
            width: 30,
            height: 48,
        };

        // At 8:00 (480 mins) with scroll_row 32 (8:00):
        // rel_row = 32 - 32 = 0 -> y = col.y + 0 = 5
        let positioned = TimelineLayout::layout_day_events(&[&ev1], col, 32);
        assert_eq!(positioned.len(), 1);
        assert!(positioned[0].is_visible);
        assert_eq!(positioned[0].rect.y, 5);
        assert_eq!(positioned[0].rect.height, 4); // 1h = 4 rows
    }

    #[test]
    fn test_timeline_sliding_time() {
        let d = NaiveDate::from_ymd_opt(2026, 9, 8).unwrap();
        let mut ev1 = Event::new(
            "1".to_string(),
            "default".to_string(),
            "Meeting".to_string(),
            NaiveDateTime::new(d, NaiveTime::from_hms_opt(8, 0, 0).unwrap()),
            NaiveDateTime::new(d, NaiveTime::from_hms_opt(9, 0, 0).unwrap()),
        );

        let col = Rect {
            x: 10,
            y: 0,
            width: 30,
            height: 48,
        };

        // At 8:00 in scroll_row 0: 480 / 15 = 32
        let positioned = TimelineLayout::layout_day_events(&[&ev1], col, 0);
        assert_eq!(positioned[0].rect.y, 32);

        // Shift by 15 mins -> 8:15 (495 / 15 = 33): exactly 1 row lower!
        ev1.shift_time(15);
        let positioned2 = TimelineLayout::layout_day_events(&[&ev1], col, 0);
        assert_eq!(positioned2[0].rect.y, 33);

        // Shift by 45 mins -> 9:00 (540 / 15 = 36): exactly 3 rows lower!
        ev1.shift_time(45);
        let positioned3 = TimelineLayout::layout_day_events(&[&ev1], col, 0);
        assert_eq!(positioned3[0].rect.y, 36);
    }

    #[test]
    fn test_timeline_lines_00_to_23_no_repetition() {
        // Visible height = 48 lines starting from scroll_row 0 (00:00)
        let lines_48 = TimelineLayout::build_timeline_lines(48, 0);
        assert_eq!(lines_48.len(), 48);
        assert_eq!(lines_48[0].spans[0].content, "00:00");
        assert_eq!(lines_48[1].spans[0].content, "  ·"); // :15
        assert_eq!(lines_48[2].spans[0].content, "  ·"); // :30
        assert_eq!(lines_48[3].spans[0].content, "  ·"); // :45
        assert_eq!(lines_48[4].spans[0].content, "01:00");

        // Full 96 lines from 00:00 to 23:45
        let lines_96 = TimelineLayout::build_timeline_lines(96, 0);
        assert_eq!(lines_96.len(), 96);
        assert_eq!(lines_96[0].spans[0].content, "00:00");
        assert_eq!(lines_96[92].spans[0].content, "23:00");
        assert_eq!(lines_96[95].spans[0].content, "  ·");
    }
}

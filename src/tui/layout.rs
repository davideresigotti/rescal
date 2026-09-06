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
    pub const TOTAL_MINUTES: i64 = 1440; // 24 hours * 60 minutes

    /// Builds the lines for the fixed 00:00 to 23:00 timeline spanning the full available height.
    /// Utilizes 100% of the available vertical space: generates exactly `height` lines.
    /// Hours never repeat, and span from 00:00 at top to 23:00 near bottom.
    /// When height >= 48, half-hour midpoint tick marks (`  ·`) are placed uniformly.
    pub fn build_timeline_lines(height: u16) -> Vec<ratatui::text::Line<'static>> {
        let h_usize = height as usize;
        if h_usize == 0 {
            return Vec::new();
        }

        let mut lines = Vec::with_capacity(h_usize);
        let mut hour_at_row = vec![None; h_usize];
        let mut half_at_row = vec![false; h_usize];

        for h in 0..24 {
            let r = (h * h_usize) / 24;
            if r < h_usize && hour_at_row[r].is_none() {
                hour_at_row[r] = Some(h as u32);
            }
            if h_usize >= 48 {
                let r_half = ((h * 60 + 30) * h_usize) / 1440;
                if r_half < h_usize {
                    half_at_row[r_half] = true;
                }
            }
        }

        for r in 0..h_usize {
            if let Some(h) = hour_at_row[r] {
                lines.push(ratatui::text::Line::from(ratatui::text::Span::styled(
                    format!("{:02}:00", h),
                    ratatui::style::Style::default().fg(ratatui::style::Color::DarkGray),
                )));
            } else if half_at_row[r] {
                lines.push(ratatui::text::Line::from(ratatui::text::Span::styled(
                    "  ·",
                    ratatui::style::Style::default().fg(ratatui::style::Color::Rgb(80, 80, 80)),
                )));
            } else {
                lines.push(ratatui::text::Line::from(ratatui::text::Span::raw("   ")));
            }
        }

        lines
    }

    /// Calculate Rect for each event within a day column mapped to the 00:00..24:00 timeline.
    /// Supports multi-event overlap clustering (columns split width).
    /// Guarantees minimum height of 2 rows so time and title are always clearly visible.
    pub fn layout_day_events<'a>(
        events: &[&'a Event],
        column_inner: Rect,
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
        let h_i64 = column_inner.height as i64;

        for cluster in clusters {
            let cluster_len = cluster.len() as u16;
            let sub_col_width = column_inner.width / cluster_len.max(1);

            for (slot_idx, ev) in cluster.into_iter().enumerate() {
                let start_mins = (ev.start.time().hour() as i64) * 60 + (ev.start.time().minute() as i64);
                let dur_mins = ev.duration_minutes().max(15);

                let row_offset = (start_mins * h_i64) / Self::TOTAL_MINUTES;
                let height_rows = ((dur_mins * h_i64) / Self::TOTAL_MINUTES).max(2) as u16;

                let y = column_inner.y as i64 + row_offset;
                let max_y = (column_inner.y + column_inner.height) as i64;

                let (clamped_y, clamped_h, is_visible) = if y >= max_y {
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
            height: 24,
        };

        let positioned = TimelineLayout::layout_day_events(&[&ev1], col);
        assert_eq!(positioned.len(), 1);
        assert!(positioned[0].is_visible);
        // At 8:00 (480 mins) in height 24: row_offset = (480 * 24) / 1440 = 8
        // col.y = 5 -> y = 5 + 8 = 13
        assert_eq!(positioned[0].rect.y, 13);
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

        // At 8:00 in height 48: (480 * 48) / 1440 = 16
        let positioned = TimelineLayout::layout_day_events(&[&ev1], col);
        assert_eq!(positioned[0].rect.y, 16);

        // Shift by 60 mins -> 9:00: (540 * 48) / 1440 = 18 (2 rows lower)
        ev1.shift_time(60);
        let positioned2 = TimelineLayout::layout_day_events(&[&ev1], col);
        assert_eq!(positioned2[0].rect.y, 18);
    }

    #[test]
    fn test_timeline_lines_00_to_23_no_repetition() {
        // Height = 24: exactly 24 lines, 00:00 to 23:00
        let lines_24 = TimelineLayout::build_timeline_lines(24);
        assert_eq!(lines_24.len(), 24);
        assert_eq!(lines_24[0].spans[0].content, "00:00");
        assert_eq!(lines_24[23].spans[0].content, "23:00");

        // Verify all 24 hours appear and no hour is repeated
        let mut seen_hours = std::collections::HashSet::new();
        for line in &lines_24 {
            let s = line.spans[0].content.as_ref();
            if s.ends_with(":00") {
                let inserted = seen_hours.insert(s.to_string());
                assert!(inserted, "Duplicate hour detected: {}", s);
            }
        }
        assert_eq!(seen_hours.len(), 24);

        // Height = 50: exactly 50 lines, no hour repeated, starts at 00:00
        let lines_50 = TimelineLayout::build_timeline_lines(50);
        assert_eq!(lines_50.len(), 50);
        assert_eq!(lines_50[0].spans[0].content, "00:00");

        let mut seen_50 = std::collections::HashSet::new();
        for line in &lines_50 {
            let s = line.spans[0].content.as_ref();
            if s.ends_with(":00") {
                let inserted = seen_50.insert(s.to_string());
                assert!(inserted, "Duplicate hour detected in height 50: {}", s);
            }
        }
        assert_eq!(seen_50.len(), 24);
    }
}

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

    /// Calculates the number of rows per hour based on the visible timeline window height.
    /// Never drops below 4 rows/hour (1 row = 15 minutes), ensuring high resolution event rendering.
    /// On short windows, the content becomes smoothly scrollable rather than cramming rows.
    /// On tall windows (> 96 rows), scales up dynamically to utilize the full height.
    #[inline]
    pub fn rows_per_hour(visible_height: u16) -> u16 {
        if visible_height == 0 {
            return 4;
        }
        visible_height.div_ceil(24).clamp(4, 12)
    }

    #[inline]
    pub fn total_rows(visible_height: u16) -> u16 {
        24 * Self::rows_per_hour(visible_height)
    }

    /// Builds the lines for the timeline given visible height, scroll row offset, and rows_per_hour.
    /// Every hour has exactly `rows_per_hour` rows: `HH:00` followed by symmetric `  ·` dots.
    /// All hour gaps are 100% identical!
    pub fn build_timeline_lines(
        visible_height: u16,
        scroll_row: u16,
        rows_per_hour: u16,
    ) -> Vec<ratatui::text::Line<'static>> {
        let rph = rows_per_hour.max(1);
        let total_rows = 24 * rph;
        let mut lines = Vec::with_capacity(visible_height as usize);
        for i in 0..visible_height {
            let row = scroll_row + i;
            if row >= total_rows {
                lines.push(ratatui::text::Line::from(ratatui::text::Span::raw("   ")));
                continue;
            }
            let hour = row / rph;
            let slot = row % rph;
            if slot == 0 {
                lines.push(ratatui::text::Line::from(ratatui::text::Span::styled(
                    format!("{:02}:00", hour),
                    ratatui::style::Style::default().fg(ratatui::style::Color::DarkGray),
                )));
            } else {
                let is_half = rph >= 2 && slot == rph / 2;
                let color = if is_half {
                    ratatui::style::Color::Rgb(95, 95, 95)
                } else {
                    ratatui::style::Color::Rgb(70, 70, 70)
                };
                lines.push(ratatui::text::Line::from(ratatui::text::Span::styled(
                    "  ·",
                    ratatui::style::Style::default().fg(color),
                )));
            }
        }
        lines
    }

    /// Calculate Rect for each event within a day column mapped to the timeline.
    /// Supports multi-event overlap clustering (sweep-line, handles transitive overlaps).
    /// Guarantees minimum height of 2 rows so time and title are always clearly visible.
    pub fn layout_day_events<'a>(
        events: &[&'a Event],
        column_inner: Rect,
        scroll_row: u16,
        rows_per_hour: u16,
    ) -> Vec<PositionedEvent<'a>> {
        Self::layout_day_events_inner(events, None, column_inner, scroll_row, rows_per_hour)
    }

    /// Calculate Rect for each event clipped to `date` (00:00..=24:00),
    /// correctly rendering overnight / midnight-crossing events on each day they span.
    pub fn layout_day_events_for_date<'a>(
        events: &[&'a Event],
        date: chrono::NaiveDate,
        column_inner: Rect,
        scroll_row: u16,
        rows_per_hour: u16,
    ) -> Vec<PositionedEvent<'a>> {
        Self::layout_day_events_inner(events, Some(date), column_inner, scroll_row, rows_per_hour)
    }

    fn layout_day_events_inner<'a>(
        events: &[&'a Event],
        clip_date: Option<chrono::NaiveDate>,
        column_inner: Rect,
        scroll_row: u16,
        rows_per_hour: u16,
    ) -> Vec<PositionedEvent<'a>> {
        if events.is_empty() || column_inner.height == 0 || column_inner.width == 0 {
            return Vec::new();
        }

        let rph = rows_per_hour.max(1) as i64;

        // Compute effective [start_mins, end_mins] on the target day for timed events.
        let mut items: Vec<(&'a Event, i64, i64)> = events
            .iter()
            .copied()
            .filter(|e| !e.all_day)
            .map(|e| {
                let (eff_start, eff_end) = if let Some(date) = clip_date {
                    let s = if e.start.date() < date {
                        0
                    } else {
                        (e.start.time().hour() as i64) * 60 + (e.start.time().minute() as i64)
                    };
                    let en = if e.end.date() > date {
                        Self::TOTAL_MINUTES
                    } else {
                        (e.end.time().hour() as i64) * 60 + (e.end.time().minute() as i64)
                    };
                    let clamped_end = if en <= s {
                        (s + 15).min(Self::TOTAL_MINUTES)
                    } else {
                        en
                    };
                    (s, clamped_end)
                } else {
                    let s = (e.start.time().hour() as i64) * 60 + (e.start.time().minute() as i64);
                    let dur = e.duration_minutes().max(15);
                    (s, s + dur)
                };
                (e, eff_start, eff_end)
            })
            .collect();

        if items.is_empty() {
            return Vec::new();
        }

        // Sort by effective start, then end, so sweep-line clustering catches transitive overlaps.
        items.sort_by_key(|&(_, s, en)| (s, en));

        let mut clusters: Vec<Vec<(&'a Event, i64, i64)>> = Vec::new();
        let mut cluster_max_end: i64 = 0;

        for item in items {
            let (_, s, en) = item;
            if let Some(current) = clusters.last_mut()
                && s < cluster_max_end
            {
                current.push(item);
                cluster_max_end = cluster_max_end.max(en);
            } else {
                cluster_max_end = en;
                clusters.push(vec![item]);
            }
        }

        let mut positioned = Vec::with_capacity(events.len());

        for cluster in clusters {
            let cluster_len = cluster.len() as u16;
            let sub_col_width = column_inner.width / cluster_len.max(1);

            for (slot_idx, (ev, start_mins, end_mins)) in cluster.into_iter().enumerate() {
                let dur_mins = (end_mins - start_mins).max(15);

                let start_row = (start_mins * rph) / 60;
                let dur_rows = ((dur_mins * rph) / 60).max(1);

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

        // At 8:00 (480 mins) with scroll_row 32 (8:00) and rows_per_hour = 4:
        // rel_row = 32 - 32 = 0 -> y = col.y + 0 = 5
        let positioned = TimelineLayout::layout_day_events(&[&ev1], col, 32, 4);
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

        // At 8:00 in scroll_row 0 with rows_per_hour = 4: 480 * 4 / 60 = 32
        let positioned = TimelineLayout::layout_day_events(&[&ev1], col, 0, 4);
        assert_eq!(positioned[0].rect.y, 32);

        // Shift by 15 mins -> 8:15 (495 * 4 / 60 = 33): exactly 1 row lower!
        ev1.shift_time(15);
        let positioned2 = TimelineLayout::layout_day_events(&[&ev1], col, 0, 4);
        assert_eq!(positioned2[0].rect.y, 33);

        // Shift by 45 mins -> 9:00 (540 * 4 / 60 = 36): exactly 3 rows lower!
        ev1.shift_time(45);
        let positioned3 = TimelineLayout::layout_day_events(&[&ev1], col, 0, 4);
        assert_eq!(positioned3[0].rect.y, 36);
    }

    #[test]
    fn test_timeline_lines_00_to_23_no_repetition() {
        // Visible height = 48 lines starting from scroll_row 0 (00:00) with rows_per_hour = 2
        let lines_48 = TimelineLayout::build_timeline_lines(48, 0, 2);
        assert_eq!(lines_48.len(), 48);
        assert_eq!(lines_48[0].spans[0].content, "00:00");
        assert_eq!(lines_48[1].spans[0].content, "  ·"); // :30
        assert_eq!(lines_48[2].spans[0].content, "01:00");

        // Full 96 lines from 00:00 to 23:45 with rows_per_hour = 4
        let lines_96 = TimelineLayout::build_timeline_lines(96, 0, 4);
        assert_eq!(lines_96.len(), 96);
        assert_eq!(lines_96[0].spans[0].content, "00:00");
        assert_eq!(lines_96[92].spans[0].content, "23:00");
        assert_eq!(lines_96[95].spans[0].content, "  ·");
    }

    #[test]
    fn test_dynamic_rows_per_hour() {
        assert_eq!(TimelineLayout::rows_per_hour(0), 4);
        assert_eq!(TimelineLayout::rows_per_hour(20), 4); // Clamped to 4 on short window
        assert_eq!(TimelineLayout::rows_per_hour(24), 4);
        assert_eq!(TimelineLayout::rows_per_hour(48), 4);
        assert_eq!(TimelineLayout::rows_per_hour(72), 4);
        assert_eq!(TimelineLayout::rows_per_hour(75), 4);
        assert_eq!(TimelineLayout::rows_per_hour(96), 4);
        assert_eq!(TimelineLayout::rows_per_hour(120), 5); // Scales up on tall window
        assert_eq!(TimelineLayout::rows_per_hour(144), 6);
    }
}

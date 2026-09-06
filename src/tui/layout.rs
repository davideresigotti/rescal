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
    pub const ROWS_PER_HOUR: u16 = 2; // Each terminal row is 30 minutes

    /// Calculate the fixed timeline start hour so that the timeline uses
    /// the full vertical size of the available window without unused space.
    pub fn calculate_start_hour(available_height: u16, configured_start: u32) -> u32 {
        let hours_fit = (available_height / Self::ROWS_PER_HOUR) as u32;
        if hours_fit >= 24 {
            0
        } else if configured_start + hours_fit > 24 {
            24_u32.saturating_sub(hours_fit)
        } else {
            configured_start
        }
    }

    /// Calculate Rect for each event within a day column.
    /// Supports multi-event overlap clustering (columns split width).
    pub fn layout_day_events<'a>(
        events: &[&'a Event],
        column_inner: Rect,
        start_hour: u32,
    ) -> Vec<PositionedEvent<'a>> {
        if events.is_empty() || column_inner.height == 0 || column_inner.width == 0 {
            return Vec::new();
        }

        // Filter out all-day events (they can be displayed in a header or top row)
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
        let start_minutes = (start_hour as i64) * 60;

        for cluster in clusters {
            let cluster_len = cluster.len() as u16;
            let sub_col_width = column_inner.width / cluster_len.max(1);

            for (slot_idx, ev) in cluster.into_iter().enumerate() {
                let start_mins = (ev.start.time().hour() as i64) * 60 + (ev.start.time().minute() as i64);
                let dur_mins = ev.duration_minutes().max(15);
                let rel_mins = start_mins - start_minutes;

                let row_offset = (rel_mins * (Self::ROWS_PER_HOUR as i64)) / 60;
                let height_rows = ((dur_mins * (Self::ROWS_PER_HOUR as i64)) / 60).max(2) as u16;

                let y = column_inner.y as i64 + row_offset;
                let max_y = (column_inner.y + column_inner.height) as i64;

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
            height: 20,
        };

        let positioned = TimelineLayout::layout_day_events(&[&ev1], col, 8);
        assert_eq!(positioned.len(), 1);
        assert!(positioned[0].is_visible);
        assert_eq!(positioned[0].rect.y, 5); // at 8:00 with scroll_hour 8, y = 5
        assert_eq!(positioned[0].rect.height, 2); // 1h = 2 rows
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
            y: 5,
            width: 30,
            height: 20,
        };

        // Shift by 30 mins (1 row down)
        ev1.shift_time(30);
        let positioned = TimelineLayout::layout_day_events(&[&ev1], col, 8);
        assert_eq!(positioned[0].rect.y, 6); // 1 row lower!

        // Shift by 60 mins (2 rows down)
        ev1.shift_time(30);
        let positioned2 = TimelineLayout::layout_day_events(&[&ev1], col, 8);
        assert_eq!(positioned2[0].rect.y, 7); // 2 rows lower!
    }

    #[test]
    fn test_calculate_start_hour_full_height() {
        // Height = 24 rows -> 12 hours fit -> 8..20
        assert_eq!(TimelineLayout::calculate_start_hour(24, 8), 8);
        // Height = 36 rows -> 18 hours fit -> 6..24
        assert_eq!(TimelineLayout::calculate_start_hour(36, 8), 6);
        // Height = 48 rows -> 24 hours fit -> 0..24
        assert_eq!(TimelineLayout::calculate_start_hour(48, 8), 0);
    }
}

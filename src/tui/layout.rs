//! Vertical timeline geometry shared by the Day and Week views.
//!
//! The 24-hour day is mapped onto `rows_per_hour * 24` terminal rows (never
//! fewer than 4 rows per hour, i.e. 15-minute resolution) and scrolled by
//! `scroll_row`. Overlapping events are packed into side-by-side lanes.

use crate::store::Occurrence;
use chrono::NaiveDate;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

/// Rows per hour for a viewport of `visible` rows: at least 4 (15-minute
/// rows), growing on tall terminals so the whole day can fill the screen.
pub fn rows_per_hour(visible: u16) -> u16 {
    if visible == 0 {
        return 4;
    }
    visible.div_ceil(24).clamp(4, 12)
}

pub fn total_rows(visible: u16) -> u16 {
    24 * rows_per_hour(visible)
}

/// Row index (from midnight) of a minute offset.
pub fn row_of(minutes: i64, rows_per_hour: u16) -> i64 {
    minutes * i64::from(rows_per_hour) / 60
}

/// Hour labels (`HH:00`) and quarter dots for the visible rows.
pub fn axis_lines(visible: u16, scroll_row: u16, rows_per_hour: u16) -> Vec<Line<'static>> {
    let rph = rows_per_hour.max(1);
    (0..visible)
        .map(|i| {
            let row = scroll_row + i;
            if row >= 24 * rph {
                return Line::from("");
            }
            let (hour, slot) = (row / rph, row % rph);
            if slot == 0 {
                Line::from(Span::styled(
                    format!("{:02}:00", hour),
                    Style::default().fg(Color::DarkGray),
                ))
            } else {
                let shade = if slot == rph / 2 { 95 } else { 70 };
                Line::from(Span::styled(
                    "  ·",
                    Style::default().fg(Color::Rgb(shade, shade, shade)),
                ))
            }
        })
        .collect()
}

/// A timed occurrence placed inside a day column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placed {
    /// Index into the occurrence slice passed to [`layout_day`].
    pub index: usize,
    pub rect: Rect,
}

/// Lays out the timed occurrences of `day` inside `area` (the column's
/// timeline region). Events shorter than two rows are drawn two rows tall so
/// the time and title stay readable; events scrolled out of view are omitted.
pub fn layout_day(
    occurrences: &[Occurrence],
    day: NaiveDate,
    area: Rect,
    scroll_row: u16,
    rows_per_hour: u16,
) -> Vec<Placed> {
    if area.width == 0 || area.height == 0 {
        return Vec::new();
    }
    let rph = rows_per_hour.max(1);
    // (index, start_row, end_row) in absolute timeline rows.
    let mut spans: Vec<(usize, i64, i64)> = occurrences
        .iter()
        .enumerate()
        .filter(|(_, o)| !o.event.all_day)
        .filter_map(|(i, o)| {
            let (start, end) = o.minutes_on(day)?;
            let top = row_of(start, rph);
            let bottom = row_of(end.max(start + 15), rph).max(top + 2);
            Some((i, top, bottom))
        })
        .collect();
    spans.sort_by_key(|&(i, top, bottom)| (top, std::cmp::Reverse(bottom), i));

    // Group into clusters of transitively overlapping events, then assign lanes.
    let mut placed = Vec::new();
    let mut cluster: Vec<(usize, i64, i64, usize)> = Vec::new();
    let mut cluster_end = i64::MIN;
    let flush = |cluster: &mut Vec<(usize, i64, i64, usize)>, placed: &mut Vec<Placed>| {
        let lanes = cluster.iter().map(|c| c.3 + 1).max().unwrap_or(1) as u16;
        let lane_width = (area.width / lanes).max(1);
        for &(index, top, bottom, lane) in cluster.iter() {
            let lane = lane as u16;
            let x = area.x + (lane * lane_width).min(area.width.saturating_sub(1));
            let width = if lane + 1 == lanes {
                area.width.saturating_sub(lane * lane_width)
            } else {
                lane_width
            };
            let y0 = top - i64::from(scroll_row);
            let y1 = bottom - i64::from(scroll_row);
            let (clip_top, clip_bottom) = (y0.max(0), y1.min(i64::from(area.height)));
            if clip_bottom - clip_top < 1 {
                continue;
            }
            placed.push(Placed {
                index,
                rect: Rect {
                    x,
                    y: area.y + clip_top as u16,
                    width: width.max(1),
                    height: (clip_bottom - clip_top) as u16,
                },
            });
        }
        cluster.clear();
    };
    for (index, top, bottom) in spans {
        if top >= cluster_end && !cluster.is_empty() {
            flush(&mut cluster, &mut placed);
        }
        let mut lane = 0;
        while cluster.iter().any(|c| c.3 == lane && c.2 > top) {
            lane += 1;
        }
        cluster.push((index, top, bottom, lane));
        cluster_end = if cluster.len() == 1 {
            bottom
        } else {
            cluster_end.max(bottom)
        };
    }
    flush(&mut cluster, &mut placed);
    placed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Event;
    use chrono::NaiveDateTime;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
    }

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 9, 8).unwrap()
    }

    fn occ(e: &Event) -> Occurrence<'_> {
        Occurrence {
            event: e,
            start: e.start,
            end: e.end,
        }
    }

    const COLUMN: Rect = Rect {
        x: 10,
        y: 5,
        width: 30,
        height: 48,
    };

    #[test]
    fn rows_per_hour_scales() {
        assert_eq!(rows_per_hour(0), 4);
        assert_eq!(rows_per_hour(48), 4);
        assert_eq!(rows_per_hour(96), 4);
        assert_eq!(rows_per_hour(120), 5);
        assert_eq!(rows_per_hour(144), 6);
        assert_eq!(rows_per_hour(1000), 12);
    }

    #[test]
    fn positions_follow_time_and_scroll() {
        let mut e = Event::new("c", "Run", at("2026-09-08 08:00"), at("2026-09-08 09:00"));
        let placed = layout_day(&[occ(&e)], day(), COLUMN, 32, 4);
        assert_eq!(placed[0].rect.y, 5);
        assert_eq!(placed[0].rect.height, 4);
        assert_eq!(
            layout_day(&[occ(&e)], day(), COLUMN, 0, 4)[0].rect.y,
            5 + 32
        );
        e.shift_minutes(15);
        assert_eq!(
            layout_day(&[occ(&e)], day(), COLUMN, 0, 4)[0].rect.y,
            5 + 33
        );
    }

    #[test]
    fn overlapping_events_share_width_in_lanes() {
        let a = Event::new("c", "A", at("2026-09-08 10:00"), at("2026-09-08 12:00"));
        let b = Event::new("c", "B", at("2026-09-08 10:30"), at("2026-09-08 11:00"));
        let c = Event::new("c", "C", at("2026-09-08 11:00"), at("2026-09-08 11:30"));
        let d = Event::new("c", "D", at("2026-09-08 13:00"), at("2026-09-08 14:00"));
        let list = [occ(&a), occ(&b), occ(&c), occ(&d)];
        let placed = layout_day(&list, day(), COLUMN, 32, 4);
        let rect = |i: usize| placed.iter().find(|p| p.index == i).unwrap().rect;
        assert_eq!(rect(0).width, 15);
        assert_eq!(rect(1).x, 25, "B in the second lane");
        assert_eq!(rect(2).x, 25, "C reuses B's lane once B ended");
        assert_eq!(rect(3).width, 30, "D is alone");
    }

    #[test]
    fn hidden_and_all_day_events_are_skipped() {
        let early = Event::new("c", "Early", at("2026-09-08 01:00"), at("2026-09-08 02:00"));
        let mut holiday = Event::new(
            "c",
            "Holiday",
            at("2026-09-08 00:00"),
            at("2026-09-09 00:00"),
        );
        holiday.all_day = true;
        assert!(layout_day(&[occ(&early), occ(&holiday)], day(), COLUMN, 40, 4).is_empty());
    }

    #[test]
    fn axis_labels() {
        let lines = axis_lines(96, 0, 4);
        assert_eq!(lines[0].spans[0].content, "00:00");
        assert_eq!(lines[1].spans[0].content, "  ·");
        assert_eq!(lines[92].spans[0].content, "23:00");
        assert_eq!(axis_lines(3, 95, 4)[2].spans.len(), 0);
    }
}

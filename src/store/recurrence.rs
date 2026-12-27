//! RRULE evaluation (RFC 5545 §3.3.10) for the subset calendars use in
//! practice: DAILY / WEEKLY / MONTHLY / YEARLY with INTERVAL, COUNT, UNTIL,
//! BYDAY (including ordinals such as `2MO` or `-1FR`), BYMONTHDAY and BYMONTH.

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Weekday};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecurrenceRule {
    pub freq: Freq,
    pub interval: u32,
    pub count: Option<u32>,
    pub until: Option<NaiveDate>,
    /// `(ordinal, weekday)`; ordinal 0 means "every".
    pub by_day: Vec<(i8, Weekday)>,
    pub by_month_day: Vec<i8>,
    pub by_month: Vec<u32>,
}

/// Safety bound when walking a COUNT-limited series.
const MAX_SCAN_DAYS: i64 = 366 * 100;

impl RecurrenceRule {
    pub fn parse(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        let raw = raw.strip_prefix("RRULE:").unwrap_or(raw);
        let mut freq = None;
        let mut rule = Self {
            freq: Freq::Daily,
            interval: 1,
            count: None,
            until: None,
            by_day: Vec::new(),
            by_month_day: Vec::new(),
            by_month: Vec::new(),
        };
        for part in raw.split(';') {
            let Some((key, val)) = part.split_once('=') else {
                continue;
            };
            let val = val.trim();
            match key.trim().to_ascii_uppercase().as_str() {
                "FREQ" => {
                    freq = match val.to_ascii_uppercase().as_str() {
                        "DAILY" => Some(Freq::Daily),
                        "WEEKLY" => Some(Freq::Weekly),
                        "MONTHLY" => Some(Freq::Monthly),
                        "YEARLY" => Some(Freq::Yearly),
                        _ => None,
                    }
                }
                "INTERVAL" => rule.interval = val.parse::<u32>().ok()?.max(1),
                "COUNT" => rule.count = Some(val.parse().ok()?),
                "UNTIL" => rule.until = NaiveDate::parse_from_str(val.get(..8)?, "%Y%m%d").ok(),
                "BYDAY" => {
                    for d in val.split(',') {
                        let d = d.trim().to_ascii_uppercase();
                        if d.len() < 2 {
                            return None;
                        }
                        let (num, day) = d.split_at(d.len() - 2);
                        let ordinal = if num.is_empty() { 0 } else { num.parse().ok()? };
                        rule.by_day.push((ordinal, parse_weekday(day)?));
                    }
                }
                "BYMONTHDAY" => {
                    for d in val.split(',') {
                        rule.by_month_day.push(d.trim().parse().ok()?);
                    }
                }
                "BYMONTH" => {
                    for m in val.split(',') {
                        rule.by_month.push(m.trim().parse().ok()?);
                    }
                }
                _ => {}
            }
        }
        rule.freq = freq?;
        Some(rule)
    }

    /// Last occurrence date, if the series is bounded (COUNT or UNTIL).
    pub fn last_date(&self, dtstart: NaiveDateTime) -> Option<NaiveDate> {
        let start = dtstart.date();
        if let Some(count) = self.count {
            let mut seen = 0;
            for day in start.iter_days().take(MAX_SCAN_DAYS as usize) {
                if self.until.is_some_and(|u| day > u) {
                    break;
                }
                if self.matches(start, day) {
                    seen += 1;
                    if seen >= count {
                        return Some(day);
                    }
                }
            }
            return self.until;
        }
        self.until
    }

    /// True if the series starting at `dtstart` has an occurrence on `date`.
    /// `last` is the precomputed [`Self::last_date`].
    pub fn occurs_on(
        &self,
        dtstart: NaiveDateTime,
        last: Option<NaiveDate>,
        date: NaiveDate,
    ) -> bool {
        let start = dtstart.date();
        date >= start && last.is_none_or(|l| date <= l) && self.matches(start, date)
    }

    fn matches(&self, start: NaiveDate, date: NaiveDate) -> bool {
        if date == start {
            return true;
        }
        if !self.by_month.is_empty() && !self.by_month.contains(&date.month()) {
            return false;
        }
        let interval = i64::from(self.interval);
        match self.freq {
            Freq::Daily => {
                (date - start).num_days() % interval == 0
                    && (self.by_day.is_empty()
                        || self.by_day.iter().any(|(_, w)| *w == date.weekday()))
                    && self.month_day_ok(date)
            }
            Freq::Weekly => {
                let week =
                    |d: NaiveDate| d - Duration::days(d.weekday().num_days_from_monday().into());
                let weeks = (week(date) - week(start)).num_days() / 7;
                weeks % interval == 0
                    && if self.by_day.is_empty() {
                        date.weekday() == start.weekday()
                    } else {
                        self.by_day.iter().any(|(_, w)| *w == date.weekday())
                    }
            }
            Freq::Monthly => {
                let months =
                    (date.year() - start.year()) * 12 + date.month() as i32 - start.month() as i32;
                months % self.interval as i32 == 0 && self.day_in_month_ok(start, date)
            }
            Freq::Yearly => {
                let years = date.year() - start.year();
                let month_ok = if self.by_month.is_empty() {
                    date.month() == start.month()
                } else {
                    true
                };
                years % self.interval as i32 == 0 && month_ok && self.day_in_month_ok(start, date)
            }
        }
    }

    fn month_day_ok(&self, date: NaiveDate) -> bool {
        self.by_month_day.is_empty()
            || self
                .by_month_day
                .iter()
                .any(|&d| month_day_matches(date, d))
    }

    /// Day selection inside a month for MONTHLY / YEARLY rules.
    fn day_in_month_ok(&self, start: NaiveDate, date: NaiveDate) -> bool {
        if !self.by_month_day.is_empty() {
            return self.month_day_ok(date)
                && (self.by_day.is_empty()
                    || self.by_day.iter().any(|(_, w)| *w == date.weekday()));
        }
        if !self.by_day.is_empty() {
            return self.by_day.iter().any(|&(ord, w)| {
                w == date.weekday() && (ord == 0 || weekday_ordinal_matches(date, ord))
            });
        }
        date.day() == start.day()
    }
}

fn parse_weekday(s: &str) -> Option<Weekday> {
    Some(match s {
        "MO" => Weekday::Mon,
        "TU" => Weekday::Tue,
        "WE" => Weekday::Wed,
        "TH" => Weekday::Thu,
        "FR" => Weekday::Fri,
        "SA" => Weekday::Sat,
        "SU" => Weekday::Sun,
        _ => return None,
    })
}

fn days_in_month(date: NaiveDate) -> u32 {
    let (y, m) = (date.year(), date.month());
    let next = if m == 12 {
        NaiveDate::from_ymd_opt(y + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(y, m + 1, 1)
    };
    next.map(|n| n.pred_opt().map_or(31, |l| l.day()))
        .unwrap_or(31)
}

/// `BYMONTHDAY` value match, supporting negative (from end of month) values.
fn month_day_matches(date: NaiveDate, wanted: i8) -> bool {
    let day = date.day() as i32;
    match wanted {
        w if w > 0 => day == i32::from(w),
        w if w < 0 => day == days_in_month(date) as i32 + i32::from(w) + 1,
        _ => false,
    }
}

/// True if `date` is the `ord`-th (negative: from the end) such weekday of its month.
fn weekday_ordinal_matches(date: NaiveDate, ord: i8) -> bool {
    let nth_from_start = (date.day() as i32 - 1) / 7 + 1;
    let nth_from_end = (days_in_month(date) as i32 - date.day() as i32) / 7 + 1;
    if ord > 0 {
        nth_from_start == i32::from(ord)
    } else {
        nth_from_end == -i32::from(ord)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn start(s: &str) -> NaiveDateTime {
        d(s).and_hms_opt(10, 0, 0).unwrap()
    }

    fn occurs(rule: &str, from: &str, on: &str) -> bool {
        let r = RecurrenceRule::parse(rule).unwrap();
        let s = start(from);
        r.occurs_on(s, r.last_date(s), d(on))
    }

    #[test]
    fn daily_with_interval_and_count() {
        assert!(occurs("FREQ=DAILY;INTERVAL=2", "2026-09-01", "2026-09-03"));
        assert!(!occurs("FREQ=DAILY;INTERVAL=2", "2026-09-01", "2026-09-02"));
        assert!(occurs("FREQ=DAILY;COUNT=3", "2026-09-01", "2026-09-03"));
        assert!(!occurs("FREQ=DAILY;COUNT=3", "2026-09-01", "2026-09-04"));
        assert!(!occurs("FREQ=DAILY", "2026-09-01", "2026-08-31"));
    }

    #[test]
    fn weekly_by_day_with_count() {
        // Mon/Wed from Mon 2026-09-07, 4 occurrences: 7, 9, 14, 16.
        let rule = "FREQ=WEEKLY;BYDAY=MO,WE;COUNT=4";
        assert!(occurs(rule, "2026-09-07", "2026-09-09"));
        assert!(occurs(rule, "2026-09-07", "2026-09-16"));
        assert!(!occurs(rule, "2026-09-07", "2026-09-21"));
        assert!(!occurs(rule, "2026-09-07", "2026-09-08"));
    }

    #[test]
    fn biweekly_counts_calendar_weeks() {
        let rule = "FREQ=WEEKLY;INTERVAL=2";
        assert!(occurs(rule, "2026-09-07", "2026-09-21"));
        assert!(!occurs(rule, "2026-09-07", "2026-09-14"));
    }

    #[test]
    fn monthly_variants() {
        assert!(occurs("FREQ=MONTHLY", "2026-01-15", "2026-03-15"));
        assert!(!occurs("FREQ=MONTHLY", "2026-01-15", "2026-03-16"));
        // Second Tuesday of the month.
        assert!(occurs("FREQ=MONTHLY;BYDAY=2TU", "2026-09-08", "2026-10-13"));
        assert!(!occurs(
            "FREQ=MONTHLY;BYDAY=2TU",
            "2026-09-08",
            "2026-10-20"
        ));
        // Last Friday.
        assert!(occurs(
            "FREQ=MONTHLY;BYDAY=-1FR",
            "2026-09-25",
            "2026-10-30"
        ));
        // Last day of the month.
        assert!(occurs(
            "FREQ=MONTHLY;BYMONTHDAY=-1",
            "2026-09-30",
            "2026-02-28".replace("2026", "2027").as_str()
        ));
    }

    #[test]
    fn yearly_and_until() {
        assert!(occurs("FREQ=YEARLY", "2024-02-10", "2030-02-10"));
        assert!(!occurs(
            "FREQ=YEARLY;UNTIL=20271231T000000Z",
            "2024-02-10",
            "2030-02-10"
        ));
        assert!(occurs(
            "FREQ=YEARLY;BYMONTH=11;BYDAY=4TH",
            "2026-11-26",
            "2027-11-25"
        ));
    }

    #[test]
    fn invalid_rules_are_rejected() {
        assert!(RecurrenceRule::parse("INTERVAL=2").is_none());
        assert!(RecurrenceRule::parse("FREQ=HOURLY").is_none());
        assert!(RecurrenceRule::parse("FREQ=WEEKLY;BYDAY=XX").is_none());
    }
}

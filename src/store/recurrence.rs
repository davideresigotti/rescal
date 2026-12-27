use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Weekday};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByDay {
    pub ordinal: Option<i8>,
    pub weekday: Weekday,
}

impl ByDay {
    fn parse(raw: &str) -> Option<Self> {
        let s = raw.trim();
        if s.len() < 2 {
            return None;
        }
        let wd_start = s.len() - 2;
        let wd_str = &s[wd_start..];
        let weekday = if wd_str.eq_ignore_ascii_case("MO") {
            Weekday::Mon
        } else if wd_str.eq_ignore_ascii_case("TU") {
            Weekday::Tue
        } else if wd_str.eq_ignore_ascii_case("WE") {
            Weekday::Wed
        } else if wd_str.eq_ignore_ascii_case("TH") {
            Weekday::Thu
        } else if wd_str.eq_ignore_ascii_case("FR") {
            Weekday::Fri
        } else if wd_str.eq_ignore_ascii_case("SA") {
            Weekday::Sat
        } else if wd_str.eq_ignore_ascii_case("SU") {
            Weekday::Sun
        } else {
            return None;
        };

        let ord_str = &s[..wd_start];
        let ordinal = if ord_str.is_empty() {
            None
        } else {
            let ord: i8 = ord_str.parse().ok()?;
            if ord == 0 || ord.unsigned_abs() > 53 {
                return None;
            }
            Some(ord)
        };

        Some(Self { ordinal, weekday })
    }

    fn matches_in_month(&self, date: NaiveDate) -> bool {
        if date.weekday() != self.weekday {
            return false;
        }
        let Some(ord) = self.ordinal else {
            return true;
        };
        if ord > 0 {
            let nth = ((date.day() - 1) / 7 + 1) as i8;
            nth == ord
        } else {
            let dim = days_in_month(date.year(), date.month());
            let nth_from_end = ((dim - date.day()) / 7 + 1) as i8;
            -nth_from_end == ord
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecurrenceRule {
    pub freq: Freq,
    pub interval: u32,
    pub count: Option<u32>,
    pub until: Option<NaiveDate>,
    pub by_day: Vec<ByDay>,
}

impl RecurrenceRule {
    pub fn parse(rrule_str: &str) -> Option<Self> {
        let trimmed = rrule_str.trim();
        let rule_content = if trimmed.len() >= 6 && trimmed[..6].eq_ignore_ascii_case("RRULE:") {
            &trimmed[6..]
        } else {
            trimmed
        };

        let mut freq = None;
        let mut interval = 1;
        let mut count = None;
        let mut until = None;
        let mut by_day = Vec::new();

        for part in rule_content.split(';') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let Some((raw_key, raw_val)) = part.split_once('=') else {
                continue;
            };
            let key = raw_key.trim();
            let val = raw_val.trim();

            if key.eq_ignore_ascii_case("FREQ") {
                freq = if val.eq_ignore_ascii_case("DAILY") {
                    Some(Freq::Daily)
                } else if val.eq_ignore_ascii_case("WEEKLY") {
                    Some(Freq::Weekly)
                } else if val.eq_ignore_ascii_case("MONTHLY") {
                    Some(Freq::Monthly)
                } else if val.eq_ignore_ascii_case("YEARLY") {
                    Some(Freq::Yearly)
                } else {
                    None
                };
            } else if key.eq_ignore_ascii_case("INTERVAL") {
                if let Ok(num) = val.parse::<u32>() {
                    interval = num.max(1);
                }
            } else if key.eq_ignore_ascii_case("COUNT") {
                if let Ok(num) = val.parse::<u32>() {
                    count = Some(num);
                }
            } else if key.eq_ignore_ascii_case("UNTIL") {
                let d_str = if val.len() >= 8 { &val[..8] } else { val };
                if let Ok(d) = NaiveDate::parse_from_str(d_str, "%Y%m%d") {
                    until = Some(d);
                }
            } else if key.eq_ignore_ascii_case("BYDAY") {
                for day_str in val.split(',') {
                    if let Some(bd) = ByDay::parse(day_str) {
                        by_day.push(bd);
                    }
                }
            }
        }

        Some(Self {
            freq: freq?,
            interval,
            count,
            until,
            by_day,
        })
    }

    /// Check if this recurrence rule generates an occurrence on `target_date`
    /// given the base `start_dt` of the event.
    pub fn occurs_on(&self, start_dt: NaiveDateTime, target_date: NaiveDate) -> bool {
        let base_date = start_dt.date();
        if target_date < base_date {
            return false;
        }
        if let Some(u) = self.until
            && target_date > u
        {
            return false;
        }
        if let Some(0) = self.count {
            return false;
        }

        match self.freq {
            Freq::Daily => {
                let diff = (target_date - base_date).num_days();
                if diff < 0 || diff % (self.interval as i64) != 0 {
                    return false;
                }
                if let Some(c) = self.count {
                    let occurrence_index = (diff / (self.interval as i64)) as u32;
                    if occurrence_index >= c {
                        return false;
                    }
                }
                true
            }
            Freq::Weekly => {
                let base_wd_idx = base_date.weekday().num_days_from_monday();
                let target_wd_idx = target_date.weekday().num_days_from_monday();
                let base_mon = base_date - Duration::days(base_wd_idx as i64);
                let target_mon = target_date - Duration::days(target_wd_idx as i64);
                let weeks_diff = (target_mon - base_mon).num_days() / 7;

                if weeks_diff < 0 || weeks_diff % (self.interval as i64) != 0 {
                    return false;
                }

                if self.by_day.is_empty() {
                    if target_wd_idx != base_wd_idx {
                        return false;
                    }
                    if let Some(c) = self.count {
                        let occ_idx = (weeks_diff / (self.interval as i64)) as u32;
                        if occ_idx >= c {
                            return false;
                        }
                    }
                    true
                } else {
                    if !self.by_day.iter().any(|bd| bd.weekday == target_date.weekday()) {
                        return false;
                    }
                    if let Some(c) = self.count {
                        // Collect distinct weekday indices present in BYDAY (sorted Mon=0..Sun=6).
                        let mut mask = [false; 7];
                        for bd in &self.by_day {
                            mask[bd.weekday.num_days_from_monday() as usize] = true;
                        }
                        let per_week: u64 = mask.iter().filter(|&&b| b).count() as u64;
                        let interval_idx = (weeks_diff / (self.interval as i64)) as u64;
                        let occ_before_or_on: u64 = if interval_idx == 0 {
                            mask[base_wd_idx as usize..=target_wd_idx as usize]
                                .iter()
                                .filter(|&&b| b)
                                .count() as u64
                        } else {
                            let first_week = mask[base_wd_idx as usize..]
                                .iter()
                                .filter(|&&b| b)
                                .count() as u64;
                            let full_middle_weeks = interval_idx.saturating_sub(1) * per_week;
                            let target_week = mask[..=target_wd_idx as usize]
                                .iter()
                                .filter(|&&b| b)
                                .count() as u64;
                            first_week + full_middle_weeks + target_week
                        };
                        if occ_before_or_on > c as u64 {
                            return false;
                        }
                    }
                    true
                }
            }
            Freq::Monthly => {
                let total_months = (target_date.year() - base_date.year()) * 12
                    + (target_date.month() as i32 - base_date.month() as i32);
                if total_months < 0 || total_months % (self.interval as i32) != 0 {
                    return false;
                }

                if self.by_day.is_empty() {
                    if target_date.day() != base_date.day() {
                        return false;
                    }
                    if let Some(c) = self.count {
                        let occurrence_index = (total_months / (self.interval as i32)) as u32;
                        if occurrence_index >= c {
                            return false;
                        }
                    }
                    true
                } else {
                    if !self.by_day.iter().any(|bd| bd.matches_in_month(target_date)) {
                        return false;
                    }
                    if let Some(c) = self.count {
                        let occ = self.count_monthly_byday_up_to(base_date, target_date);
                        if occ > c {
                            return false;
                        }
                    }
                    true
                }
            }
            Freq::Yearly => {
                if target_date.month() != base_date.month() || target_date.day() != base_date.day()
                {
                    return false;
                }
                let years_diff = target_date.year() - base_date.year();
                if years_diff < 0 || years_diff % (self.interval as i32) != 0 {
                    return false;
                }
                if let Some(c) = self.count {
                    let occurrence_index = (years_diff / (self.interval as i32)) as u32;
                    if occurrence_index >= c {
                        return false;
                    }
                }
                true
            }
        }
    }

    /// Fast check whether this rule generates at least one occurrence inside `[range_start, range_end]`.
    pub fn occurs_in_range(
        &self,
        start_dt: NaiveDateTime,
        range_start: NaiveDate,
        range_end: NaiveDate,
    ) -> bool {
        if range_start > range_end {
            return false;
        }
        let base_date = start_dt.date();
        if range_end < base_date {
            return false;
        }
        if let Some(u) = self.until
            && range_start > u
        {
            return false;
        }
        if let Some(0) = self.count {
            return false;
        }

        let eff_start = range_start.max(base_date);
        let eff_end = self.until.map_or(range_end, |u| range_end.min(u));
        if eff_start > eff_end {
            return false;
        }

        // For short ranges (e.g. day/week/month), a tight date loop is very fast and exact.
        let span = (eff_end - eff_start).num_days();
        if span <= 62 {
            let mut d = eff_start;
            while d <= eff_end {
                if self.occurs_on(start_dt, d) {
                    return true;
                }
                let Some(next) = d.succ_opt() else { break };
                d = next;
            }
            return false;
        }

        // For wide ranges, step efficiently by frequency.
        match self.freq {
            Freq::Daily => {
                let step = self.interval as i64;
                let diff = (eff_start - base_date).num_days();
                let rem = diff % step;
                let first = if rem == 0 {
                    eff_start
                } else {
                    eff_start + Duration::days(step - rem)
                };
                first <= eff_end && self.occurs_on(start_dt, first)
            }
            Freq::Weekly => {
                let base_mon =
                    base_date - Duration::days(base_date.weekday().num_days_from_monday() as i64);
                let start_mon =
                    eff_start - Duration::days(eff_start.weekday().num_days_from_monday() as i64);
                let weeks_diff = (start_mon - base_mon).num_days() / 7;
                let step = self.interval as i64;
                let rem = weeks_diff % step;
                let mut wk_mon = if rem == 0 {
                    start_mon
                } else {
                    start_mon + Duration::days((step - rem) * 7)
                };
                while wk_mon <= eff_end {
                    for offset in 0..7 {
                        let d = wk_mon + Duration::days(offset);
                        if d < eff_start {
                            continue;
                        }
                        if d > eff_end {
                            return false;
                        }
                        if self.occurs_on(start_dt, d) {
                            return true;
                        }
                    }
                    wk_mon += Duration::days(step * 7);
                }
                false
            }
            Freq::Monthly => {
                let mut y = eff_start.year();
                let mut m = eff_start.month();
                let total = (y - base_date.year()) * 12 + (m as i32 - base_date.month() as i32);
                let step = self.interval as i32;
                let rem = total % step;
                if rem != 0 {
                    let advance = step - rem;
                    let total_m = (y * 12 + (m as i32 - 1)) + advance;
                    y = total_m.div_euclid(12);
                    m = (total_m.rem_euclid(12) + 1) as u32;
                }
                loop {
                    let Some(first_of_m) = NaiveDate::from_ymd_opt(y, m, 1) else {
                        return false;
                    };
                    if first_of_m > eff_end {
                        return false;
                    }
                    if self.by_day.is_empty() {
                        if let Some(d) = NaiveDate::from_ymd_opt(y, m, base_date.day())
                            && d >= eff_start
                            && d <= eff_end
                            && self.occurs_on(start_dt, d)
                        {
                            return true;
                        }
                    } else {
                        let dim = days_in_month(y, m);
                        for day in 1..=dim {
                            if let Some(d) = NaiveDate::from_ymd_opt(y, m, day)
                                && d >= eff_start
                                && d <= eff_end
                                && self.occurs_on(start_dt, d)
                            {
                                return true;
                            }
                        }
                    }
                    let total_m = (y * 12 + (m as i32 - 1)) + step;
                    y = total_m.div_euclid(12);
                    m = (total_m.rem_euclid(12) + 1) as u32;
                }
            }
            Freq::Yearly => {
                let mut y = eff_start.year();
                let diff = y - base_date.year();
                let step = self.interval as i32;
                let rem = diff % step;
                if rem != 0 {
                    y += step - rem;
                }
                while y <= eff_end.year() {
                    if let Some(d) = NaiveDate::from_ymd_opt(y, base_date.month(), base_date.day())
                        && d >= eff_start
                        && d <= eff_end
                        && self.occurs_on(start_dt, d)
                    {
                        return true;
                    }
                    y += step;
                }
                false
            }
        }
    }

    fn count_monthly_byday_up_to(&self, base_date: NaiveDate, target_date: NaiveDate) -> u32 {
        let mut count = 0u32;
        let step = self.interval as i32;
        let mut y = base_date.year();
        let mut m = base_date.month();
        loop {
            let dim = days_in_month(y, m);
            let start_day = if y == base_date.year() && m == base_date.month() {
                base_date.day()
            } else {
                1
            };
            let end_day = if y == target_date.year() && m == target_date.month() {
                target_date.day()
            } else {
                dim
            };
            for day in start_day..=end_day {
                if let Some(d) = NaiveDate::from_ymd_opt(y, m, day)
                    && self.by_day.iter().any(|bd| bd.matches_in_month(d))
                {
                    count += 1;
                }
            }
            if (y, m) >= (target_date.year(), target_date.month()) {
                break;
            }
            let total_m = (y * 12 + (m as i32 - 1)) + step;
            y = total_m.div_euclid(12);
            m = (total_m.rem_euclid(12) + 1) as u32;
        }
        count
    }
}

#[inline]
pub(crate) fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

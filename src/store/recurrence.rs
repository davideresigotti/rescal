use chrono::{Datelike, NaiveDate, NaiveDateTime, Weekday};

#[derive(Debug, Clone, PartialEq, Eq)]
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
    pub by_day: Vec<Weekday>,
}

impl RecurrenceRule {
    pub fn parse(rrule_str: &str) -> Option<Self> {
        let rule_content = rrule_str.trim().trim_start_matches("RRULE:");
        let mut freq = None;
        let mut interval = 1;
        let mut count = None;
        let mut until = None;
        let mut by_day = Vec::new();

        for part in rule_content.split(';') {
            let mut kv = part.split('=');
            let key = kv.next()?.trim().to_ascii_uppercase();
            let val = kv.next()?.trim();

            match key.as_str() {
                "FREQ" => {
                    freq = match val.to_ascii_uppercase().as_str() {
                        "DAILY" => Some(Freq::Daily),
                        "WEEKLY" => Some(Freq::Weekly),
                        "MONTHLY" => Some(Freq::Monthly),
                        "YEARLY" => Some(Freq::Yearly),
                        _ => None,
                    };
                }
                "INTERVAL" => {
                    if let Ok(num) = val.parse::<u32>() {
                        interval = num.max(1);
                    }
                }
                "COUNT" => {
                    if let Ok(num) = val.parse::<u32>() {
                        count = Some(num);
                    }
                }
                "UNTIL" => {
                    let d_str = if val.len() >= 8 { &val[..8] } else { val };
                    if let Ok(d) = NaiveDate::parse_from_str(d_str, "%Y%m%d") {
                        until = Some(d);
                    }
                }
                "BYDAY" => {
                    for day_str in val.split(',') {
                        let w = match day_str.trim().to_ascii_uppercase().as_str() {
                            "MO" => Weekday::Mon,
                            "TU" => Weekday::Tue,
                            "WE" => Weekday::Wed,
                            "TH" => Weekday::Thu,
                            "FR" => Weekday::Fri,
                            "SA" => Weekday::Sat,
                            "SU" => Weekday::Sun,
                            _ => continue,
                        };
                        by_day.push(w);
                    }
                }
                _ => {}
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
                let days_diff = (target_date - base_date).num_days();
                let weeks_diff = days_diff / 7;
                if weeks_diff % (self.interval as i64) != 0 {
                    return false;
                }
                if self.by_day.is_empty() {
                    target_date.weekday() == base_date.weekday()
                } else {
                    self.by_day.contains(&target_date.weekday())
                }
            }
            Freq::Monthly => {
                if target_date.day() != base_date.day() {
                    return false;
                }
                let total_months = (target_date.year() - base_date.year()) * 12
                    + (target_date.month() as i32 - base_date.month() as i32);
                if total_months < 0 || total_months % (self.interval as i32) != 0 {
                    return false;
                }
                if let Some(c) = self.count {
                    let occurrence_index = (total_months / (self.interval as i32)) as u32;
                    if occurrence_index >= c {
                        return false;
                    }
                }
                true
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
}

use crate::store::ics::Event;
use crate::store::Store;
use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Utc};
use std::time::{Duration as StdDuration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Day,
    Week,
    Month,
    Year,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModalState {
    None,
    Help,
    Search {
        query: String,
        selected_index: usize,
    },
    DeleteConfirm {
        uid: String,
        title: String,
    },
    AddEvent {
        active_field: usize,
        title: String,
        date_str: String,
        time_str: String,
        end_time_str: String,
        duration_str: String,
        location_str: String,
        field_pristine: bool,
    },
    CopyEvent {
        active_field: usize,
        title: String,
        date_str: String,
        time_str: String,
        end_time_str: String,
        duration_str: String,
        calendar_id: String,
        location_str: String,
        field_pristine: bool,
    },
    DuplicateEvent {
        active_field: usize,
        title: String,
        date_str: String,
        time_str: String,
        end_time_str: String,
        duration_str: String,
        calendar_id: String,
        location_str: String,
        field_pristine: bool,
    },
    EditEvent {
        uid: String,
        active_field: usize,
        title: String,
        date_str: String,
        time_str: String,
        end_time_str: String,
        duration_str: String,
        location_str: String,
        field_pristine: bool,
    },
}

pub struct App {
    pub store: Store,
    pub view_mode: ViewMode,
    /// Canonical selected date globally preserved across all views
    pub selected_date: NaiveDate,
    /// Currently focused event UID
    pub selected_event_uid: Option<String>,
    /// Scroll hour offset for vertical timeline (0..24)
    pub scroll_hour: u32,
    /// Scroll row offset for vertical timeline (each row is 15 minutes, 0..96)
    pub scroll_row: u16,
    pub visible_timeline_height: u16,
    pub modal: ModalState,
    pub status_message: Option<(String, Instant)>,
    pub running: bool,
    /// Clipboard for yanked event
    pub yanked_event: Option<Event>,
    /// Interactive paste cursor time on timeline (Yank Mode)
    pub paste_cursor_time: Option<NaiveTime>,
    /// Background synchronization flag
    pub is_syncing: bool,
    pub sync_rx: Option<std::sync::mpsc::Receiver<Result<usize, String>>>,
    pub sync_spinner_idx: usize,
    /// Channel for receiving updated remote UIDs from background Google event creation
    pub remote_id_tx: std::sync::mpsc::Sender<(String, Event)>,
    pub remote_id_rx: std::sync::mpsc::Receiver<(String, Event)>,
}

impl App {
    pub fn new(store: Store) -> Self {
        let today = Local::now().date_naive();
        let default_scroll_hour = store.config.timeline_start_hour.min(23);
        let default_height = 48;
        let rph = crate::tui::layout::TimelineLayout::rows_per_hour(default_height);
        let scroll_row = (default_scroll_hour as u16) * rph;
        let (remote_id_tx, remote_id_rx) = std::sync::mpsc::channel();
        let mut app = Self {
            store,
            view_mode: ViewMode::Week,
            selected_date: today,
            selected_event_uid: None,
            scroll_hour: default_scroll_hour,
            scroll_row,
            visible_timeline_height: default_height,
            modal: ModalState::None,
            status_message: None,
            running: true,
            yanked_event: None,
            paste_cursor_time: None,
            is_syncing: false,
            sync_rx: None,
            sync_spinner_idx: 0,
            remote_id_tx,
            remote_id_rx,
        };
        app.select_nearest_event_to_now();
        app
    }

    pub fn trigger_sync(&mut self) {
        if self.is_syncing {
            self.set_status("Sync already in progress...");
            return;
        }

        self.is_syncing = true;
        self.set_status("Syncing calendars...");
        let (tx, rx) = std::sync::mpsc::channel();
        self.sync_rx = Some(rx);

        let mut config = self.store.config.clone();
        std::thread::spawn(move || {
            let res = crate::sync::SyncEngine::sync_all_quiet(&mut config)
                .map_err(|e| e.to_string());
            let _ = tx.send(res);
        });
    }

    pub fn check_sync_status(&mut self) {
        while let Ok((old_uid, updated)) = self.remote_id_rx.try_recv() {
            let new_uid = updated.uid.clone();
            if old_uid != new_uid {
                self.store.index.remove(&old_uid);
                if self.selected_event_uid.as_deref() == Some(old_uid.as_str()) {
                    self.selected_event_uid = Some(new_uid);
                }
            }
            self.store.index.insert(updated);
        }

        if let Some(ref rx) = self.sync_rx {
            match rx.try_recv() {
                Ok(Ok(count)) => {
                    self.is_syncing = false;
                    self.sync_rx = None;
                    if let Ok(new_store) = crate::store::Store::load(self.store.config.clone()) {
                        self.store = new_store;
                    }
                    self.set_status(format!("✓ Synchronized {} events successfully", count));
                }
                Ok(Err(e)) => {
                    self.is_syncing = false;
                    self.sync_rx = None;
                    self.set_status(format!("✗ Sync error: {}", e));
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    self.sync_spinner_idx = (self.sync_spinner_idx + 1) % 10;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.is_syncing = false;
                    self.sync_rx = None;
                }
            }
        }
    }

    #[inline]
    pub fn rows_per_hour(&self) -> u16 {
        crate::tui::layout::TimelineLayout::rows_per_hour(self.visible_timeline_height)
    }

    #[inline]
    pub fn total_rows(&self) -> u16 {
        crate::tui::layout::TimelineLayout::total_rows(self.visible_timeline_height)
    }

    pub fn set_visible_timeline_height(&mut self, height: u16) {
        if height == self.visible_timeline_height {
            return;
        }
        let old_rph = self.rows_per_hour();
        self.visible_timeline_height = height;
        let new_rph = self.rows_per_hour();
        if old_rph != new_rph && old_rph > 0 {
            let hour_offset = self.scroll_row as f32 / old_rph as f32;
            self.scroll_row = (hour_offset * new_rph as f32).round() as u16;
        }
        let max_scroll = self.total_rows().saturating_sub(self.visible_timeline_height);
        self.scroll_row = self.scroll_row.min(max_scroll);
        self.scroll_hour = (self.scroll_row / new_rph.max(1)) as u32;
    }

    pub fn scroll_down(&mut self, rows: u16) {
        let max_scroll = self.total_rows().saturating_sub(self.visible_timeline_height);
        self.scroll_row = (self.scroll_row + rows).min(max_scroll);
        self.scroll_hour = (self.scroll_row / self.rows_per_hour().max(1)) as u32;
    }

    pub fn scroll_up(&mut self, rows: u16) {
        self.scroll_row = self.scroll_row.saturating_sub(rows);
        self.scroll_hour = (self.scroll_row / self.rows_per_hour().max(1)) as u32;
    }

    pub fn ensure_selected_event_visible(&mut self) {
        if let Some(uid) = &self.selected_event_uid
            && let Some(ev) = self.store.index.get(uid)
        {
            let rph = self.rows_per_hour() as i64;
            let start_mins = (ev.start.time().hour() as i64) * 60 + (ev.start.time().minute() as i64);
            let dur_mins = ev.duration_minutes().max(15);
            let start_row = ((start_mins * rph) / 60) as u16;
            let dur_rows = (((dur_mins * rph) / 60).max(2)) as u16;
            let end_row = start_row + dur_rows;

            let max_scroll = self.total_rows().saturating_sub(self.visible_timeline_height);

            if start_row < self.scroll_row {
                self.scroll_row = start_row.saturating_sub(1);
            } else if end_row > self.scroll_row + self.visible_timeline_height {
                self.scroll_row = (end_row + 1).saturating_sub(self.visible_timeline_height).min(max_scroll);
            }
            self.scroll_hour = (self.scroll_row / self.rows_per_hour().max(1)) as u32;
        }
    }

    pub fn ensure_time_visible(&mut self, time: NaiveTime) {
        let rph = self.rows_per_hour() as i64;
        let start_mins = (time.hour() as i64) * 60 + (time.minute() as i64);
        let dur_mins = self
            .yanked_event
            .as_ref()
            .map(|e| e.duration_minutes())
            .unwrap_or(60)
            .max(15);
        let start_row = ((start_mins * rph) / 60) as u16;
        let dur_rows = (((dur_mins * rph) / 60).max(2)) as u16;
        let end_row = start_row + dur_rows;

        let max_scroll = self.total_rows().saturating_sub(self.visible_timeline_height);

        if start_row < self.scroll_row {
            self.scroll_row = start_row.saturating_sub(1);
        } else if end_row > self.scroll_row + self.visible_timeline_height {
            self.scroll_row = (end_row + 1).saturating_sub(self.visible_timeline_height).min(max_scroll);
        }
        self.scroll_hour = (self.scroll_row / self.rows_per_hour().max(1)) as u32;
    }

    pub fn set_status(&mut self, msg: impl Into<String>) {
        self.status_message = Some((msg.into(), Instant::now()));
    }

    pub fn status(&self) -> Option<&str> {
        if let Some((msg, created)) = &self.status_message
            && created.elapsed() < StdDuration::from_secs(4)
        {
            return Some(msg);
        }
        None
    }

    pub fn switch_view(&mut self, mode: ViewMode) {
        self.view_mode = mode;
        // Keep selected_date invariant across view switches!
        self.auto_select_event();
    }

    pub fn jump_today(&mut self) {
        self.selected_date = Local::now().date_naive();
        self.select_nearest_event_to_now();
        if self.selected_event_uid.is_none() {
            self.set_status("Jumped to Today (no events)");
        }
    }

    pub fn next_day(&mut self) {
        self.selected_date += Duration::days(1);
        self.auto_select_event();
    }

    pub fn prev_day(&mut self) {
        self.selected_date -= Duration::days(1);
        self.auto_select_event();
    }

    pub fn next_interval(&mut self) {
        match self.view_mode {
            ViewMode::Day => self.selected_date += Duration::days(3),
            ViewMode::Week => self.selected_date += Duration::days(7),
            ViewMode::Month => {
                let y = self.selected_date.year();
                let m = self.selected_date.month();
                let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
                self.selected_date = NaiveDate::from_ymd_opt(ny, nm, 1).unwrap_or(self.selected_date);
            }
            ViewMode::Year => {
                let y = self.selected_date.year() + 1;
                self.selected_date = NaiveDate::from_ymd_opt(y, self.selected_date.month(), 1)
                    .unwrap_or(self.selected_date);
            }
        }
        self.auto_select_event();
    }

    pub fn prev_interval(&mut self) {
        match self.view_mode {
            ViewMode::Day => self.selected_date -= Duration::days(3),
            ViewMode::Week => self.selected_date -= Duration::days(7),
            ViewMode::Month => {
                let y = self.selected_date.year();
                let m = self.selected_date.month();
                let (py, pm) = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
                self.selected_date = NaiveDate::from_ymd_opt(py, pm, 1).unwrap_or(self.selected_date);
            }
            ViewMode::Year => {
                let y = self.selected_date.year() - 1;
                self.selected_date = NaiveDate::from_ymd_opt(y, self.selected_date.month(), 1)
                    .unwrap_or(self.selected_date);
            }
        }
        self.auto_select_event();
    }

    /// Automatically select the first event on the current date or keep valid selection
    pub fn auto_select_event(&mut self) {
        let events = self.store.index.events_for_date(self.selected_date);
        if events.is_empty() {
            self.selected_event_uid = None;
        } else if let Some(uid) = &self.selected_event_uid {
            if !events.iter().any(|e| &e.uid == uid) {
                self.selected_event_uid = Some(events[0].uid.clone());
            }
        } else {
            self.selected_event_uid = Some(events[0].uid.clone());
        }
        self.ensure_selected_event_visible();
    }

    /// Select the event on current selected_date closest to the current time, or center timeline around now
    pub fn select_nearest_event_to_now(&mut self) {
        let events = self.store.index.events_for_date(self.selected_date);
        let now = Local::now().time();
        let now_mins = (now.hour() as i64) * 60 + (now.minute() as i64);

        if events.is_empty() {
            self.selected_event_uid = None;
            let rph = self.rows_per_hour() as i64;
            let now_row = ((now_mins * rph) / 60) as u16;
            let max_scroll = self.total_rows().saturating_sub(self.visible_timeline_height);
            self.scroll_row = now_row
                .saturating_sub(self.visible_timeline_height / 3)
                .min(max_scroll);
            self.scroll_hour = (self.scroll_row / self.rows_per_hour().max(1)) as u32;
            return;
        }

        let mut best_idx = 0;
        let mut min_dist = i64::MAX;

        for (idx, ev) in events.iter().enumerate() {
            let start_mins = (ev.start.time().hour() as i64) * 60 + (ev.start.time().minute() as i64);
            let end_mins = (ev.end.time().hour() as i64) * 60 + (ev.end.time().minute() as i64);

            let dist = if now_mins < start_mins {
                start_mins - now_mins
            } else if now_mins > end_mins {
                now_mins - end_mins
            } else {
                0 // Current ongoing event
            };

            if dist < min_dist {
                min_dist = dist;
                best_idx = idx;
            }
        }

        let best_ev = events[best_idx];
        self.selected_event_uid = Some(best_ev.uid.clone());
        self.set_status(format!(
            "Today: \"{}\" ({}-{})",
            best_ev.summary,
            best_ev.start.format("%H:%M"),
            best_ev.end.format("%H:%M")
        ));
        self.ensure_selected_event_visible();
    }

    /// Select next event in current day list (moves strictly down between events, scrolls timeline smoothly)
    pub fn select_next_event(&mut self) {
        let events = self.store.index.events_for_date(self.selected_date);
        if events.is_empty() {
            self.selected_event_uid = None;
            self.scroll_down(2);
            self.set_status("No events on this day (scrolling)");
            return;
        }
        if let Some(uid) = &self.selected_event_uid {
            if let Some(idx) = events.iter().position(|e| &e.uid == uid) {
                if idx + 1 < events.len() {
                    let next_ev = events[idx + 1];
                    self.selected_event_uid = Some(next_ev.uid.clone());
                    self.set_status(format!(
                        "Focused: \"{}\" ({}-{})",
                        next_ev.summary,
                        next_ev.start.format("%H:%M"),
                        next_ev.end.format("%H:%M")
                    ));
                } else {
                    // Already at the bottom event of the day, scroll down smoothly
                    let msg = format!(
                        "Last event: \"{}\" ({}-{})",
                        events[idx].summary,
                        events[idx].start.format("%H:%M"),
                        events[idx].end.format("%H:%M")
                    );
                    self.scroll_down(2);
                    self.set_status(msg);
                }
            } else {
                let ev = events[0];
                self.selected_event_uid = Some(ev.uid.clone());
                self.set_status(format!(
                    "Focused: \"{}\" ({}-{})",
                    ev.summary,
                    ev.start.format("%H:%M"),
                    ev.end.format("%H:%M")
                ));
            }
        } else {
            let ev = events[0];
            self.selected_event_uid = Some(ev.uid.clone());
            self.set_status(format!(
                "Focused: \"{}\" ({}-{})",
                ev.summary,
                ev.start.format("%H:%M"),
                ev.end.format("%H:%M")
            ));
        }
        self.ensure_selected_event_visible();
    }

    /// Select previous event in current day list (moves strictly up between events, scrolls timeline smoothly)
    pub fn select_prev_event(&mut self) {
        let events = self.store.index.events_for_date(self.selected_date);
        if events.is_empty() {
            self.selected_event_uid = None;
            self.scroll_up(2);
            self.set_status("No events on this day (scrolling)");
            return;
        }
        if let Some(uid) = &self.selected_event_uid {
            if let Some(idx) = events.iter().position(|e| &e.uid == uid) {
                if idx > 0 {
                    let prev_ev = events[idx - 1];
                    self.selected_event_uid = Some(prev_ev.uid.clone());
                    self.set_status(format!(
                        "Focused: \"{}\" ({}-{})",
                        prev_ev.summary,
                        prev_ev.start.format("%H:%M"),
                        prev_ev.end.format("%H:%M")
                    ));
                } else {
                    // Already at the top event of the day, scroll up smoothly
                    let msg = format!(
                        "First event: \"{}\" ({}-{})",
                        events[0].summary,
                        events[0].start.format("%H:%M"),
                        events[0].end.format("%H:%M")
                    );
                    self.scroll_up(2);
                    self.set_status(msg);
                }
            } else {
                let ev = events[0];
                self.selected_event_uid = Some(ev.uid.clone());
                self.set_status(format!(
                    "Focused: \"{}\" ({}-{})",
                    ev.summary,
                    ev.start.format("%H:%M"),
                    ev.end.format("%H:%M")
                ));
            }
        } else {
            let ev = events[events.len() - 1];
            self.selected_event_uid = Some(ev.uid.clone());
            self.set_status(format!(
                "Focused: \"{}\" ({}-{})",
                ev.summary,
                ev.start.format("%H:%M"),
                ev.end.format("%H:%M")
            ));
        }
        self.ensure_selected_event_visible();
    }

    /// Resize selected event duration by delta_minutes (15m increments, min 15m)
    pub fn resize_selected_duration(&mut self, delta_minutes: i64) {
        if let Some(uid) = self.selected_event_uid.clone() {
            match self.store.resize_event_duration(&uid, delta_minutes) {
                Ok(true) => {
                    if let Some(ev) = self.store.index.get(&uid) {
                        self.set_status(format!(
                            "Resized \"{}\": {}-{} ({}m)",
                            ev.summary,
                            ev.start.format("%H:%M"),
                            ev.end.format("%H:%M"),
                            ev.duration_minutes()
                        ));
                    }
                    self.ensure_selected_event_visible();
                }
                Ok(false) => {
                    self.set_status("Cannot reduce duration below 15 minutes");
                }
                Err(e) => {
                    self.set_status(format!("Error resizing event: {}", e));
                }
            }
        }
    }

    /// Move event earlier/later by 15m (Shift+J / Shift+K)
    pub fn shift_selected_time(&mut self, delta_minutes: i64) {
        if let Some(uid) = self.selected_event_uid.clone() {
            match self.store.shift_event_time(&uid, delta_minutes) {
                Ok(true) => {
                    if let Some(ev) = self.store.index.get(&uid) {
                        self.selected_date = ev.start.date();
                        self.set_status(format!(
                            "Moved \"{}\" to {}-{}",
                            ev.summary,
                            ev.start.format("%H:%M"),
                            ev.end.format("%H:%M")
                        ));
                    }
                    self.ensure_selected_event_visible();
                }
                Ok(false) => {}
                Err(e) => {
                    self.set_status(format!("Error moving event: {}", e));
                }
            }
        }
    }

    /// Shift event to previous/next day (Shift+H / Shift+L)
    pub fn shift_selected_days(&mut self, delta_days: i64) {
        if let Some(uid) = self.selected_event_uid.clone() {
            match self.store.shift_event_days(&uid, delta_days) {
                Ok(true) => {
                    if let Some(ev) = self.store.index.get(&uid) {
                        self.selected_date = ev.start.date();
                        self.set_status(format!(
                            "Shifted \"{}\" to {}",
                            ev.summary,
                            ev.start.format("%a %d %b")
                        ));
                    }
                }
                Ok(false) => {}
                Err(e) => {
                    self.set_status(format!("Error shifting event: {}", e));
                }
            }
        }
    }

    /// Prompt to delete selected event
    pub fn request_delete(&mut self) {
        if let Some(uid) = &self.selected_event_uid
            && let Some(ev) = self.store.index.get(uid)
        {
            self.modal = ModalState::DeleteConfirm {
                uid: uid.clone(),
                title: ev.summary.clone(),
            };
        }
    }

    /// Confirm delete event
    pub fn confirm_delete(&mut self) {
        if let ModalState::DeleteConfirm { uid, .. } = &self.modal {
            if let Some(ev) = self.store.index.get(uid) {
                let cal_id = ev.calendar_id.clone();
                let _ = self.store.delete_event_async(uid, &cal_id);
                self.set_status("Event deleted");
            }
            self.selected_event_uid = None;
            self.auto_select_event();
        }
        self.modal = ModalState::None;
    }

    /// Open Add Event modal
    pub fn open_add_modal(&mut self) {
        let date_str = self.selected_date.format("%Y-%m-%d").to_string();
        let now = Local::now().time();
        let start_time = NaiveTime::from_hms_opt(now.hour(), now.minute(), 0).unwrap_or(now);
        let time_str = start_time.format("%H:%M").to_string();
        let end_time = start_time + Duration::minutes(60);
        let end_time_str = end_time.format("%H:%M").to_string();
        let duration_str = "60m".to_string();

        self.modal = ModalState::AddEvent {
            title: String::new(),
            date_str,
            time_str,
            end_time_str,
            duration_str,
            location_str: String::new(),
            active_field: 0,
            field_pristine: true,
        };
    }

    /// Save event from Add Event modal
    pub fn save_add_modal(&mut self) {
        if let ModalState::AddEvent {
            title,
            date_str,
            time_str,
            end_time_str,
            duration_str,
            location_str,
            ..
        } = &self.modal
        {
            let date = NaiveDate::parse_from_str(date_str, "%Y-%m-%d")
                .unwrap_or(self.selected_date);
            let time = crate::cli::parser::parse_time_lenient(time_str)
                .unwrap_or_else(|_| Local::now().time());
            let dur = crate::cli::parser::parse_duration(duration_str)
                .unwrap_or_else(|_| Duration::minutes(60));

            let start = NaiveDateTime::new(date, time);
            let end = if let Ok(end_time) = crate::cli::parser::parse_time_lenient(end_time_str) {
                if start + dur != NaiveDateTime::new(date, end_time)
                    && (duration_str != "60m" && duration_str != "1h")
                {
                    start + dur
                } else if end_time > time {
                    NaiveDateTime::new(date, end_time)
                } else if end_time < time {
                    NaiveDateTime::new(date + Duration::days(1), end_time)
                } else {
                    start + dur
                }
            } else {
                start + dur
            };

            let uid = uuid::Uuid::new_v4().to_string();
            let cal_id = self.store.config.default_calendar.clone();

            let event = Event {
                uid: uid.clone(),
                calendar_id: cal_id,
                summary: if title.trim().is_empty() {
                    "New Event".to_string()
                } else {
                    title.trim().to_string()
                },
                description: None,
                location: if location_str.trim().is_empty() {
                    None
                } else {
                    Some(location_str.trim().to_string())
                },
                start,
                end,
                all_day: false,
                rrule: None,
                last_modified: Some(Utc::now()),
                created: Some(Utc::now()),
            };

            if let Ok(real_uid) = self
                .store
                .add_event_async(event, Some(self.remote_id_tx.clone()))
            {
                self.selected_event_uid = Some(real_uid);
            } else {
                self.selected_event_uid = Some(uid);
            }
            self.selected_date = date;
            self.set_status("Event created");
        }
        self.modal = ModalState::None;
    }

    #[inline]
    pub fn is_yank_mode(&self) -> bool {
        self.yanked_event.is_some() && self.paste_cursor_time.is_some()
    }

    /// Yank (copy) currently selected event into clipboard and enter Yank timeline movement mode
    pub fn yank_selected_event(&mut self) {
        if let Some(uid) = &self.selected_event_uid
            && let Some(ev) = self.store.index.get(uid)
        {
            let ev_clone = ev.clone();
            let start_time = ev.start.time();
            self.paste_cursor_time = Some(start_time);
            self.set_status(format!(
                "YANK: \"{}\" — Move with [h/l] day, [j/k] hour (whole view), [p] paste, [Esc] cancel",
                ev_clone.summary
            ));
            self.yanked_event = Some(ev_clone);
        } else {
            self.set_status("No event selected to yank");
        }
    }

    /// Move the paste cursor time by delta hours (e.g. +1 or -1)
    pub fn move_paste_cursor_hours(&mut self, delta: i32) {
        if let Some(t) = self.paste_cursor_time {
            let cur_h = t.hour() as i32;
            let new_h = (cur_h + delta).clamp(0, 23) as u32;
            let new_time = NaiveTime::from_hms_opt(new_h, t.minute(), 0).unwrap_or(t);
            self.paste_cursor_time = Some(new_time);
            self.ensure_time_visible(new_time);
            let summary = self
                .yanked_event
                .as_ref()
                .map(|e| e.summary.as_str())
                .unwrap_or("Event");
            self.set_status(format!(
                "Target: {} {:02}:{:02} (\"{}\") | [h/l] Day  [j/k] Hour  [p] Paste  [Esc] Cancel",
                self.selected_date.format("%a %d %b"),
                new_time.hour(),
                new_time.minute(),
                summary
            ));
        }
    }

    /// Cancel yank placement mode
    pub fn cancel_yank_mode(&mut self) {
        self.paste_cursor_time = None;
        self.set_status("Yank mode cancelled");
    }

    /// Paste the yanked event at current selected_date and paste_cursor_time
    pub fn paste_yanked_event(&mut self) {
        let Some(yanked) = self.yanked_event.clone() else {
            self.set_status("Clipboard empty: yank an event first with [y]");
            return;
        };

        let target_date = self.selected_date;
        let target_time = self.paste_cursor_time.unwrap_or_else(|| yanked.start.time());
        let dur = yanked.end - yanked.start;
        let new_start = NaiveDateTime::new(target_date, target_time);
        let new_end = new_start + dur;
        let new_uid = uuid::Uuid::new_v4().to_string();

        let new_event = Event {
            uid: new_uid.clone(),
            calendar_id: yanked.calendar_id.clone(),
            summary: yanked.summary.clone(),
            description: yanked.description.clone(),
            location: yanked.location.clone(),
            start: new_start,
            end: new_end,
            all_day: yanked.all_day,
            rrule: yanked.rrule.clone(),
            last_modified: Some(Utc::now()),
            created: Some(Utc::now()),
        };

        if let Ok(real_uid) = self
            .store
            .add_event_async(new_event, Some(self.remote_id_tx.clone()))
        {
            self.selected_event_uid = Some(real_uid);
        } else {
            self.selected_event_uid = Some(new_uid);
        }
        self.selected_date = target_date;
        self.paste_cursor_time = None;
        self.set_status(format!(
            "Pasted: \"{}\" at {} {}",
            yanked.summary,
            target_date.format("%Y-%m-%d"),
            target_time.format("%H:%M")
        ));
    }

    /// Open Duplicate Event modal prefilled with selected event's properties
    pub fn open_duplicate_modal(&mut self) {
        if let Some(uid) = &self.selected_event_uid
            && let Some(ev) = self.store.index.get(uid)
        {
            let dur_mins = ev.duration_minutes();
            let duration_str = if dur_mins % 60 == 0 {
                format!("{}h", dur_mins / 60)
            } else if dur_mins > 60 {
                format!("{}h{}m", dur_mins / 60, dur_mins % 60)
            } else {
                format!("{}m", dur_mins)
            };

            self.modal = ModalState::DuplicateEvent {
                calendar_id: ev.calendar_id.clone(),
                title: ev.summary.clone(),
                date_str: self.selected_date.format("%Y-%m-%d").to_string(),
                time_str: ev.start.format("%H:%M").to_string(),
                end_time_str: ev.end.format("%H:%M").to_string(),
                duration_str,
                location_str: ev.location.clone().unwrap_or_default(),
                active_field: 0,
                field_pristine: false,
            };
            self.set_status("Duplicate event: adjust details or press Enter to duplicate");
        } else {
            self.set_status("No event selected to duplicate");
        }
    }

    /// Save event from Duplicate Event modal
    pub fn save_duplicate_modal(&mut self) {
        if let ModalState::DuplicateEvent {
            calendar_id,
            title,
            date_str,
            time_str,
            end_time_str,
            duration_str,
            location_str,
            ..
        } = &self.modal
        {
            let date = NaiveDate::parse_from_str(date_str, "%Y-%m-%d")
                .unwrap_or(self.selected_date);
            let time = crate::cli::parser::parse_time_lenient(time_str)
                .unwrap_or_else(|_| Local::now().time());
            let dur = crate::cli::parser::parse_duration(duration_str)
                .unwrap_or_else(|_| Duration::minutes(60));

            let start = NaiveDateTime::new(date, time);
            let end = if let Ok(end_time) = crate::cli::parser::parse_time_lenient(end_time_str) {
                if start + dur != NaiveDateTime::new(date, end_time)
                    && (duration_str != "60m" && duration_str != "1h")
                {
                    start + dur
                } else if end_time > time {
                    NaiveDateTime::new(date, end_time)
                } else if end_time < time {
                    NaiveDateTime::new(date + Duration::days(1), end_time)
                } else {
                    start + dur
                }
            } else {
                start + dur
            };

            let uid = uuid::Uuid::new_v4().to_string();
            let cal_id = calendar_id.clone();

            let summary = if title.trim().is_empty() {
                "New Event (Duplicate)".to_string()
            } else {
                title.trim().to_string()
            };

            let event = Event {
                uid: uid.clone(),
                calendar_id: cal_id,
                summary: summary.clone(),
                description: None,
                location: if location_str.trim().is_empty() {
                    None
                } else {
                    Some(location_str.trim().to_string())
                },
                start,
                end,
                all_day: false,
                rrule: None,
                last_modified: Some(Utc::now()),
                created: Some(Utc::now()),
            };

            if let Ok(real_uid) = self
                .store
                .add_event_async(event, Some(self.remote_id_tx.clone()))
            {
                self.selected_event_uid = Some(real_uid);
            } else {
                self.selected_event_uid = Some(uid);
            }
            self.selected_date = date;
            self.set_status(format!("Event duplicated: \"{}\"", summary));
        }
        self.modal = ModalState::None;
    }

    /// Alias to open_duplicate_modal for backwards compatibility
    pub fn open_copy_modal(&mut self) {
        self.open_duplicate_modal();
    }

    /// Alias to save_duplicate_modal for backwards compatibility
    pub fn save_copy_modal(&mut self) {
        self.save_duplicate_modal();
    }

    /// Open Edit Event modal prefilled with selected event
    pub fn open_edit_modal(&mut self) {
        if let Some(uid) = &self.selected_event_uid
            && let Some(ev) = self.store.index.get(uid)
        {
            let dur_mins = ev.duration_minutes();
            let duration_str = if dur_mins % 60 == 0 {
                format!("{}h", dur_mins / 60)
            } else if dur_mins > 60 {
                format!("{}h{}m", dur_mins / 60, dur_mins % 60)
            } else {
                format!("{}m", dur_mins)
            };

            self.modal = ModalState::EditEvent {
                uid: ev.uid.clone(),
                title: ev.summary.clone(),
                date_str: ev.start.format("%Y-%m-%d").to_string(),
                time_str: ev.start.format("%H:%M").to_string(),
                end_time_str: ev.end.format("%H:%M").to_string(),
                duration_str,
                location_str: ev.location.clone().unwrap_or_default(),
                active_field: 0,
                field_pristine: true,
            };
        } else {
            self.set_status("No event selected to edit");
        }
    }

    /// Save event from Edit Event modal
    pub fn save_edit_modal(&mut self) {
        if let ModalState::EditEvent {
            uid,
            title,
            date_str,
            time_str,
            end_time_str,
            duration_str,
            location_str,
            ..
        } = &self.modal
            && let Some(existing) = self.store.index.get(uid)
        {
            let cal_id = existing.calendar_id.clone();
            let date = NaiveDate::parse_from_str(date_str, "%Y-%m-%d")
                .unwrap_or_else(|_| existing.start.date());
            let time = crate::cli::parser::parse_time_lenient(time_str)
                .unwrap_or_else(|_| existing.start.time());
            let dur = crate::cli::parser::parse_duration(duration_str)
                .unwrap_or_else(|_| existing.end - existing.start);

            let start = NaiveDateTime::new(date, time);
            let end = if let Ok(end_time) = crate::cli::parser::parse_time_lenient(end_time_str) {
                if start + dur != NaiveDateTime::new(date, end_time) && end_time == existing.end.time() {
                    start + dur
                } else if end_time > time {
                    NaiveDateTime::new(date, end_time)
                } else if end_time < time {
                    NaiveDateTime::new(date + Duration::days(1), end_time)
                } else {
                    start + dur
                }
            } else {
                start + dur
            };

            let updated = Event {
                uid: uid.clone(),
                calendar_id: cal_id,
                summary: if title.trim().is_empty() {
                    "Untitled Event".to_string()
                } else {
                    title.trim().to_string()
                },
                description: existing.description.clone(),
                location: if location_str.trim().is_empty() {
                    None
                } else {
                    Some(location_str.trim().to_string())
                },
                start,
                end,
                all_day: existing.all_day,
                rrule: existing.rrule.clone(),
                last_modified: Some(Utc::now()),
                created: existing.created,
            };

            let _ = self.store.update_event_async(updated);
            self.selected_date = date;
            self.set_status("Event updated");
        }
        self.modal = ModalState::None;
    }
}

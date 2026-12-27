//! TUI application state and every action a key can trigger.
//!
//! `selected_date` is the single date cursor shared by all four views
//! (AGENTS.md §3.6); views never keep their own date state.

use super::form::{EventForm, FormKind};
use super::layout;
use crate::config::CalendarKind;
use crate::paths::Paths;
use crate::store::{Event, EventId, Occurrence, Store, query};
use crate::sync::{self, CalendarReport, Outcome};
use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Duration as StdDuration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Day,
    Week,
    Month,
    Year,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Modal {
    None,
    Help,
    Search { query: String, selected: usize },
    ConfirmDelete {
        id: EventId,
        title: String,
        occurrence_start: Option<NaiveDateTime>,
    },
    Form(EventForm),
}

/// A yanked event and where the paste cursor currently is.
#[derive(Debug, Clone)]
pub struct Yank {
    pub event: Event,
    pub cursor: NaiveTime,
}

#[derive(Debug)]
enum SyncJob {
    All,
    Push(String),
}

#[derive(Debug)]
enum SyncDone {
    All(Result<Vec<CalendarReport>, String>),
    Push(String, Result<Option<Outcome>, String>),
}

/// Background worker running syncs off the render thread (AGENTS.md §3.8).
/// The thread starts on the first request and lives as long as the app.
pub struct SyncWorker {
    paths: Paths,
    jobs: Option<Sender<SyncJob>>,
    done: Option<Receiver<SyncDone>>,
    pending: usize,
    full_sync_pending: bool,
}

impl SyncWorker {
    fn new(paths: Paths) -> Self {
        Self {
            paths,
            jobs: None,
            done: None,
            pending: 0,
            full_sync_pending: false,
        }
    }

    fn submit(&mut self, job: SyncJob) {
        if self.jobs.is_none() {
            let (job_tx, job_rx) = mpsc::channel::<SyncJob>();
            let (done_tx, done_rx) = mpsc::channel();
            let paths = self.paths.clone();
            std::thread::spawn(move || {
                for job in job_rx {
                    let done = match job {
                        SyncJob::All => SyncDone::All(
                            sync::sync_all(&paths, |_| {}).map_err(|e| format!("{:#}", e)),
                        ),
                        SyncJob::Push(cal) => {
                            let res =
                                sync::push_calendar(&paths, &cal).map_err(|e| format!("{:#}", e));
                            SyncDone::Push(cal, res)
                        }
                    };
                    if done_tx.send(done).is_err() {
                        return;
                    }
                }
            });
            self.jobs = Some(job_tx);
            self.done = Some(done_rx);
        }
        if let SyncJob::All = job {
            self.full_sync_pending = true;
        }
        if self.jobs.as_ref().is_some_and(|tx| tx.send(job).is_ok()) {
            self.pending += 1;
        }
    }

    fn poll(&mut self) -> Option<SyncDone> {
        let rx = self.done.as_ref()?;
        match rx.try_recv() {
            Ok(done) => {
                self.pending = self.pending.saturating_sub(1);
                if matches!(done, SyncDone::All(_)) {
                    self.full_sync_pending = false;
                }
                Some(done)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.pending = 0;
                self.full_sync_pending = false;
                None
            }
        }
    }

    pub fn busy(&self) -> bool {
        self.pending > 0
    }

    pub fn full_sync_running(&self) -> bool {
        self.full_sync_pending
    }
}

pub struct App {
    pub store: Store,
    pub view: ViewMode,
    /// Canonical date cursor shared by every view.
    pub selected_date: NaiveDate,
    pub selected: Option<EventId>,
    /// First visible timeline row (rows from midnight).
    pub scroll_row: u16,
    /// Timeline rows visible in the Day/Week views.
    pub viewport_rows: u16,
    pub modal: Modal,
    pub yank: Option<Yank>,
    pub running: bool,
    pub sync: SyncWorker,
    pub spinner: usize,
    status: Option<(String, Instant)>,
    /// Where day navigation tries to land; kept across days without events.
    anchor: Option<Anchor>,
}

/// Time-of-day target used when moving between days.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Anchor {
    /// Minutes after midnight of the previously selected event's start.
    At(i64),
    AllDay,
}

impl App {
    pub fn new(store: Store) -> Self {
        let viewport_rows = 48;
        let rph = layout::rows_per_hour(viewport_rows);
        let scroll_row = (store.config.timeline_start_hour.min(23) as u16) * rph;
        let sync = SyncWorker::new(store.paths.clone());
        let mut app = Self {
            store,
            view: ViewMode::Week,
            selected_date: Local::now().date_naive(),
            selected: None,
            scroll_row,
            viewport_rows,
            modal: Modal::None,
            yank: None,
            running: true,
            sync,
            spinner: 0,
            status: None,
            anchor: None,
        };
        app.select_nearest_to_now();
        app
    }

    // ── status line ────────────────────────────────────────────────────

    pub fn set_status(&mut self, msg: impl Into<String>) {
        self.status = Some((msg.into(), Instant::now()));
    }

    pub fn status(&self) -> Option<&str> {
        self.status
            .as_ref()
            .filter(|(_, at)| at.elapsed() < StdDuration::from_secs(4))
            .map(|(m, _)| m.as_str())
    }

    // ── sync ───────────────────────────────────────────────────────────

    pub fn has_remote_calendars(&self) -> bool {
        self.store.config.calendars.iter().any(|c| c.is_remote())
    }

    pub fn request_sync(&mut self) {
        if self.sync.full_sync_running() {
            self.set_status("Sync already in progress...");
            return;
        }
        self.sync.submit(SyncJob::All);
    }

    /// Uploads changes of a remote calendar in the background.
    fn request_push(&mut self, calendar_id: &str) {
        if self
            .store
            .config
            .calendar(calendar_id)
            .is_some_and(|c| c.kind != CalendarKind::Local)
        {
            self.sync.submit(SyncJob::Push(calendar_id.to_string()));
        }
    }

    /// Called every tick: advances the spinner and applies finished jobs.
    pub fn poll_sync(&mut self) {
        if self.sync.busy() {
            self.spinner = self.spinner.wrapping_add(1);
        }
        while let Some(done) = self.sync.poll() {
            match done {
                SyncDone::All(Ok(reports)) => {
                    self.reload_store();
                    let failed: Vec<&CalendarReport> =
                        reports.iter().filter(|r| r.result.is_err()).collect();
                    let changes: usize = reports
                        .iter()
                        .filter_map(|r| r.result.as_ref().ok())
                        .map(|o| o.changes())
                        .sum();
                    match failed.first() {
                        Some(r) => self.set_status(format!(
                            "✗ {} of {} calendar(s) failed — {}: {}",
                            failed.len(),
                            reports.len(),
                            r.name,
                            r.result
                                .as_ref()
                                .err()
                                .map(String::as_str)
                                .unwrap_or_default()
                        )),
                        None if reports.is_empty() => self
                            .set_status("No remote calendars — run 'rescal login' to connect one"),
                        None => self.set_status(format!(
                            "✓ Synced {} calendar(s), {} change(s)",
                            reports.len(),
                            changes
                        )),
                    }
                }
                SyncDone::All(Err(e)) => self.set_status(format!("✗ Sync error: {}", e)),
                SyncDone::Push(_, Ok(Some(o))) if !o.errors.is_empty() => {
                    self.set_status(format!("✗ Upload error: {}", o.errors[0]));
                }
                SyncDone::Push(_, Ok(_)) => {}
                SyncDone::Push(cal, Err(e)) => {
                    self.set_status(format!(
                        "Offline: changes to '{}' will sync later ({})",
                        cal, e
                    ));
                }
            }
        }
    }

    fn reload_store(&mut self) {
        if let Err(e) = self.store.reload() {
            self.set_status(format!("✗ Failed to reload calendars: {:#}", e));
        }
        if self
            .selected
            .as_ref()
            .is_some_and(|id| self.store.get(id).is_none())
        {
            self.selected = None;
            self.auto_select();
        }
    }

    // ── timeline geometry ──────────────────────────────────────────────

    pub fn rows_per_hour(&self) -> u16 {
        layout::rows_per_hour(self.viewport_rows)
    }

    fn max_scroll(&self) -> u16 {
        layout::total_rows(self.viewport_rows).saturating_sub(self.viewport_rows)
    }

    pub fn set_viewport_rows(&mut self, rows: u16) {
        if rows == self.viewport_rows {
            return;
        }
        let (old, new) = (self.rows_per_hour(), layout::rows_per_hour(rows));
        self.viewport_rows = rows;
        if old != new && old > 0 {
            self.scroll_row =
                (f32::from(self.scroll_row) / f32::from(old) * f32::from(new)).round() as u16;
        }
        self.scroll_row = self.scroll_row.min(self.max_scroll());
    }

    pub fn scroll_down(&mut self, rows: u16) {
        self.scroll_row = (self.scroll_row + rows).min(self.max_scroll());
    }

    pub fn scroll_up(&mut self, rows: u16) {
        self.scroll_row = self.scroll_row.saturating_sub(rows);
    }

    /// Scrolls so `[start, end)` minutes of the day are visible.
    fn ensure_minutes_visible(&mut self, start: i64, end: i64) {
        let rph = self.rows_per_hour();
        let top = layout::row_of(start, rph).max(0) as u16;
        let bottom = layout::row_of(end.max(start + 15), rph).max(i64::from(top) + 2) as u16;
        if top < self.scroll_row {
            self.scroll_row = top.saturating_sub(1);
        } else if bottom > self.scroll_row + self.viewport_rows {
            self.scroll_row = (bottom + 1)
                .saturating_sub(self.viewport_rows)
                .min(self.max_scroll());
        }
    }

    fn ensure_selected_visible(&mut self) {
        let span = self
            .selected_occurrence()
            .and_then(|o| o.minutes_on(self.selected_date))
            .filter(|_| self.selected_event().is_some_and(|e| !e.all_day));
        if let Some((start, end)) = span {
            self.ensure_minutes_visible(start, end);
        }
    }

    // ── queries ────────────────────────────────────────────────────────

    pub fn occurrences(&self, date: NaiveDate) -> Vec<Occurrence<'_>> {
        self.store.index().occurrences_on(date)
    }

    pub fn selected_event(&self) -> Option<&Event> {
        self.store.get(self.selected.as_ref()?)
    }

    fn selected_occurrence(&self) -> Option<Occurrence<'_>> {
        let id = self.selected.as_ref()?;
        self.occurrences(self.selected_date)
            .into_iter()
            .find(|o| &o.id() == id)
    }

    pub fn search_results(&self, query: &str) -> Vec<&Event> {
        query::search(self.store.index(), query, None)
    }

    pub fn is_yank_mode(&self) -> bool {
        self.yank.is_some()
    }

    // ── navigation ─────────────────────────────────────────────────────

    pub fn switch_view(&mut self, view: ViewMode) {
        self.view = view;
        self.auto_select();
    }

    /// Moves the date cursor and selects the event starting closest to the
    /// time of the previously selected one (`h` / `l` / `w` / `b`).
    pub fn move_days(&mut self, days: i64) {
        let anchor = self.navigation_anchor();
        self.anchor = Some(anchor);
        self.selected_date += Duration::days(days);
        self.select_at(anchor);
    }

    /// The selected event's start time, or — on a day without a selection —
    /// the last anchor, or the middle of the visible timeline.
    fn navigation_anchor(&self) -> Anchor {
        match self.selected_occurrence() {
            Some(o) if o.event.all_day => Anchor::AllDay,
            Some(o) => {
                Anchor::At(o.minutes_on(self.selected_date).map_or(o.start_minutes(), |(s, _)| s))
            }
            None => self.anchor.unwrap_or_else(|| {
                let row = i64::from(self.scroll_row + self.viewport_rows / 2);
                Anchor::At(row * 60 / i64::from(self.rows_per_hour().max(1)))
            }),
        }
    }

    /// Selects the selected day's event nearest to `anchor`: the timed event
    /// whose start is closest (earlier wins ties), or an all-day event when
    /// that is what was selected or the day has nothing else.
    fn select_at(&mut self, anchor: Anchor) {
        let occurrences = self.occurrences(self.selected_date);
        let first_all_day = occurrences.iter().find(|o| o.event.all_day).map(|o| o.id());
        let nearest_timed = |target: i64| {
            occurrences
                .iter()
                .filter(|o| !o.event.all_day)
                .min_by_key(|o| ((o.start_minutes() - target).abs(), o.start))
                .map(|o| o.id())
        };
        let pick = match anchor {
            Anchor::AllDay => first_all_day.clone().or_else(|| nearest_timed(0)),
            Anchor::At(target) => nearest_timed(target).or(first_all_day),
        };
        drop(occurrences);
        self.selected = pick;
        self.ensure_selected_visible();
    }

    pub fn next_day(&mut self) {
        self.move_days(1);
    }

    pub fn prev_day(&mut self) {
        self.move_days(-1);
    }

    pub fn shift_months(&mut self, months: i32) {
        let d = self.selected_date;
        let total = d.year() * 12 + d.month0() as i32 + months;
        if let Some(first) =
            NaiveDate::from_ymd_opt(total.div_euclid(12), total.rem_euclid(12) as u32 + 1, 1)
        {
            self.selected_date = first;
        }
        self.auto_select();
    }

    /// `w`: 3 days (Day), 1 week (Week), 1 month (Month), 1 year (Year).
    pub fn next_interval(&mut self) {
        match self.view {
            ViewMode::Day => self.move_days(3),
            ViewMode::Week => self.move_days(7),
            ViewMode::Month => self.shift_months(1),
            ViewMode::Year => self.shift_months(12),
        }
    }

    pub fn prev_interval(&mut self) {
        match self.view {
            ViewMode::Day => self.move_days(-3),
            ViewMode::Week => self.move_days(-7),
            ViewMode::Month => self.shift_months(-1),
            ViewMode::Year => self.shift_months(-12),
        }
    }

    /// `g` / `G` in Month and Year views.
    pub fn jump_to_period_edge(&mut self, last: bool) {
        let d = self.selected_date;
        let target = match (self.view, last) {
            (ViewMode::Year, false) => NaiveDate::from_ymd_opt(d.year(), 1, 1),
            (ViewMode::Year, true) => NaiveDate::from_ymd_opt(d.year(), 12, 31),
            (_, false) => d.with_day(1),
            (_, true) => {
                let next = if d.month() == 12 {
                    NaiveDate::from_ymd_opt(d.year() + 1, 1, 1)
                } else {
                    NaiveDate::from_ymd_opt(d.year(), d.month() + 1, 1)
                };
                next.and_then(|n| n.pred_opt())
            }
        };
        if let Some(t) = target {
            self.selected_date = t;
            self.auto_select();
        }
    }

    pub fn jump_today(&mut self) {
        self.selected_date = Local::now().date_naive();
        self.select_nearest_to_now();
        if self.selected.is_none() {
            self.set_status("Jumped to today (no events)");
        }
    }

    /// Keeps the selection if it occurs on the selected day, otherwise
    /// selects the day's first event.
    pub fn auto_select(&mut self) {
        let ids: Vec<EventId> = self
            .occurrences(self.selected_date)
            .iter()
            .map(|o| o.id())
            .collect();
        if !self.selected.as_ref().is_some_and(|s| ids.contains(s)) {
            self.selected = ids.into_iter().next();
        }
        self.ensure_selected_visible();
    }

    /// Selects the event closest to the current time on the selected day,
    /// or centers the timeline on "now" when the day is empty.
    pub fn select_nearest_to_now(&mut self) {
        let now = Local::now().time();
        let now_min = i64::from(now.hour()) * 60 + i64::from(now.minute());
        let day = self.selected_date;
        let best = self
            .occurrences(day)
            .into_iter()
            .filter_map(|o| {
                let (s, e) = o.minutes_on(day)?;
                let distance = if now_min < s {
                    s - now_min
                } else {
                    (now_min - e).max(0)
                };
                Some((distance, o.id(), o.event.clean_summary(), o.time_range()))
            })
            .min_by_key(|(distance, ..)| *distance);
        match best {
            Some((_, id, summary, range)) => {
                self.selected = Some(id);
                self.set_status(format!("Today: \"{}\" ({})", summary, range));
                self.ensure_selected_visible();
            }
            None => {
                self.selected = None;
                let row = layout::row_of(now_min, self.rows_per_hour()) as u16;
                self.scroll_row = row
                    .saturating_sub(self.viewport_rows / 3)
                    .min(self.max_scroll());
            }
        }
    }

    /// `j` / `k`: moves between the selected day's events without wrapping;
    /// at either end it scrolls the timeline instead.
    pub fn select_relative(&mut self, step: isize) {
        let occ = self.day_entries();
        if occ.is_empty() {
            self.selected = None;
            if step > 0 {
                self.scroll_down(2)
            } else {
                self.scroll_up(2)
            }
            self.set_status("No events on this day");
            return;
        }
        let current = self
            .selected
            .as_ref()
            .and_then(|s| occ.iter().position(|(id, ..)| id == s));
        let target = match current {
            None if step > 0 => Some(0),
            None => Some(occ.len() - 1),
            Some(i) => i.checked_add_signed(step).filter(|&n| n < occ.len()),
        };
        let message = match target {
            Some(i) => {
                let (id, summary, range) = occ[i].clone();
                self.selected = Some(id);
                format!("Focused: \"{}\" ({})", summary, range)
            }
            None => {
                let edge = if step > 0 { "Last" } else { "First" };
                if step > 0 {
                    self.scroll_down(2)
                } else {
                    self.scroll_up(2)
                }
                current.map_or_else(String::new, |i| format!("{} event: \"{}\"", edge, occ[i].1))
            }
        };
        self.set_status(message);
        self.ensure_selected_visible();
    }

    /// `(id, summary, time range)` of the selected day's occurrences.
    fn day_entries(&self) -> Vec<(EventId, String, String)> {
        self.occurrences(self.selected_date)
            .iter()
            .map(|o| (o.id(), o.event.clean_summary(), o.time_range()))
            .collect()
    }

    pub fn select_next_event(&mut self) {
        self.select_relative(1);
    }

    pub fn select_prev_event(&mut self) {
        self.select_relative(-1);
    }

    /// `g` / `G` in Day and Week views.
    pub fn select_edge_event(&mut self, last: bool) {
        let mut occ = self.day_entries();
        let pick = if last {
            occ.pop()
        } else {
            occ.into_iter().next()
        };
        if let Some((id, summary, _)) = pick {
            self.selected = Some(id);
            self.set_status(format!(
                "Focused {} event: \"{}\"",
                if last { "last" } else { "first" },
                summary
            ));
            self.ensure_selected_visible();
        }
    }

    // ── in-place edits ─────────────────────────────────────────────────

    fn modify_selected(
        &mut self,
        verb: &str,
        change: impl FnOnce(&mut Event) -> bool,
    ) -> Option<Event> {
        let occ = self.selected_occurrence()?;
        let id = occ.id();
        let occ_start = occ.start;
        match self.store.modify_occurrence(&id, occ_start, change) {
            Ok(Some(ev)) => {
                let new_id = ev.id();
                self.selected = Some(new_id.clone());
                self.request_push(&new_id.calendar_id);
                Some(ev)
            }
            Ok(None) => None,
            Err(e) => {
                self.set_status(format!("✗ Cannot {}: {:#}", verb, e));
                None
            }
        }
    }

    /// `Ctrl+j` / `Ctrl+k`: change duration by `delta` minutes (min 15m).
    pub fn resize_selected(&mut self, delta: i64) {
        if self.selected.is_none() {
            return;
        }
        match self.modify_selected("resize", |e| !e.all_day && e.resize(delta)) {
            Some(ev) => {
                self.set_status(format!(
                    "Resized \"{}\": {}-{} ({}m)",
                    ev.clean_summary(),
                    ev.start.format("%H:%M"),
                    ev.end.format("%H:%M"),
                    ev.duration_minutes()
                ));
                self.ensure_selected_visible();
            }
            None if self.status().is_none_or(|s| !s.starts_with('✗')) => {
                self.set_status("Cannot reduce duration below 15 minutes");
            }
            None => {}
        }
    }

    /// `Shift+J` / `Shift+K`: move by `delta` minutes.
    pub fn shift_selected_minutes(&mut self, delta: i64) {
        if self.selected_event().is_some_and(|e| e.all_day) {
            self.set_status("All-day events move by days (Shift+H / Shift+L)");
            return;
        }
        let old_start_date = self.selected_occurrence().map(|o| o.start.date());
        if let Some(ev) = self.modify_selected("move", |e| {
            e.shift_minutes(delta);
            true
        }) {
            if old_start_date == Some(self.selected_date) || self.selected_occurrence().is_none() {
                self.selected_date = ev.start.date();
            }
            let when = if old_start_date != Some(ev.start.date()) {
                format!(
                    "{} {}-{}",
                    ev.start.format("%a %d %b"),
                    ev.start.format("%H:%M"),
                    ev.end.format("%H:%M")
                )
            } else {
                format!("{}-{}", ev.start.format("%H:%M"), ev.end.format("%H:%M"))
            };
            self.set_status(format!("Moved \"{}\" to {}", ev.clean_summary(), when));
            self.ensure_selected_visible();
        }
    }

    /// `Shift+H` / `Shift+L`: move to another day, same time.
    pub fn shift_selected_days(&mut self, delta: i64) {
        if let Some(ev) = self.modify_selected("move", |e| {
            e.shift_days(delta);
            true
        }) {
            self.selected_date += Duration::days(delta);
            let time = if ev.all_day {
                String::new()
            } else {
                format!(" ({}-{})", ev.start.format("%H:%M"), ev.end.format("%H:%M"))
            };
            self.set_status(format!(
                "Moved \"{}\" to {}{}",
                ev.clean_summary(),
                self.selected_date.format("%a %d %b"),
                time
            ));
            self.ensure_selected_visible();
        }
    }

    // ── delete ─────────────────────────────────────────────────────────

    pub fn request_delete(&mut self) {
        if let Some(occ) = self.selected_occurrence() {
            let occurrence_start =
                (occ.event.recurrence_id.is_none() && occ.event.rrule.is_some())
                    .then_some(occ.start);
            self.modal = Modal::ConfirmDelete {
                id: occ.id(),
                title: occ.event.clean_summary(),
                occurrence_start,
            };
        }
    }

    pub fn confirm_delete(&mut self) {
        if let Modal::ConfirmDelete {
            id,
            occurrence_start,
            ..
        } = std::mem::replace(&mut self.modal, Modal::None)
        {
            let res = match occurrence_start {
                Some(occ_start) => self
                    .store
                    .delete_occurrence(&id, occ_start)
                    .map(|r| (r, "Occurrence deleted")),
                None => self.store.delete(&id).map(|r| (r, "Event deleted")),
            };
            match res {
                Ok((_, msg)) => {
                    self.request_push(&id.calendar_id);
                    self.set_status(msg);
                    self.selected = None;
                    self.auto_select();
                }
                Err(e) => self.set_status(format!("✗ Cannot delete: {:#}", e)),
            }
        }
    }

    // ── forms ──────────────────────────────────────────────────────────

    pub fn open_add_form(&mut self) {
        let now = Local::now().time();
        let start = NaiveTime::from_hms_opt(now.hour(), now.minute(), 0).unwrap_or(now);
        let calendar = self.store.config.default_calendar.clone();
        self.modal = Modal::Form(EventForm::new_event(self.selected_date, start, &calendar));
    }

    pub fn open_edit_form(&mut self) {
        match self.selected_occurrence() {
            Some(occ) => {
                let occurrence_start =
                    (occ.event.recurrence_id.is_none() && occ.event.rrule.is_some())
                        .then_some(occ.start);
                let form = EventForm::from_event(
                    FormKind::Edit {
                        id: occ.id(),
                        occurrence_start,
                    },
                    occ.event,
                    occ.start.date(),
                );
                self.modal = Modal::Form(form);
            }
            None => self.set_status("No event selected to edit"),
        }
    }

    pub fn open_duplicate_form(&mut self) {
        match self.selected_event() {
            Some(ev) => {
                let form =
                    EventForm::from_event(FormKind::Duplicate(ev.id()), ev, self.selected_date);
                self.modal = Modal::Form(form);
                self.set_status("Duplicate: adjust the details, Enter to create");
            }
            None => self.set_status("No event selected to duplicate"),
        }
    }

    /// Validates and saves the open form. On invalid input the form stays
    /// open with an error message.
    pub fn save_form(&mut self) {
        let Modal::Form(form) = &mut self.modal else {
            return;
        };
        let values = match form.values(Local::now().date_naive()) {
            Ok(v) => v,
            Err(e) => {
                form.error = Some(e);
                return;
            }
        };
        let calendar = match self.store.config.find_calendar(&values.calendar) {
            Some(c) if !c.read_only => c.id.clone(),
            Some(c) => {
                form.error = Some(format!("Calendar '{}' is read-only", c.name));
                return;
            }
            None => {
                form.error = Some(format!("Unknown calendar '{}'", values.calendar));
                return;
            }
        };
        let kind = form.kind.clone();
        let apply = |e: &mut Event| {
            e.summary = values.title.clone();
            e.start = values.start;
            e.end = values.end;
            e.all_day = values.all_day;
            e.location = values.location.clone();
            e.calendar_id = calendar.clone();
        };
        let result = match &kind {
            FormKind::Add => {
                let mut ev = Event::new(&calendar, &values.title, values.start, values.end);
                apply(&mut ev);
                self.store.add(ev).map(|id| (id, None))
            }
            FormKind::Duplicate(source) => match self.store.get(source).cloned() {
                Some(src) => {
                    let mut ev = src.duplicate();
                    apply(&mut ev);
                    self.store.add(ev).map(|id| (id, None))
                }
                None => Err(anyhow::anyhow!("the original event no longer exists")),
            },
            FormKind::Edit {
                id,
                occurrence_start: Some(occ_start),
            } => {
                if calendar != id.calendar_id {
                    Err(anyhow::anyhow!(
                        "A single occurrence of a recurring event cannot change calendar"
                    ))
                } else {
                    match self.store.modify_occurrence(id, *occ_start, |e| {
                        apply(e);
                        true
                    }) {
                        Ok(Some(ev)) => Ok((ev.id(), None)),
                        Ok(None) => Err(anyhow::anyhow!("the event no longer exists")),
                        Err(e) => Err(e),
                    }
                }
            }
            FormKind::Edit {
                id,
                occurrence_start: None,
            } => match self.store.get(id).cloned() {
                Some(mut ev) => {
                    apply(&mut ev);
                    let new_id = EventId {
                        calendar_id: calendar.clone(),
                        ..id.clone()
                    };
                    self.store
                        .update(id, ev)
                        .map(|()| (new_id, Some(id.calendar_id.clone())))
                }
                None => Err(anyhow::anyhow!("the event no longer exists")),
            },
        };
        match result {
            Ok((id, previous_calendar)) => {
                self.modal = Modal::None;
                if let Some(prev) = previous_calendar.filter(|p| *p != id.calendar_id) {
                    self.request_push(&prev);
                }
                self.request_push(&id.calendar_id);
                self.selected_date = values.start.date();
                self.selected = Some(id);
                self.set_status(match kind {
                    FormKind::Add => format!("Created \"{}\"", values.title),
                    FormKind::Edit { .. } => format!("Updated \"{}\"", values.title),
                    FormKind::Duplicate(_) => format!("Duplicated \"{}\"", values.title),
                });
                self.ensure_selected_visible();
            }
            Err(e) => {
                if let Modal::Form(form) = &mut self.modal {
                    form.error = Some(format!("{:#}", e));
                }
            }
        }
    }

    // ── yank & paste ───────────────────────────────────────────────────

    pub fn yank_selected(&mut self) {
        match self.selected_event().cloned() {
            Some(ev) => {
                self.set_status(format!(
                    "Yanked \"{}\" — [h/l] day  [j/k] hour  [p] paste  [Esc] cancel",
                    ev.clean_summary()
                ));
                self.yank = Some(Yank {
                    cursor: ev.start.time(),
                    event: ev,
                });
            }
            None => self.set_status("No event selected to yank"),
        }
    }

    pub fn move_yank_hours(&mut self, delta: i64) {
        let Some(yank) = &mut self.yank else {
            return;
        };
        let hour = (i64::from(yank.cursor.hour()) + delta).clamp(0, 23) as u32;
        yank.cursor = NaiveTime::from_hms_opt(hour, yank.cursor.minute(), 0).unwrap_or(yank.cursor);
        let (cursor, minutes) = (yank.cursor, yank.event.duration_minutes());
        let start = i64::from(cursor.hour()) * 60 + i64::from(cursor.minute());
        self.ensure_minutes_visible(start, start + minutes);
        self.set_status(format!(
            "Target: {} {}",
            self.selected_date.format("%a %d %b"),
            cursor.format("%H:%M")
        ));
    }

    /// Keeps the ghost preview visible after day navigation in yank mode.
    pub fn follow_yank_cursor(&mut self) {
        if let Some(y) = &self.yank {
            let start = i64::from(y.cursor.hour()) * 60 + i64::from(y.cursor.minute());
            let end = start + y.event.duration_minutes();
            self.ensure_minutes_visible(start, end);
        }
    }

    pub fn cancel_yank(&mut self) {
        self.yank = None;
        self.set_status("Yank cancelled");
    }

    pub fn paste(&mut self) {
        let Some(yank) = self.yank.take() else {
            self.set_status("Nothing yanked: select an event and press [y] first");
            return;
        };
        let mut ev = yank.event.duplicate();
        ev.move_to(NaiveDateTime::new(self.selected_date, yank.cursor));
        let summary = ev.clean_summary();
        match self.store.add(ev) {
            Ok(id) => {
                self.request_push(&id.calendar_id);
                self.selected = Some(id);
                self.set_status(format!(
                    "Pasted \"{}\" at {} {}",
                    summary,
                    self.selected_date,
                    yank.cursor.format("%H:%M")
                ));
            }
            Err(e) => self.set_status(format!("✗ Cannot paste: {:#}", e)),
        }
    }

    // ── search ─────────────────────────────────────────────────────────

    pub fn open_search(&mut self) {
        self.modal = Modal::Search {
            query: String::new(),
            selected: 0,
        };
    }

    pub fn move_search_selection(&mut self, delta: isize) {
        let query = match &self.modal {
            Modal::Search { query, .. } => query.clone(),
            _ => return,
        };
        let max_idx = self.search_results(&query).len().saturating_sub(1);
        if let Modal::Search { selected, .. } = &mut self.modal {
            if delta < 0 {
                *selected = selected.saturating_sub(delta.unsigned_abs());
            } else {
                *selected = selected.saturating_add(delta as usize).min(max_idx);
            }
        }
    }

    pub fn jump_to_search_result(&mut self) {
        let Modal::Search { query, selected } = std::mem::replace(&mut self.modal, Modal::None)
        else {
            return;
        };
        let target = self
            .search_results(&query)
            .get(selected)
            .map(|e| (e.start.date(), e.id(), e.clean_summary()));
        if let Some((date, id, summary)) = target {
            self.selected_date = date;
            self.selected = Some(id);
            self.set_status(format!("Focused: \"{}\"", summary));
            self.ensure_selected_visible();
        }
    }
}

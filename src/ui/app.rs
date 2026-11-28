//! Main application state, Elm update loop, Top Bar, and daemon/tray lifecycle.

use crate::rclone::browser::{self, LsEntry};
use crate::rclone::command::{is_bare_remote_root, TransferMode, TransferRequest};
use crate::rclone::log_parser::{ParsedLine, RcloneStats};
use crate::rclone::runner::{self, RunnerEvent};
use crate::scheduler::model::{
    load_schedules_sync, save_schedules, try_compute_next_run, ScheduleKind, ScheduledJob,
};
use crate::tray::{self, TrayAction, TrayHandle};
use crate::ui::{browser_view, monitor_view, scheduler_view, transfer_view};
use chrono::{DateTime, Local, Utc};
use iced::widget::{button, column, container, row, rule, text};
use iced::{window, Alignment, Background, Border, Color, Element, Length, Subscription, Task, Theme};
use std::collections::{HashMap, VecDeque};
use std::time::Duration;
use tokio::sync::watch;
use uuid::Uuid;

pub const MAX_LOG_ENTRIES: usize = 5_000;

/// Primary navigation tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Transfer,
    Browser,
    Monitor,
    Scheduler,
}

/// Filter for the Monitor & Log viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFilter {
    All,
    TransfersOnly,
    ErrorsOnly,
}

/// A single timestamped entry in the in-memory log ring buffer.
#[derive(Debug, Clone)]
pub struct LogEntry {
    pub timestamp: String,
    pub level: String,
    pub message: String,
    pub dry_run: bool,
}

/// Grace period for normal scheduler tick latency on `Daily` jobs (5 minutes).
const DAILY_GRACE_PERIOD_SECS: i64 = 300;

/// State of the currently running rclone transfer (Single Active Transfer policy).
#[derive(Debug, Clone)]
pub struct ActiveTransfer {
    pub pid: u32,
    pub command_preview: String,
    pub dry_run: bool,
    pub stats: RcloneStats,
    pub schedule_id: Option<Uuid>,
    pub schedule_revision: Option<u64>,
    pub cancel_tx: watch::Sender<bool>,
}

/// Loading state for the Remote & Local Browser tab.
#[derive(Debug, Clone)]
pub enum BrowserLoadState {
    Idle,
    Loading,
    Loaded(Vec<LsEntry>),
    Error(String),
}

/// Action to execute when the user confirms a destructive `Sync`/`Move` modal.
#[derive(Debug, Clone)]
pub enum ConfirmAction {
    StartTransfer {
        request: TransferRequest,
        schedule_id: Option<Uuid>,
    },
    SaveSchedule {
        job: ScheduledJob,
        is_edit: bool,
    },
}

/// Confirmation modal state for destructive modes (`Sync` / `Move`).
#[derive(Debug, Clone)]
pub struct ConfirmModal {
    pub request: TransferRequest,
    pub bare_remote_warning: bool,
    pub action: ConfirmAction,
}

/// Form state for creating or editing a scheduled job.
#[derive(Debug, Clone)]
pub struct ScheduleForm {
    pub editing_id: Option<Uuid>,
    pub name: String,
    pub source: String,
    pub destination: String,
    pub mode: TransferMode,
    pub is_daily: bool,
    pub interval_minutes: String,
    pub daily_hour: String,
    pub daily_minute: String,
    pub error: Option<String>,
}

impl Default for ScheduleForm {
    fn default() -> Self {
        Self {
            editing_id: None,
            name: String::new(),
            source: String::new(),
            destination: String::new(),
            mode: TransferMode::Copy,
            is_daily: false,
            interval_minutes: "60".to_string(),
            daily_hour: "22".to_string(),
            daily_minute: "00".to_string(),
            error: None,
        }
    }
}

/// Root Iced daemon state.
pub struct App {
    pub main_window: Option<window::Id>,
    pub active_tab: Tab,
    pub _tray: Option<TrayHandle>,
    pub tray_ids: Option<(String, String)>,

    // Transfer tab state
    pub source_input: String,
    pub destination_input: String,
    pub mode: TransferMode,
    pub transfer_error: Option<String>,
    pub confirm_modal: Option<ConfirmModal>,

    // Active job & logs
    pub active_transfer: Option<ActiveTransfer>,
    pub logs: VecDeque<LogEntry>,
    pub log_filter: LogFilter,
    pub last_status_banner: Option<String>,

    // Browser tab state
    pub remotes: Vec<String>,
    pub remotes_loading: bool,
    pub remotes_request_id: u64,
    pub browser_path: String,
    pub browser_loaded_path: String,
    pub browser_target_path: String,
    pub browser_state: BrowserLoadState,
    pub browser_cache: HashMap<String, Vec<LsEntry>>,
    pub browser_request_id: u64,

    // Scheduler tab state
    pub schedules: Vec<ScheduledJob>,
    pub schedule_form: Option<ScheduleForm>,
    pub scheduler_status: Option<String>,
    pub schedule_load_error: Option<String>,
    pub schedule_save_seq: u64,
    pub schedule_saved_seq: u64,

    // Graceful shutdown state
    pub pending_exit: bool,
}

/// All application messages (UI + background async events).
#[derive(Debug, Clone)]
pub enum Message {
    // Window & Tray
    WindowOpened(window::Id),
    CloseRequested(window::Id),
    TrayEvent(TrayAction),
    SelectTab(Tab),

    // Transfer tab
    SourceChanged(String),
    DestinationChanged(String),
    ModeSelected(TransferMode),
    PickSourceFolder,
    PickDestinationFolder,
    SourceFolderPicked(Option<String>),
    DestinationFolderPicked(Option<String>),
    RequestDryRun,
    RequestRun,
    ConfirmModalProceed,
    ConfirmModalCancel,
    StopActiveTransfer,
    RunnerEvent(RunnerEvent),

    // Browser tab
    RefreshRemotes,
    RemotesLoaded(u64, Result<Vec<String>, String>),
    BrowserPathChanged(String),
    NavigateTo(String),
    NavigateUp,
    RefreshBrowser,
    BrowserLoaded {
        request_id: u64,
        path: String,
        result: Result<Vec<LsEntry>, String>,
    },
    UseAsSource(String),
    UseAsDestination(String),

    // Monitor & Log tab
    SetLogFilter(LogFilter),
    CopyLogsToClipboard,
    ClearLogs,

    // Scheduler tab
    SchedulerTick(DateTime<Utc>),
    ToggleSchedule(Uuid),
    RunScheduleNow(Uuid),
    DeleteSchedule(Uuid),
    OpenNewScheduleForm,
    OpenEditScheduleForm(Uuid),
    CloseScheduleForm,
    ScheduleFormName(String),
    ScheduleFormSource(String),
    ScheduleFormDestination(String),
    ScheduleFormMode(TransferMode),
    ScheduleFormKind(bool),
    ScheduleFormInterval(String),
    ScheduleFormHour(String),
    ScheduleFormMinute(String),
    SaveScheduleForm,
    SchedulesSaved(u64, Result<(), String>),
}

impl App {
    /// Initializes the daemon, loads saved schedules, opens the main window, and registers the tray.
    pub fn new() -> (Self, Task<Message>) {
        let tray_setup = tray::init_tray();
        let (tray_handle, tray_ids, tray_warn) = match tray_setup {
            Ok((handle, show_id, quit_id)) => (Some(handle), Some((show_id, quit_id)), None),
            Err(err) => (None, None, Some(err)),
        };

        let home_dir = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
        let mut logs = VecDeque::with_capacity(MAX_LOG_ENTRIES);
        if let Some(warn) = tray_warn {
            logs.push_back(LogEntry {
                timestamp: now_hms(),
                level: "warn".to_string(),
                message: format!("System tray tidak aktif: {warn}"),
                dry_run: false,
            });
        }

        let (schedules, schedule_load_error, scheduler_status) = match load_schedules_sync() {
            Ok(list) => (list, None, None),
            Err(err) => (Vec::new(), Some(err.clone()), Some(err)),
        };

        let app = Self {
            main_window: None,
            active_tab: Tab::Transfer,
            _tray: tray_handle,
            tray_ids,
            source_input: String::new(),
            destination_input: String::new(),
            mode: TransferMode::Copy,
            transfer_error: None,
            confirm_modal: None,
            active_transfer: None,
            logs,
            log_filter: LogFilter::All,
            last_status_banner: None,
            remotes: Vec::new(),
            remotes_loading: true,
            remotes_request_id: 1,
            browser_path: home_dir.clone(),
            browser_loaded_path: home_dir.clone(),
            browser_target_path: home_dir.clone(),
            browser_state: BrowserLoadState::Idle,
            browser_cache: HashMap::new(),
            browser_request_id: 1,
            schedules,
            schedule_form: None,
            scheduler_status,
            schedule_load_error,
            schedule_save_seq: 0,
            schedule_saved_seq: 0,
            pending_exit: false,
        };

        let (id, open_task) = window::open(default_window_settings());
        let mut app = app;
        app.main_window = Some(id);
        let load_remotes_task = Task::perform(
            async { browser::list_remotes().await.map_err(|e| e.to_string()) },
            |res| Message::RemotesLoaded(1, res),
        );
        let load_home_task = app.fetch_browser_task(home_dir, 1);

        (
            app,
            Task::batch([
                open_task.map(move |_| Message::WindowOpened(id)),
                load_remotes_task,
                load_home_task,
            ]),
        )
    }

    pub fn title(&self, _window: window::Id) -> String {
        if let Some(active) = &self.active_transfer {
            let tag = if active.dry_run { " [DRY-RUN]" } else { "" };
            format!("Rclone UI RUST — AKTIF{tag} (PID {})", active.pid)
        } else {
            "Rclone UI RUST".to_string()
        }
    }

    pub fn theme(&self, _window: window::Id) -> Theme {
        Theme::Dark
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            window::close_requests().map(Message::CloseRequested),
            iced::time::every(Duration::from_secs(15)).map(|_| Message::SchedulerTick(Utc::now())),
        ];

        if let Some((show_id, quit_id)) = &self.tray_ids {
            let show = show_id.clone();
            let quit = quit_id.clone();
            subs.push(
                Subscription::run_with_id(
                    "tray-events",
                    tray::tray_subscription(show, quit),
                )
                .map(Message::TrayEvent),
            );
        }

        Subscription::batch(subs)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::WindowOpened(id) => {
                if self.main_window.is_none() {
                    self.main_window = Some(id);
                }
                Task::none()
            }
            Message::CloseRequested(id) => {
                if self.main_window != Some(id) {
                    return Task::none();
                }
                let has_enabled_schedules = self.schedules.iter().any(|s| s.enabled);
                let has_active = self.active_transfer.is_some();
                let has_pending_save = self.schedule_saved_seq < self.schedule_save_seq;
                if self._tray.is_some() && (has_enabled_schedules || has_active) {
                    self.main_window = None;
                    window::close(id)
                } else if has_active || has_pending_save {
                    self.pending_exit = true;
                    if has_active {
                        self.cancel_active_if_any();
                        self.last_status_banner = Some(
                            "MENGHENTIKAN — Menunggu rclone berhenti sebelum keluar...".to_string(),
                        );
                    }
                    Task::none()
                } else {
                    iced::exit()
                }
            }
            Message::TrayEvent(TrayAction::ShowWindow) => {
                if let Some(id) = self.main_window {
                    window::gain_focus(id)
                } else {
                    let (id, open_task) = window::open(default_window_settings());
                    self.main_window = Some(id);
                    open_task.map(move |_| Message::WindowOpened(id))
                }
            }
            Message::TrayEvent(TrayAction::Quit) => {
                let has_active = self.active_transfer.is_some();
                let has_pending_save = self.schedule_saved_seq < self.schedule_save_seq;
                if has_active || has_pending_save {
                    self.pending_exit = true;
                    if has_active {
                        self.cancel_active_if_any();
                        self.last_status_banner = Some(
                            "MENGHENTIKAN — Menunggu rclone berhenti sebelum keluar...".to_string(),
                        );
                    }
                    Task::none()
                } else {
                    iced::exit()
                }
            }
            Message::SelectTab(tab) => {
                self.active_tab = tab;
                Task::none()
            }

            // Transfer tab
            Message::SourceChanged(s) => {
                self.source_input = s;
                self.transfer_error = None;
                Task::none()
            }
            Message::DestinationChanged(d) => {
                self.destination_input = d;
                self.transfer_error = None;
                Task::none()
            }
            Message::ModeSelected(m) => {
                self.mode = m;
                Task::none()
            }
            Message::PickSourceFolder => Task::perform(pick_folder_async(), Message::SourceFolderPicked),
            Message::PickDestinationFolder => {
                Task::perform(pick_folder_async(), Message::DestinationFolderPicked)
            }
            Message::SourceFolderPicked(path) => {
                if let Some(p) = path {
                    self.source_input = p;
                    self.transfer_error = None;
                }
                Task::none()
            }
            Message::DestinationFolderPicked(path) => {
                if let Some(p) = path {
                    self.destination_input = p;
                    self.transfer_error = None;
                }
                Task::none()
            }
            Message::RequestDryRun => {
                let req = TransferRequest {
                    source: self.source_input.clone(),
                    destination: self.destination_input.clone(),
                    mode: self.mode,
                    dry_run: true,
                };
                self.start_transfer(req, None)
            }
            Message::RequestRun => {
                let req = TransferRequest {
                    source: self.source_input.clone(),
                    destination: self.destination_input.clone(),
                    mode: self.mode,
                    dry_run: false,
                };
                if let Err(err) = req.validate() {
                    self.transfer_error = Some(err.to_string());
                    return Task::none();
                }
                if req.mode.is_destructive() {
                    self.confirm_modal = Some(ConfirmModal {
                        bare_remote_warning: is_bare_remote_root(&req.destination),
                        action: ConfirmAction::StartTransfer {
                            request: req.clone(),
                            schedule_id: None,
                        },
                        request: req,
                    });
                    Task::none()
                } else {
                    self.start_transfer(req, None)
                }
            }
            Message::ConfirmModalProceed => {
                if let Some(modal) = self.confirm_modal.take() {
                    match modal.action {
                        ConfirmAction::StartTransfer {
                            request,
                            schedule_id,
                        } => self.start_transfer(request, schedule_id),
                        ConfirmAction::SaveSchedule { job, is_edit } => {
                            if is_edit {
                                if let Some(existing) =
                                    self.schedules.iter_mut().find(|j| j.id == job.id)
                                {
                                    *existing = job;
                                }
                            } else {
                                self.schedules.push(job);
                            }
                            self.schedule_form = None;
                            self.scheduler_status = None;
                            self.save_schedules_task()
                        }
                    }
                } else {
                    Task::none()
                }
            }
            Message::ConfirmModalCancel => {
                self.confirm_modal = None;
                Task::none()
            }
            Message::StopActiveTransfer => {
                let dry_run = self.active_transfer.as_ref().is_some_and(|a| a.dry_run);
                self.cancel_active_if_any();
                self.push_log(
                    "warn",
                    "Mengirim sinyal hentikan (SIGTERM) ke rclone...",
                    dry_run,
                );
                Task::none()
            }
            Message::RunnerEvent(event) => self.handle_runner_event(event),

            // Browser tab
            Message::RefreshRemotes => {
                self.remotes_loading = true;
                self.remotes_request_id += 1;
                let req_id = self.remotes_request_id;
                Task::perform(
                    async { browser::list_remotes().await.map_err(|e| e.to_string()) },
                    move |res| Message::RemotesLoaded(req_id, res),
                )
            }
            Message::RemotesLoaded(req_id, res) => {
                if req_id != self.remotes_request_id {
                    return Task::none();
                }
                self.remotes_loading = false;
                match res {
                    Ok(list) => self.remotes = list,
                    Err(err) => self.push_log("error", format!("Gagal memuat daftar remote: {err}"), false),
                }
                Task::none()
            }
            Message::BrowserPathChanged(p) => {
                self.browser_path = p;
                Task::none()
            }
            Message::NavigateTo(path) => {
                self.browser_path = path.clone();
                self.browser_target_path = path.clone();
                self.browser_request_id += 1;
                if let Some(cached) = self.browser_cache.get(&path) {
                    self.browser_loaded_path = path;
                    self.browser_state = BrowserLoadState::Loaded(cached.clone());
                    return Task::none();
                }
                self.browser_state = BrowserLoadState::Loading;
                self.fetch_browser_task(path, self.browser_request_id)
            }
            Message::NavigateUp => {
                if let Some(parent) = browser::parent_path(&self.browser_loaded_path) {
                    return self.update(Message::NavigateTo(parent));
                }
                Task::none()
            }
            Message::RefreshBrowser => {
                let target = if matches!(self.browser_state, BrowserLoadState::Error(_)) {
                    self.browser_target_path.clone()
                } else {
                    self.browser_loaded_path.clone()
                };
                self.browser_target_path = target.clone();
                self.browser_cache.remove(&target);
                self.browser_request_id += 1;
                self.browser_state = BrowserLoadState::Loading;
                self.fetch_browser_task(target, self.browser_request_id)
            }
            Message::BrowserLoaded {
                request_id,
                path,
                result,
            } => {
                if request_id != self.browser_request_id {
                    return Task::none();
                }
                match result {
                    Ok(entries) => {
                        self.browser_loaded_path = path.clone();
                        if self.browser_path == self.browser_target_path {
                            self.browser_path = path.clone();
                        }
                        self.browser_cache.insert(path, entries.clone());
                        self.browser_state = BrowserLoadState::Loaded(entries);
                    }
                    Err(err) => {
                        self.browser_state = BrowserLoadState::Error(err);
                    }
                }
                Task::none()
            }
            Message::UseAsSource(path) => {
                self.source_input = path;
                self.active_tab = Tab::Transfer;
                Task::none()
            }
            Message::UseAsDestination(path) => {
                self.destination_input = path;
                self.active_tab = Tab::Transfer;
                Task::none()
            }

            // Monitor & Log tab
            Message::SetLogFilter(f) => {
                self.log_filter = f;
                Task::none()
            }
            Message::CopyLogsToClipboard => {
                let text_dump: String = self
                    .logs
                    .iter()
                    .map(|l| {
                        let tag = if l.dry_run { "[DRY-RUN] " } else { "" };
                        format!("[{}] [{}] {tag}{}", l.timestamp, l.level.to_uppercase(), l.message)
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                iced::clipboard::write(text_dump)
            }
            Message::ClearLogs => {
                self.logs.clear();
                Task::none()
            }

            // Scheduler tab
            Message::SchedulerTick(now) => self.handle_scheduler_tick(now),
            Message::ToggleSchedule(id) => {
                let now = Utc::now();
                if let Some(job) = self.schedules.iter_mut().find(|j| j.id == id) {
                    if job.enabled {
                        job.enabled = false;
                    } else if let Err(err) = job.try_advance_next_run(now) {
                        self.scheduler_status = Some(err);
                        return Task::none();
                    } else {
                        job.enabled = true;
                        self.scheduler_status = None;
                    }
                }
                self.save_schedules_task()
            }
            Message::RunScheduleNow(id) => {
                if let Some(job) = self.schedules.iter().find(|j| j.id == id).cloned() {
                    let req = TransferRequest {
                        source: job.source,
                        destination: job.destination,
                        mode: job.mode,
                        dry_run: false,
                    };
                    if let Err(err) = req.validate() {
                        self.scheduler_status = Some(err.to_string());
                        return Task::none();
                    }
                    if req.mode.is_destructive() {
                        self.confirm_modal = Some(ConfirmModal {
                            bare_remote_warning: is_bare_remote_root(&req.destination),
                            action: ConfirmAction::StartTransfer {
                                request: req.clone(),
                                schedule_id: Some(id),
                            },
                            request: req,
                        });
                        return Task::none();
                    }
                    return self.start_transfer(req, Some(id));
                }
                Task::none()
            }
            Message::DeleteSchedule(id) => {
                self.schedules.retain(|j| j.id != id);
                self.save_schedules_task()
            }
            Message::OpenNewScheduleForm => {
                self.schedule_form = Some(ScheduleForm {
                    source: self.source_input.clone(),
                    destination: self.destination_input.clone(),
                    mode: self.mode,
                    ..ScheduleForm::default()
                });
                Task::none()
            }
            Message::OpenEditScheduleForm(id) => {
                if let Some(job) = self.schedules.iter().find(|j| j.id == id) {
                    let (is_daily, interval_minutes, daily_hour, daily_minute) = match job.schedule {
                        ScheduleKind::Interval { minutes } => {
                            (false, minutes.to_string(), "22".to_string(), "00".to_string())
                        }
                        ScheduleKind::Daily { hour, minute } => {
                            (true, "60".to_string(), format!("{hour:02}"), format!("{minute:02}"))
                        }
                    };
                    self.schedule_form = Some(ScheduleForm {
                        editing_id: Some(id),
                        name: job.name.clone(),
                        source: job.source.clone(),
                        destination: job.destination.clone(),
                        mode: job.mode,
                        is_daily,
                        interval_minutes,
                        daily_hour,
                        daily_minute,
                        error: None,
                    });
                }
                Task::none()
            }
            Message::CloseScheduleForm => {
                self.schedule_form = None;
                Task::none()
            }
            Message::ScheduleFormName(v) => {
                if let Some(f) = &mut self.schedule_form {
                    f.name = v;
                }
                Task::none()
            }
            Message::ScheduleFormSource(v) => {
                if let Some(f) = &mut self.schedule_form {
                    f.source = v;
                }
                Task::none()
            }
            Message::ScheduleFormDestination(v) => {
                if let Some(f) = &mut self.schedule_form {
                    f.destination = v;
                }
                Task::none()
            }
            Message::ScheduleFormMode(m) => {
                if let Some(f) = &mut self.schedule_form {
                    f.mode = m;
                }
                Task::none()
            }
            Message::ScheduleFormKind(daily) => {
                if let Some(f) = &mut self.schedule_form {
                    f.is_daily = daily;
                }
                Task::none()
            }
            Message::ScheduleFormInterval(v) => {
                if let Some(f) = &mut self.schedule_form {
                    f.interval_minutes = v;
                }
                Task::none()
            }
            Message::ScheduleFormHour(v) => {
                if let Some(f) = &mut self.schedule_form {
                    f.daily_hour = v;
                }
                Task::none()
            }
            Message::ScheduleFormMinute(v) => {
                if let Some(f) = &mut self.schedule_form {
                    f.daily_minute = v;
                }
                Task::none()
            }
            Message::SaveScheduleForm => self.apply_schedule_form(),
            Message::SchedulesSaved(seq, res) => {
                self.schedule_saved_seq = self.schedule_saved_seq.max(seq);
                if let Err(err) = res {
                    self.scheduler_status = Some(err);
                }
                if self.pending_exit
                    && self.active_transfer.is_none()
                    && self.schedule_saved_seq >= self.schedule_save_seq
                {
                    return iced::exit();
                }
                Task::none()
            }
        }
    }

    pub fn view(&self, _window: window::Id) -> Element<'_, Message> {
        let top_bar = self.view_top_bar();
        let body: Element<'_, Message> = if let Some(modal) = &self.confirm_modal {
            transfer_view::view_confirm_modal(modal)
        } else {
            match self.active_tab {
                Tab::Transfer => transfer_view::view(self),
                Tab::Browser => browser_view::view(self),
                Tab::Monitor => monitor_view::view(self),
                Tab::Scheduler => scheduler_view::view(self),
            }
        };

        container(
            column![top_bar, rule::Rule::horizontal(1), body]
                .spacing(12)
                .padding(16),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    fn view_top_bar(&self) -> Element<'_, Message> {
        let tab_btn = |label: &'static str, tab: Tab| {
            let is_active = self.active_tab == tab;
            let btn = button(text(label).size(14)).on_press(Message::SelectTab(tab)).padding([6, 12]);
            if is_active {
                btn.style(button::primary)
            } else {
                btn.style(button::secondary)
            }
        };

        let tabs = row![
            tab_btn("Transfer", Tab::Transfer),
            tab_btn("Browser", Tab::Browser),
            tab_btn("Monitor & Log", Tab::Monitor),
            tab_btn("Jadwal", Tab::Scheduler),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let status_pill: Element<'_, Message> = if let Some(active) = &self.active_transfer {
            let tag = if active.dry_run { " [DRY-RUN]" } else { "" };
            let pct = if active.stats.total_bytes > 0 {
                (active.stats.bytes as f64 / active.stats.total_bytes as f64 * 100.0).min(100.0)
            } else {
                0.0
            };
            let label = format!(
                "AKTIF{tag} | PID {} | {}/s | {:.0}% | ETA {}",
                active.pid,
                format_bytes(active.stats.speed as u64),
                pct,
                format_eta(active.stats.eta)
            );
            row![
                container(text(label).size(13).color(Color::from_rgb(0.88, 0.95, 1.0)))
                    .padding([6, 10])
                    .style(|_| container::Style {
                        background: Some(Background::Color(Color::from_rgb(0.08, 0.28, 0.48))),
                        border: Border {
                            radius: 6.0.into(),
                            width: 1.0,
                            color: Color::from_rgb(0.22, 0.56, 0.88),
                        },
                        ..Default::default()
                    }),
                button(text("Stop").size(13))
                    .on_press(Message::StopActiveTransfer)
                    .style(button::danger)
                    .padding([6, 12]),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        } else {
            let idle_text = self
                .last_status_banner
                .as_deref()
                .unwrap_or("IDLE — Tidak ada transaksi berjalan");
            container(text(idle_text).size(13).color(Color::from_rgb(0.75, 0.92, 0.78)))
                .padding([6, 10])
                .style(|_| container::Style {
                    background: Some(Background::Color(Color::from_rgb(0.10, 0.22, 0.14))),
                    border: Border {
                        radius: 6.0.into(),
                        width: 1.0,
                        color: Color::from_rgb(0.22, 0.52, 0.30),
                    },
                    ..Default::default()
                })
                .into()
        };

        row![
            tabs,
            iced::widget::horizontal_space(),
            status_pill
        ]
        .align_y(Alignment::Center)
        .width(Length::Fill)
        .into()
    }

    fn start_transfer(&mut self, request: TransferRequest, schedule_id: Option<Uuid>) -> Task<Message> {
        if self.active_transfer.is_some() {
            let msg = "Sudah ada transaksi rclone aktif. Tunggu selesai atau klik Stop terlebih dahulu.";
            self.transfer_error = Some(msg.to_string());
            self.push_log("warn", msg, request.dry_run);
            return Task::none();
        }
        if let Err(err) = request.validate() {
            self.transfer_error = Some(err.to_string());
            return Task::none();
        }

        self.transfer_error = None;
        let preview = request.preview_string();
        let dry_run = request.dry_run;
        let (cancel_tx, cancel_rx) = watch::channel(false);

        let schedule_revision = schedule_id.and_then(|sid| {
            self.schedules
                .iter()
                .find(|j| j.id == sid)
                .map(|j| j.revision)
        });

        self.active_transfer = Some(ActiveTransfer {
            pid: 0,
            command_preview: preview.clone(),
            dry_run,
            stats: RcloneStats::default(),
            schedule_id,
            schedule_revision,
            cancel_tx,
        });
        self.push_log("info", format!("Memulai: {preview}"), dry_run);

        Task::run(
            iced::stream::channel(256, move |sender| {
                runner::run_transfer(request, cancel_rx, sender)
            }),
            Message::RunnerEvent,
        )
    }

    fn handle_runner_event(&mut self, event: RunnerEvent) -> Task<Message> {
        let dry_run = self.active_transfer.as_ref().is_some_and(|a| a.dry_run);
        match event {
            RunnerEvent::Started {
                pid,
                command_preview,
                dry_run,
            } => {
                if let Some(active) = &mut self.active_transfer {
                    active.pid = pid;
                    active.command_preview = command_preview;
                    active.dry_run = dry_run;
                }
                self.push_log("info", format!("Proses rclone berjalan (PID {pid})"), dry_run);
                Task::none()
            }
            RunnerEvent::Line(parsed) => {
                match parsed {
                    ParsedLine::Stats(stats) => {
                        if let Some(active) = &mut self.active_transfer {
                            active.stats = stats;
                        }
                    }
                    ParsedLine::Log {
                        level,
                        msg,
                        object,
                        ..
                    } => {
                        let full = match object {
                            Some(obj) if !obj.is_empty() => format!("{obj}: {msg}"),
                            _ => msg,
                        };
                        self.push_log(&level, full, dry_run);
                    }
                    ParsedLine::Raw(raw) if !raw.is_empty() => {
                        self.push_log("info", raw, dry_run);
                    }
                    ParsedLine::Raw(_) => {}
                }
                Task::none()
            }
            RunnerEvent::Finished {
                exit_code,
                cancelled,
            } => {
                let finished = self.active_transfer.take();
                let summary = if cancelled {
                    "Dihentikan oleh pengguna".to_string()
                } else if exit_code == Some(0) {
                    if dry_run {
                        "Simulasi (Dry-Run) selesai — Sukses".to_string()
                    } else {
                        "Transfer selesai — Sukses (Exit 0)".to_string()
                    }
                } else {
                    format!("Gagal (Exit Code {})", exit_code.unwrap_or(-1))
                };
                self.last_status_banner = Some(format!("IDLE — {summary}"));
                let level = if !cancelled && exit_code != Some(0) {
                    "error"
                } else {
                    "info"
                };
                self.push_log(level, &summary, dry_run);

                let mut follow_up = Task::none();
                if let Some(sched_id) = finished.as_ref().and_then(|f| f.schedule_id) {
                    let expected_rev = finished.as_ref().and_then(|f| f.schedule_revision);
                    let now = Utc::now();
                    if let Some(job) = self.schedules.iter_mut().find(|j| j.id == sched_id) {
                        job.last_run = Some(now);
                        job.last_status = Some(summary);
                        if expected_rev == Some(job.revision) {
                            job.advance_next_run(now);
                        }
                    }
                    follow_up = self.save_schedules_task();
                }
                if self.pending_exit && self.schedule_saved_seq >= self.schedule_save_seq {
                    return Task::batch([follow_up, iced::exit()]);
                }
                follow_up
            }
            RunnerEvent::FailedToStart(err) => {
                let failed = self.active_transfer.take();
                self.transfer_error = Some(err.clone());
                self.last_status_banner = Some(format!("IDLE — Gagal memulai: {err}"));
                self.push_log("error", &err, dry_run);

                let mut follow_up = Task::none();
                if let Some(sched_id) = failed.as_ref().and_then(|f| f.schedule_id) {
                    let expected_rev = failed.as_ref().and_then(|f| f.schedule_revision);
                    let now = Utc::now();
                    if let Some(job) = self.schedules.iter_mut().find(|j| j.id == sched_id) {
                        job.last_run = Some(now);
                        job.last_status = Some(format!("Gagal memulai: {err}"));
                        if expected_rev == Some(job.revision) {
                            job.advance_next_run(now);
                        }
                    }
                    follow_up = self.save_schedules_task();
                }
                if self.pending_exit && self.schedule_saved_seq >= self.schedule_save_seq {
                    return Task::batch([follow_up, iced::exit()]);
                }
                follow_up
            }
        }
    }

    fn handle_scheduler_tick(&mut self, now: DateTime<Utc>) -> Task<Message> {
        // First, skip any expired Daily occurrences (e.g. after sleep/wake or busy slot)
        // so stale daily backups never fire hours later.
        let mut skipped_names = Vec::new();
        for job in &mut self.schedules {
            if job.is_due(now)
                && matches!(job.schedule, ScheduleKind::Daily { .. })
                && job
                    .next_run
                    .is_some_and(|target| now.signed_duration_since(target).num_seconds() > DAILY_GRACE_PERIOD_SECS)
            {
                job.advance_next_run(now);
                job.last_status = Some("Dilewati (waktu jadwal harian sudah lewat)".to_string());
                skipped_names.push(job.name.clone());
            }
        }
        if !skipped_names.is_empty() {
            for name in skipped_names {
                self.push_log(
                    "warn",
                    format!("[Scheduler] '{name}' dilewati karena melewati masa tenggang jadwal harian."),
                    false,
                );
            }
            return self.save_schedules_task();
        }

        let mut due_idx: Option<usize> = None;
        for (idx, job) in self.schedules.iter().enumerate() {
            if job.is_due(now) {
                due_idx = Some(idx);
                break;
            }
        }

        let Some(idx) = due_idx else {
            return Task::none();
        };

        if self.active_transfer.is_some() {
            let name = self.schedules[idx].name.clone();
            self.push_log(
                "warn",
                format!("[Scheduler] '{name}' dilewati karena ada transfer aktif."),
                false,
            );
            return Task::none();
        }

        let job = &mut self.schedules[idx];
        // Advance daily schedules immediately so missed windows don't double-fire.
        if matches!(job.schedule, ScheduleKind::Daily { .. }) {
            job.advance_next_run(now);
        }
        let job_name = job.name.clone();
        let req = TransferRequest {
            source: job.source.clone(),
            destination: job.destination.clone(),
            mode: job.mode,
            dry_run: false,
        };
        let id = job.id;
        self.push_log("info", format!("[Scheduler] Menjalankan jadwal '{job_name}'"), false);
        self.start_transfer(req, Some(id))
    }

    fn apply_schedule_form(&mut self) -> Task<Message> {
        let Some(mut form) = self.schedule_form.take() else {
            return Task::none();
        };
        if form.name.trim().is_empty()
            || form.source.trim().is_empty()
            || form.destination.trim().is_empty()
        {
            form.error = Some("Nama, Sumber, dan Tujuan wajib diisi.".to_string());
            self.schedule_form = Some(form);
            return Task::none();
        }

        let schedule_kind = if form.is_daily {
            let Ok(h) = form.daily_hour.trim().parse::<u8>() else {
                form.error = Some("Jam harus angka 0–23.".to_string());
                self.schedule_form = Some(form);
                return Task::none();
            };
            let Ok(m) = form.daily_minute.trim().parse::<u8>() else {
                form.error = Some("Menit harus angka 0–59.".to_string());
                self.schedule_form = Some(form);
                return Task::none();
            };
            if h > 23 || m > 59 {
                form.error = Some("Jam (0–23) atau menit (0–59) tidak valid.".to_string());
                self.schedule_form = Some(form);
                return Task::none();
            }
            ScheduleKind::Daily { hour: h, minute: m }
        } else {
            let Ok(mins) = form.interval_minutes.trim().parse::<u64>() else {
                form.error = Some("Interval menit harus angka positif.".to_string());
                self.schedule_form = Some(form);
                return Task::none();
            };
            if mins == 0 {
                form.error = Some("Interval minimal 1 menit.".to_string());
                self.schedule_form = Some(form);
                return Task::none();
            }
            ScheduleKind::Interval { minutes: mins }
        };

        let now = Utc::now();
        if let Err(err) = try_compute_next_run(schedule_kind, now) {
            form.error = Some(err);
            self.schedule_form = Some(form);
            return Task::none();
        }

        if let Some(load_err) = &self.schedule_load_error {
            form.error = Some(format!(
                "Tidak dapat menyimpan sebelum masalah file jadwal diperbaiki: {load_err}"
            ));
            self.schedule_form = Some(form);
            return Task::none();
        }

        let candidate_job = if let Some(edit_id) = form.editing_id {
            let Some(mut updated) = self.schedules.iter().find(|j| j.id == edit_id).cloned() else {
                self.scheduler_status = None;
                return Task::none();
            };
            updated.name = form.name.trim().to_string();
            updated.source = form.source.clone();
            updated.destination = form.destination.clone();
            updated.mode = form.mode;
            updated.schedule = schedule_kind;
            updated.bump_revision();
            updated.advance_next_run(now);
            (updated, true)
        } else {
            match ScheduledJob::try_new(
                form.name.trim().to_string(),
                form.source.clone(),
                form.destination.clone(),
                form.mode,
                schedule_kind,
                now,
            ) {
                Ok(job) => (job, false),
                Err(err) => {
                    form.error = Some(err);
                    self.schedule_form = Some(form);
                    return Task::none();
                }
            }
        };

        let (job, is_edit) = candidate_job;
        if job.mode.is_destructive() {
            let req = TransferRequest {
                source: job.source.clone(),
                destination: job.destination.clone(),
                mode: job.mode,
                dry_run: false,
            };
            self.schedule_form = Some(form);
            self.confirm_modal = Some(ConfirmModal {
                bare_remote_warning: is_bare_remote_root(&req.destination),
                action: ConfirmAction::SaveSchedule { job, is_edit },
                request: req,
            });
            return Task::none();
        }

        if is_edit {
            if let Some(existing) = self.schedules.iter_mut().find(|j| j.id == job.id) {
                *existing = job;
            }
        } else {
            self.schedules.push(job);
        }
        self.scheduler_status = None;
        self.save_schedules_task()
    }

    fn save_schedules_task(&mut self) -> Task<Message> {
        if self.schedule_load_error.is_some() {
            return Task::none();
        }
        self.schedule_save_seq += 1;
        let seq = self.schedule_save_seq;
        let jobs = self.schedules.clone();
        Task::perform(save_schedules(seq, jobs), move |res| {
            Message::SchedulesSaved(seq, res)
        })
    }

    fn fetch_browser_task(&self, path: String, request_id: u64) -> Task<Message> {
        Task::perform(
            async move {
                let res = browser::list_path(path.clone())
                    .await
                    .map_err(|e| e.to_string());
                (path, res)
            },
            move |(path, result)| Message::BrowserLoaded {
                request_id,
                path,
                result,
            },
        )
    }

    fn cancel_active_if_any(&self) {
        if let Some(active) = &self.active_transfer {
            let _ = active.cancel_tx.send(true);
        }
    }

    pub fn push_log(&mut self, level: &str, message: impl Into<String>, dry_run: bool) {
        if self.logs.len() >= MAX_LOG_ENTRIES {
            self.logs.pop_front();
        }
        self.logs.push_back(LogEntry {
            timestamp: now_hms(),
            level: level.to_string(),
            message: message.into(),
            dry_run,
        });
    }
}

fn default_window_settings() -> window::Settings {
    window::Settings {
        size: iced::Size::new(1080.0, 720.0),
        min_size: Some(iced::Size::new(820.0, 560.0)),
        exit_on_close_request: false,
        ..Default::default()
    }
}

async fn pick_folder_async() -> Option<String> {
    rfd::AsyncFileDialog::new()
        .set_title("Pilih Folder")
        .pick_folder()
        .await
        .map(|handle| handle.path().to_string_lossy().into_owned())
}

fn now_hms() -> String {
    Local::now().format("%H:%M:%S").to_string()
}

/// Formats byte counts cleanly for UI display.
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut val = bytes as f64;
    let mut idx = 0;
    while val >= 1024.0 && idx < UNITS.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{bytes} B")
    } else {
        format!("{val:.1} {}", UNITS[idx])
    }
}

/// Formats optional ETA seconds into `Xm Ys`.
pub fn format_eta(eta: Option<f64>) -> String {
    match eta {
        Some(secs) if secs >= 0.0 => {
            let total = secs as u64;
            let h = total / 3600;
            let m = (total % 3600) / 60;
            let s = total % 60;
            if h > 0 {
                format!("{h}j {m}m")
            } else if m > 0 {
                format!("{m}m {s}d")
            } else {
                format!("{s}d")
            }
        }
        _ => "-".to_string(),
    }
}

//! Main application state, Elm update loop, Top Bar, and daemon/tray lifecycle.

use crate::history::{self, load_history_sync, save_history, LogEntry, RunSummary};
use crate::rclone::browser::{self, LsEntry};
use crate::rclone::command::{is_destructive_bare_root, TransferMode, TransferRequest};
use crate::rclone::log_parser::{ParsedLine, RcloneStats};
use crate::rclone::mount::{self, load_mount_config_sync, save_mount_config, MountConfig, MountEvent};
use crate::rclone::runner::{self, RunnerEvent};
use crate::scheduler::model::{
    load_schedules_sync, save_schedules, try_compute_next_run, ScheduleKind, ScheduledJob,
};
use crate::tray::{self, TrayAction, TrayHandle};
use crate::ui::{browser_view, monitor_view, mount_view, scheduler_view, theme, transfer_view};
use chrono::{DateTime, Local, Utc};
use iced::widget::{button, column, container, row, rule, text};
use iced::{window, Alignment, Background, Border, Color, Element, Length, Subscription, Task, Theme};
use std::collections::{HashMap, VecDeque};
use std::time::Duration;
use tokio::sync::watch;
use uuid::Uuid;

pub const MAX_LOG_ENTRIES: usize = 5_000;
const MAX_SUMMARY_HIGHLIGHTS: usize = 5;

/// Primary navigation tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Transfer,
    Mount,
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
    pub recent_highlights: VecDeque<String>,
    pub cancel_tx: watch::Sender<bool>,
}

/// State of the currently running `rclone mount` process.
#[derive(Debug, Clone)]
pub struct ActiveMount {
    pub pid: u32,
    pub remote_path: String,
    pub mount_point: String,
    pub cancel_tx: watch::Sender<bool>,
}

/// Target field for the inline Remote Folder Picker modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemotePickerTarget {
    TransferSource,
    TransferDest,
    MountRemote,
    ScheduleSource(u64),
    ScheduleDest(u64),
}

/// Inline modal state for picking a Cloud Remote folder (reusing `App.remotes` and `App.browser_cache`).
#[derive(Debug, Clone)]
pub struct RemotePickerModal {
    pub target: RemotePickerTarget,
    pub selected_remote: Option<String>,
    pub current_path: String,
    pub new_subfolder_name: String,
    pub loading: bool,
    pub error: Option<String>,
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
    pub track_renames: bool,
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
            mode: TransferMode::Sync,
            track_renames: false,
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
    pub track_renames: bool,
    pub show_raw_command: bool,
    pub transfer_error: Option<String>,
    pub confirm_modal: Option<ConfirmModal>,
    pub remote_picker: Option<RemotePickerModal>,
    pub remote_picker_request_id: u64,

    // Active job & logs
    pub active_transfer: Option<ActiveTransfer>,
    pub last_run_summary: Option<RunSummary>,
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
    pub show_hidden_files: bool,

    // Scheduler tab state
    pub schedules: Vec<ScheduledJob>,
    pub schedule_form: Option<ScheduleForm>,
    pub schedule_form_seq: u64,
    pub scheduler_status: Option<String>,
    pub schedule_load_error: Option<String>,
    pub schedule_save_seq: u64,
    pub schedule_saved_seq: u64,
    pub history_save_seq: u64,
    pub history_saved_seq: u64,

    // Mount tab state
    pub mount_config: MountConfig,
    pub mount_save_seq: u64,
    pub mount_saved_seq: u64,
    pub active_mount: Option<ActiveMount>,
    pub mount_error: Option<String>,
    pub show_mount_command: bool,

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
    SwapPaths,
    ToggleTrackRenames(bool),
    PickSourceFolder,
    PickDestinationFolder,
    SourceFolderPicked(Option<String>),
    DestinationFolderPicked(Option<String>),
    RequestDryRun,
    RequestRun,
    ToggleRawCommand,
    DismissRunSummary,
    ConfirmModalProceed,
    ConfirmModalCancel,
    OpenRemotePicker(RemotePickerTarget),
    RemotePickerSelectRemote(String),
    RemotePickerNavigate(String),
    RemotePickerUp,
    RemotePickerRefresh,
    RemotePickerNewFolderChanged(String),
    RemotePickerLoaded {
        request_id: u64,
        path: String,
        result: Result<Vec<LsEntry>, String>,
    },
    RemotePickerConfirm,
    RemotePickerCancel,
    StopActiveTransfer,
    RunnerEvent(RunnerEvent),

    // Browser tab
    RefreshRemotes,
    RemotesLoaded(u64, Result<Vec<String>, String>),
    BrowserPathChanged(String),
    NavigateTo(String),
    NavigateUp,
    RefreshBrowser,
    ToggleShowHiddenFiles,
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
    PickScheduleSourceLocal,
    PickScheduleDestLocal,
    ScheduleSourcePicked(u64, Option<String>),
    ScheduleDestPicked(u64, Option<String>),
    ScheduleFormName(String),
    ScheduleFormSource(String),
    ScheduleFormDestination(String),
    ScheduleFormTrackRenames(bool),
    ScheduleFormKind(bool),
    ScheduleFormInterval(String),
    ScheduleFormHour(String),
    ScheduleFormMinute(String),
    SaveScheduleForm,
    SchedulesSaved(u64, Result<(), String>),
    HistorySaved(u64, Result<(), String>),

    // Mount tab
    MountRemoteChanged(String),
    MountPointChanged(String),
    PickMountPointFolder,
    MountPointPicked(Option<String>),
    ToggleAutoMount(bool),
    ToggleMountCommand,
    StartMount,
    StopMount,
    OpenMountedFolder,
    MountEvent(MountEvent),
    MountConfigSaved(u64, Result<(), String>),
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
        let (mut logs, last_run_summary) = load_history_sync();
        if let Some(warn) = tray_warn {
            logs.push_back(LogEntry {
                timestamp: now_hms(),
                level: "warn".to_string(),
                message: format!("System tray inactive: {warn}"),
                dry_run: false,
            });
        }

        let (schedules, schedule_load_error, scheduler_status) = match load_schedules_sync() {
            Ok(list) => (list, None, None),
            Err(err) => (Vec::new(), Some(err.clone()), Some(err)),
        };

        let mount_config = load_mount_config_sync();
        let should_auto_mount = mount_config.auto_mount;

        let app = Self {
            main_window: None,
            active_tab: Tab::Transfer,
            _tray: tray_handle,
            tray_ids,
            source_input: String::new(),
            destination_input: String::new(),
            mode: TransferMode::Sync,
            track_renames: false,
            show_raw_command: false,
            transfer_error: None,
            confirm_modal: None,
            remote_picker: None,
            remote_picker_request_id: 0,
            active_transfer: None,
            last_run_summary,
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
            show_hidden_files: false,
            schedules,
            schedule_form: None,
            schedule_form_seq: 0,
            scheduler_status,
            schedule_load_error,
            schedule_save_seq: 0,
            schedule_saved_seq: 0,
            history_save_seq: 0,
            history_saved_seq: 0,
            mount_config,
            mount_save_seq: 0,
            mount_saved_seq: 0,
            active_mount: None,
            mount_error: None,
            show_mount_command: false,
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
        let mut startup_tasks = vec![
            open_task.map(move |_| Message::WindowOpened(id)),
            load_remotes_task,
            load_home_task,
        ];
        if should_auto_mount {
            startup_tasks.push(app.start_mount());
        }

        (app, Task::batch(startup_tasks))
    }

    pub fn title(&self, _window: window::Id) -> String {
        if let Some(active) = &self.active_transfer {
            let tag = if active.dry_run { " [DRY-RUN]" } else { "" };
            format!("Rclone UI RUST — ACTIVE{tag} (PID {})", active.pid)
        } else {
            "Rclone UI RUST".to_string()
        }
    }

    pub fn theme(&self, _window: window::Id) -> Theme {
        theme::app_theme()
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
                let has_mount = self.active_mount.is_some();
                let has_pending_save = self.has_pending_saves();
                if self._tray.is_some() && (has_enabled_schedules || has_active || has_mount) {
                    self.main_window = None;
                    window::close(id)
                } else if has_active || has_mount || has_pending_save {
                    self.pending_exit = true;
                    if has_active {
                        self.cancel_active_if_any();
                    }
                    if has_mount {
                        self.cancel_mount_if_any();
                    }
                    if has_active || has_mount {
                        self.last_status_banner = Some(
                            "STOPPING — Waiting for rclone to stop before exiting...".to_string(),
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
                let has_mount = self.active_mount.is_some();
                let has_pending_save = self.has_pending_saves();
                if has_active || has_mount || has_pending_save {
                    self.pending_exit = true;
                    if has_active {
                        self.cancel_active_if_any();
                    }
                    if has_mount {
                        self.cancel_mount_if_any();
                    }
                    if has_active || has_mount {
                        self.last_status_banner = Some(
                            "STOPPING — Waiting for rclone to stop before exiting...".to_string(),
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
            Message::SwapPaths => {
                std::mem::swap(&mut self.source_input, &mut self.destination_input);
                self.transfer_error = None;
                Task::none()
            }
            Message::ToggleTrackRenames(enabled) => {
                self.track_renames = enabled;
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
                    track_renames: self.track_renames,
                };
                self.start_transfer(req, None)
            }
            Message::RequestRun => {
                if self.active_transfer.is_some() {
                    let msg = "A transfer is already running. Wait for it to finish or click Stop first.";
                    self.transfer_error = Some(msg.to_string());
                    self.push_log("warn", msg, false);
                    return Task::none();
                }
                let req = TransferRequest {
                    source: self.source_input.clone(),
                    destination: self.destination_input.clone(),
                    mode: self.mode,
                    dry_run: false,
                    track_renames: self.track_renames,
                };
                if let Err(err) = req.validate() {
                    self.transfer_error = Some(err.to_string());
                    return Task::none();
                }
                if req.mode.is_destructive() {
                    self.confirm_modal = Some(ConfirmModal {
                        bare_remote_warning: is_destructive_bare_root(
                            req.mode,
                            &req.source,
                            &req.destination,
                        ),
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
            Message::ToggleRawCommand => {
                self.show_raw_command = !self.show_raw_command;
                Task::none()
            }
            Message::DismissRunSummary => {
                self.last_run_summary = None;
                self.save_history_task()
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
            Message::OpenRemotePicker(target) => {
                if self.confirm_modal.is_some() {
                    return Task::none();
                }
                self.open_remote_picker(target)
            }
            Message::RemotePickerSelectRemote(remote) => {
                let path = format!("{remote}:");
                self.load_remote_picker_path(Some(remote), path, false)
            }
            Message::RemotePickerNavigate(path) => {
                let selected = self
                    .remote_picker
                    .as_ref()
                    .and_then(|p| p.selected_remote.clone());
                self.load_remote_picker_path(selected, path, false)
            }
            Message::RemotePickerUp => {
                let next = self
                    .remote_picker
                    .as_ref()
                    .and_then(|p| browser::parent_path(&p.current_path))
                    .map(|parent| {
                        let sel = self
                            .remote_picker
                            .as_ref()
                            .and_then(|p| p.selected_remote.clone());
                        (sel, parent)
                    });
                if let Some((sel, parent)) = next {
                    self.load_remote_picker_path(sel, parent, false)
                } else {
                    Task::none()
                }
            }
            Message::RemotePickerRefresh => {
                let current = self
                    .remote_picker
                    .as_ref()
                    .map(|p| (p.selected_remote.clone(), p.current_path.clone()));
                if let Some((sel, path)) = current {
                    if !path.is_empty() {
                        return self.load_remote_picker_path(sel, path, true);
                    }
                }
                Task::none()
            }
            Message::RemotePickerNewFolderChanged(name) => {
                if let Some(picker) = &mut self.remote_picker {
                    picker.new_subfolder_name = name;
                }
                Task::none()
            }
            Message::RemotePickerLoaded {
                request_id,
                path,
                result,
            } => {
                if request_id != self.remote_picker_request_id {
                    return Task::none();
                }
                let Some(picker) = &mut self.remote_picker else {
                    return Task::none();
                };
                picker.loading = false;
                match result {
                    Ok(entries) => {
                        picker.current_path = path.clone();
                        picker.error = None;
                        self.browser_cache.insert(path, entries);
                    }
                    Err(err) => {
                        picker.error = Some(err);
                    }
                }
                Task::none()
            }
            Message::RemotePickerConfirm => {
                let Some(picker) = self.remote_picker.take() else {
                    return Task::none();
                };
                if picker.selected_remote.is_none() || picker.current_path.is_empty() {
                    return Task::none();
                }
                let final_path = browser::join_remote_picker_path(
                    &picker.current_path,
                    &picker.new_subfolder_name,
                );
                match picker.target {
                    RemotePickerTarget::TransferSource => {
                        self.source_input = final_path;
                        self.transfer_error = None;
                    }
                    RemotePickerTarget::TransferDest => {
                        self.destination_input = final_path;
                        self.transfer_error = None;
                    }
                    RemotePickerTarget::MountRemote => {
                        self.mount_config.remote_path = final_path;
                        self.mount_error = None;
                        return self.save_mount_config_task();
                    }
                    RemotePickerTarget::ScheduleSource(seq) => {
                        if seq == self.schedule_form_seq {
                            if let Some(form) = &mut self.schedule_form {
                                form.source = final_path;
                                form.error = None;
                            }
                        }
                    }
                    RemotePickerTarget::ScheduleDest(seq) => {
                        if seq == self.schedule_form_seq {
                            if let Some(form) = &mut self.schedule_form {
                                form.destination = final_path;
                                form.error = None;
                            }
                        }
                    }
                }
                Task::none()
            }
            Message::RemotePickerCancel => {
                self.remote_picker = None;
                Task::none()
            }
            Message::StopActiveTransfer => {
                let dry_run = self.active_transfer.as_ref().is_some_and(|a| a.dry_run);
                self.cancel_active_if_any();
                self.push_log(
                    "warn",
                    "Sending stop signal (SIGTERM) to rclone...",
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
                    Ok(list) => {
                        self.remotes = list;
                        if let Some(picker) = &self.remote_picker {
                            if picker.selected_remote.is_none() {
                                if let Some(first) = self.remotes.first().cloned() {
                                    let path = format!("{first}:");
                                    return self.load_remote_picker_path(Some(first), path, false);
                                }
                            }
                        }
                    }
                    Err(err) => {
                        self.push_log("error", format!("Failed to load remotes: {err}"), false);
                        if let Some(picker) = &mut self.remote_picker {
                            if picker.selected_remote.is_none() {
                                picker.loading = false;
                                picker.error = Some(format!("Failed to load remotes: {err}"));
                            }
                        }
                    }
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
            Message::ToggleShowHiddenFiles => {
                self.show_hidden_files = !self.show_hidden_files;
                Task::none()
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
                self.save_history_task()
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
                        track_renames: job.track_renames,
                    };
                    if let Err(err) = req.validate() {
                        self.scheduler_status = Some(err.to_string());
                        return Task::none();
                    }
                    if req.mode.is_destructive() {
                        self.confirm_modal = Some(ConfirmModal {
                            bare_remote_warning: is_destructive_bare_root(
                                req.mode,
                                &req.source,
                                &req.destination,
                            ),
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
                self.schedule_form_seq += 1;
                self.schedule_form = Some(ScheduleForm {
                    source: self.source_input.clone(),
                    destination: self.destination_input.clone(),
                    mode: self.mode,
                    track_renames: self.track_renames,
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
                    self.schedule_form_seq += 1;
                    self.schedule_form = Some(ScheduleForm {
                        editing_id: Some(id),
                        name: job.name.clone(),
                        source: job.source.clone(),
                        destination: job.destination.clone(),
                        mode: job.mode,
                        track_renames: job.track_renames,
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
                self.schedule_form_seq += 1;
                self.schedule_form = None;
                Task::none()
            }
            Message::PickScheduleSourceLocal => {
                let seq = self.schedule_form_seq;
                Task::perform(pick_folder_async(), move |p| {
                    Message::ScheduleSourcePicked(seq, p)
                })
            }
            Message::PickScheduleDestLocal => {
                let seq = self.schedule_form_seq;
                Task::perform(pick_folder_async(), move |p| {
                    Message::ScheduleDestPicked(seq, p)
                })
            }
            Message::ScheduleSourcePicked(seq, path) => {
                if seq == self.schedule_form_seq {
                    if let (Some(p), Some(form)) = (path, &mut self.schedule_form) {
                        form.source = p;
                        form.error = None;
                    }
                }
                Task::none()
            }
            Message::ScheduleDestPicked(seq, path) => {
                if seq == self.schedule_form_seq {
                    if let (Some(p), Some(form)) = (path, &mut self.schedule_form) {
                        form.destination = p;
                        form.error = None;
                    }
                }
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
            Message::ScheduleFormTrackRenames(enabled) => {
                if let Some(f) = &mut self.schedule_form {
                    f.track_renames = enabled;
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
                if self.ready_to_exit() {
                    return iced::exit();
                }
                Task::none()
            }
            Message::HistorySaved(seq, res) => {
                self.history_saved_seq = self.history_saved_seq.max(seq);
                if let Err(err) = res {
                    self.push_log("warn", format!("Failed to save history: {err}"), false);
                }
                if self.ready_to_exit() {
                    return iced::exit();
                }
                Task::none()
            }

            // Mount tab
            Message::MountRemoteChanged(r) => {
                self.mount_config.remote_path = r;
                self.mount_error = None;
                self.save_mount_config_task()
            }
            Message::MountPointChanged(p) => {
                self.mount_config.mount_point = p;
                self.mount_error = None;
                self.save_mount_config_task()
            }
            Message::PickMountPointFolder => {
                Task::perform(pick_folder_async(), Message::MountPointPicked)
            }
            Message::MountPointPicked(path) => {
                if let Some(p) = path {
                    self.mount_config.mount_point = p;
                    self.mount_error = None;
                    return self.save_mount_config_task();
                }
                Task::none()
            }
            Message::ToggleAutoMount(enabled) => {
                self.mount_config.auto_mount = enabled;
                self.save_mount_config_task()
            }
            Message::ToggleMountCommand => {
                self.show_mount_command = !self.show_mount_command;
                Task::none()
            }
            Message::StartMount => {
                let save = self.save_mount_config_task();
                let start = self.start_mount();
                Task::batch([save, start])
            }
            Message::StopMount => {
                self.cancel_mount_if_any();
                self.push_log("info", "[Mount] Unmounting cloud drive...", false);
                Task::none()
            }
            Message::OpenMountedFolder => {
                if let Some(active) = &self.active_mount {
                    if let Err(err) = mount::open_in_file_manager(&active.mount_point) {
                        self.mount_error = Some(err);
                    }
                }
                Task::none()
            }
            Message::MountEvent(event) => self.handle_mount_event(event),
            Message::MountConfigSaved(seq, res) => {
                self.mount_saved_seq = self.mount_saved_seq.max(seq);
                if let Err(err) = res {
                    self.mount_error = Some(err);
                }
                if self.ready_to_exit() {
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
        } else if let Some(picker) = &self.remote_picker {
            transfer_view::view_remote_picker_modal(self, picker)
        } else {
            match self.active_tab {
                Tab::Transfer => transfer_view::view(self),
                Tab::Mount => mount_view::view(self),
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
            let btn = button(text(label).size(14))
                .on_press(Message::SelectTab(tab))
                .padding([6, 12]);
            if is_active {
                btn.style(theme::button_primary)
            } else {
                btn.style(theme::button_secondary)
            }
        };

        let tabs = row![
            tab_btn("Sync", Tab::Transfer),
            tab_btn("Mount", Tab::Mount),
            tab_btn("Browse", Tab::Browser),
            tab_btn("Activity & Logs", Tab::Monitor),
            tab_btn("Schedules", Tab::Scheduler),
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
                "ACTIVE{tag} | PID {} | {}/s | {:.0}% | ETA {}",
                active.pid,
                format_bytes(active.stats.speed as u64),
                pct,
                format_eta(active.stats.eta)
            );
            row![
                container(
                    text(label)
                        .size(12)
                        .font(iced::Font::MONOSPACE)
                        .color(Color::from_rgb(0.88, 0.95, 1.0))
                )
                .padding([6, 10])
                .style(|_| container::Style {
                    background: Some(Background::Color(Color::from_rgb(0.08, 0.25, 0.42))),
                    border: Border {
                        radius: 6.0.into(),
                        width: 1.0,
                        color: theme::ACCENT_PRIMARY,
                    },
                    ..Default::default()
                }),
                theme::with_tooltip(
                    button(text("Stop").size(13))
                        .on_press(Message::StopActiveTransfer)
                        .style(theme::button_danger)
                        .padding([6, 12]),
                    "Safely stop the running rclone process (sends SIGTERM first).",
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        } else {
            let default_idle = if self.active_mount.is_some() {
                "MOUNTED — My Drive connected"
            } else {
                "IDLE — Ready"
            };
            let idle_text = self
                .last_status_banner
                .as_deref()
                .unwrap_or(default_idle);
            container(text(idle_text).size(13).color(Color::from_rgb(0.75, 0.92, 0.78)))
                .padding([6, 10])
                .style(|_| container::Style {
                    background: Some(Background::Color(Color::from_rgb(0.10, 0.20, 0.14))),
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
            let msg = "A transfer is already running. Wait for it to finish or click Stop first.";
            self.transfer_error = Some(msg.to_string());
            self.push_log("warn", msg, request.dry_run);
            return Task::none();
        }
        if let Err(err) = request.validate() {
            self.transfer_error = Some(err.to_string());
            return Task::none();
        }

        self.transfer_error = None;
        self.last_run_summary = None;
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
            recent_highlights: VecDeque::with_capacity(MAX_SUMMARY_HIGHLIGHTS),
            cancel_tx,
        });
        self.push_log("info", format!("Starting: {preview}"), dry_run);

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
                self.push_log("info", format!("rclone process running (PID {pid})"), dry_run);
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
                        if matches!(level.as_str(), "error" | "warn" | "warning" | "notice")
                            || full.contains("Copied")
                            || full.contains("Moved")
                            || full.contains("Deleted")
                        {
                            if let Some(active) = &mut self.active_transfer {
                                if active.recent_highlights.len() >= MAX_SUMMARY_HIGHLIGHTS {
                                    active.recent_highlights.pop_front();
                                }
                                active.recent_highlights.push_back(full.clone());
                            }
                        }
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
                let success = !cancelled && exit_code == Some(0);
                let summary = if cancelled {
                    "Stopped by user".to_string()
                } else if success {
                    if dry_run {
                        "Dry-Run completed — No files were modified".to_string()
                    } else {
                        "Transfer completed successfully".to_string()
                    }
                } else {
                    format!("Failed (Exit Code {})", exit_code.unwrap_or(-1))
                };
                self.last_status_banner = Some(format!("IDLE — {summary}"));
                let level = if !cancelled && exit_code != Some(0) {
                    "error"
                } else {
                    "info"
                };
                self.push_log(level, &summary, dry_run);

                let schedule_name = finished
                    .as_ref()
                    .and_then(|f| f.schedule_id)
                    .and_then(|sid| self.schedules.iter().find(|j| j.id == sid))
                    .map(|j| j.name.clone());
                self.last_run_summary = Some(RunSummary {
                    dry_run,
                    success,
                    cancelled,
                    headline: summary.clone(),
                    schedule_name: schedule_name.clone(),
                    highlights: finished
                        .as_ref()
                        .map(|f| f.recent_highlights.iter().cloned().collect())
                        .unwrap_or_default(),
                });

                let mut tasks = vec![self.save_history_task()];
                if let Some(sched_id) = finished.as_ref().and_then(|f| f.schedule_id) {
                    let expected_rev = finished.as_ref().and_then(|f| f.schedule_revision);
                    let now = Utc::now();
                    if let Some(job) = self.schedules.iter_mut().find(|j| j.id == sched_id) {
                        job.last_run = Some(now);
                        job.last_status = Some(summary.clone());
                        if expected_rev == Some(job.revision) {
                            job.advance_next_run(now);
                        }
                    }
                    tasks.push(self.save_schedules_task());
                }

                // Send a native KDE Plasma notification for real transfers, scheduled runs, or when in tray.
                if !dry_run || finished.as_ref().and_then(|f| f.schedule_id).is_some() || self.main_window.is_none() {
                    let title = if let Some(name) = &schedule_name {
                        format!("Schedule '{name}'")
                    } else if dry_run {
                        "Rclone Dry-Run".to_string()
                    } else {
                        "Rclone Transfer".to_string()
                    };
                    history::send_desktop_notification(title, summary);
                }

                if self.ready_to_exit() {
                    tasks.push(iced::exit());
                }
                Task::batch(tasks)
            }
            RunnerEvent::FailedToStart(err) => {
                let failed = self.active_transfer.take();
                self.transfer_error = Some(err.clone());
                self.last_status_banner = Some(format!("IDLE — Failed to start: {err}"));
                self.push_log("error", &err, dry_run);
                let schedule_name = failed
                    .as_ref()
                    .and_then(|f| f.schedule_id)
                    .and_then(|sid| self.schedules.iter().find(|j| j.id == sid))
                    .map(|j| j.name.clone());
                self.last_run_summary = Some(RunSummary {
                    dry_run,
                    success: false,
                    cancelled: false,
                    headline: format!("Failed to start: {err}"),
                    schedule_name: schedule_name.clone(),
                    highlights: Vec::new(),
                });

                let mut tasks = vec![self.save_history_task()];
                if let Some(sched_id) = failed.as_ref().and_then(|f| f.schedule_id) {
                    let expected_rev = failed.as_ref().and_then(|f| f.schedule_revision);
                    let now = Utc::now();
                    if let Some(job) = self.schedules.iter_mut().find(|j| j.id == sched_id) {
                        job.last_run = Some(now);
                        job.last_status = Some(format!("Failed to start: {err}"));
                        if expected_rev == Some(job.revision) {
                            job.advance_next_run(now);
                        }
                    }
                    tasks.push(self.save_schedules_task());
                }

                if schedule_name.is_some() || self.main_window.is_none() {
                    let title = schedule_name
                        .map(|n| format!("Schedule '{n}' Failed"))
                        .unwrap_or_else(|| "Rclone Transfer Failed".to_string());
                    history::send_desktop_notification(title, err);
                }

                if self.ready_to_exit() {
                    tasks.push(iced::exit());
                }
                Task::batch(tasks)
            }
        }
    }

    fn start_mount(&mut self) -> Task<Message> {
        if self.active_mount.is_some() {
            return Task::none();
        }
        let remote_path = self.mount_config.remote_path.clone();
        let mount_point = self.mount_config.mount_point.clone();
        if let Err(err) = mount::validate_and_prepare_mount_point(&remote_path, &mount_point) {
            self.mount_error = Some(err.clone());
            self.push_log("error", format!("[Mount] {err}"), false);
            return Task::none();
        }

        self.mount_error = None;
        let (cancel_tx, cancel_rx) = watch::channel(false);
        self.active_mount = Some(ActiveMount {
            pid: 0,
            remote_path: remote_path.clone(),
            mount_point: mount_point.clone(),
            cancel_tx,
        });
        self.push_log(
            "info",
            format!("[Mount] Connecting '{remote_path}' to '{mount_point}'..."),
            false,
        );

        Task::run(
            iced::stream::channel(128, move |sender| {
                mount::run_mount(remote_path, mount_point, cancel_rx, sender)
            }),
            Message::MountEvent,
        )
    }

    fn handle_mount_event(&mut self, event: MountEvent) -> Task<Message> {
        match event {
            MountEvent::Started {
                pid,
                command_preview,
            } => {
                if let Some(active) = &mut self.active_mount {
                    active.pid = pid;
                }
                self.push_log("info", format!("[Mount] Connected (PID {pid}): {command_preview}"), false);
                Task::none()
            }
            MountEvent::Log(line) => {
                self.push_log("info", format!("[Mount] {line}"), false);
                Task::none()
            }
            MountEvent::Stopped {
                exit_code,
                cancelled,
            } => {
                let stopped = self.active_mount.take();
                let msg = if cancelled {
                    "Cloud drive unmounted.".to_string()
                } else if exit_code == Some(0) {
                    "Mount stopped cleanly.".to_string()
                } else {
                    format!("Mount stopped unexpectedly (Exit Code {}).", exit_code.unwrap_or(-1))
                };
                if !cancelled && exit_code != Some(0) {
                    self.mount_error = Some(msg.clone());
                }
                self.push_log("info", format!("[Mount] {msg}"), false);
                let save_task = self.save_history_task();
                if self.ready_to_exit() {
                    return Task::batch([save_task, iced::exit()]);
                }
                let _ = stopped;
                save_task
            }
            MountEvent::FailedToStart(err) => {
                self.active_mount = None;
                self.mount_error = Some(err.clone());
                self.push_log("error", format!("[Mount] {err}"), false);
                let save_task = self.save_history_task();
                if self.ready_to_exit() {
                    return Task::batch([save_task, iced::exit()]);
                }
                save_task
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
                job.last_status = Some("Skipped (daily window expired)".to_string());
                skipped_names.push(job.name.clone());
            }
        }
        if !skipped_names.is_empty() {
            for name in skipped_names {
                self.push_log(
                    "warn",
                    format!("[Scheduler] '{name}' skipped because the daily grace window expired."),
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
                format!("[Scheduler] '{name}' skipped because another transfer is active."),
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
            track_renames: job.track_renames,
        };
        let id = job.id;
        self.push_log("info", format!("[Scheduler] Running schedule '{job_name}'"), false);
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
            form.error = Some("Name, Source, and Destination are required.".to_string());
            self.schedule_form = Some(form);
            return Task::none();
        }

        let schedule_kind = if form.is_daily {
            let Ok(h) = form.daily_hour.trim().parse::<u8>() else {
                form.error = Some("Hour must be a number between 0 and 23.".to_string());
                self.schedule_form = Some(form);
                return Task::none();
            };
            let Ok(m) = form.daily_minute.trim().parse::<u8>() else {
                form.error = Some("Minute must be a number between 0 and 59.".to_string());
                self.schedule_form = Some(form);
                return Task::none();
            };
            if h > 23 || m > 59 {
                form.error = Some("Hour (0–23) or minute (0–59) is out of range.".to_string());
                self.schedule_form = Some(form);
                return Task::none();
            }
            ScheduleKind::Daily { hour: h, minute: m }
        } else {
            let Ok(mins) = form.interval_minutes.trim().parse::<u64>() else {
                form.error = Some("Interval minutes must be a positive number.".to_string());
                self.schedule_form = Some(form);
                return Task::none();
            };
            if mins == 0 {
                form.error = Some("Interval must be at least 1 minute.".to_string());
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
                "Cannot save until the schedule file error is resolved: {load_err}"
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
            updated.track_renames = form.track_renames;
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
                Ok(mut job) => {
                    job.track_renames = form.track_renames;
                    (job, false)
                }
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
                track_renames: job.track_renames,
            };
            self.schedule_form = Some(form);
            self.confirm_modal = Some(ConfirmModal {
                bare_remote_warning: is_destructive_bare_root(
                    req.mode,
                    &req.source,
                    &req.destination,
                ),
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

    fn save_history_task(&mut self) -> Task<Message> {
        self.history_save_seq += 1;
        let seq = self.history_save_seq;
        let logs: Vec<LogEntry> = self.logs.iter().cloned().collect();
        let summary = self.last_run_summary.clone();
        Task::perform(save_history(seq, logs, summary), move |res| {
            Message::HistorySaved(seq, res)
        })
    }

    fn save_mount_config_task(&mut self) -> Task<Message> {
        self.mount_save_seq += 1;
        let seq = self.mount_save_seq;
        let cfg = self.mount_config.clone();
        Task::perform(save_mount_config(seq, cfg), move |res| {
            Message::MountConfigSaved(seq, res)
        })
    }

    fn has_pending_saves(&self) -> bool {
        self.schedule_saved_seq < self.schedule_save_seq
            || self.history_saved_seq < self.history_save_seq
            || self.mount_saved_seq < self.mount_save_seq
    }

    fn ready_to_exit(&self) -> bool {
        self.pending_exit
            && self.active_transfer.is_none()
            && self.active_mount.is_none()
            && !self.has_pending_saves()
    }

    fn open_remote_picker(&mut self, target: RemotePickerTarget) -> Task<Message> {
        let existing_value = match target {
            RemotePickerTarget::TransferSource => self.source_input.trim(),
            RemotePickerTarget::TransferDest => self.destination_input.trim(),
            RemotePickerTarget::MountRemote => self.mount_config.remote_path.trim(),
            RemotePickerTarget::ScheduleSource(_) => self
                .schedule_form
                .as_ref()
                .map_or("", |f| f.source.trim()),
            RemotePickerTarget::ScheduleDest(_) => self
                .schedule_form
                .as_ref()
                .map_or("", |f| f.destination.trim()),
        };

        let (selected_remote, current_path) = if browser::is_remote_path(existing_value) {
            let remote = existing_value
                .split_once(':')
                .map(|(r, _)| r.to_string());
            (remote, existing_value.to_string())
        } else if let Some(first) = self.remotes.first().cloned() {
            let path = format!("{first}:");
            (Some(first), path)
        } else {
            (None, String::new())
        };

        self.remote_picker = Some(RemotePickerModal {
            target,
            selected_remote: selected_remote.clone(),
            current_path: current_path.clone(),
            new_subfolder_name: String::new(),
            loading: false,
            error: None,
        });

        if selected_remote.is_none() {
            if !self.remotes_loading {
                self.remotes_loading = true;
                self.remotes_request_id += 1;
                let req_id = self.remotes_request_id;
                return Task::perform(
                    async { browser::list_remotes().await.map_err(|e| e.to_string()) },
                    move |res| Message::RemotesLoaded(req_id, res),
                );
            }
            return Task::none();
        }

        self.load_remote_picker_path(selected_remote, current_path, false)
    }

    fn load_remote_picker_path(
        &mut self,
        selected_remote: Option<String>,
        path: String,
        force_refresh: bool,
    ) -> Task<Message> {
        self.remote_picker_request_id += 1;
        let request_id = self.remote_picker_request_id;
        if force_refresh {
            self.browser_cache.remove(&path);
        }
        let is_cached = self.browser_cache.contains_key(&path);
        if let Some(picker) = &mut self.remote_picker {
            picker.selected_remote = selected_remote;
            picker.current_path = path.clone();
            picker.error = None;
            picker.loading = !is_cached;
        }
        if is_cached {
            return Task::none();
        }
        Task::perform(
            async move {
                let res = browser::list_path(path.clone())
                    .await
                    .map_err(|e| e.to_string());
                (path, res)
            },
            move |(path, result)| Message::RemotePickerLoaded {
                request_id,
                path,
                result,
            },
        )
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

    fn cancel_mount_if_any(&self) {
        if let Some(active) = &self.active_mount {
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
    let icon = window::icon::from_rgba(
        include_bytes!("../../assets/icon-64.rgba").to_vec(),
        64,
        64,
    )
    .ok();
    #[cfg(target_os = "linux")]
    let platform_specific = window::settings::PlatformSpecific {
        application_id: "rclone-ui-rust".to_string(),
        ..Default::default()
    };
    #[cfg(not(target_os = "linux"))]
    let platform_specific = window::settings::PlatformSpecific::default();

    window::Settings {
        size: iced::Size::new(1080.0, 720.0),
        min_size: Some(iced::Size::new(820.0, 560.0)),
        exit_on_close_request: false,
        icon,
        platform_specific,
        ..Default::default()
    }
}

async fn pick_folder_async() -> Option<String> {
    rfd::AsyncFileDialog::new()
        .set_title("Select Local Folder")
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
                format!("{h}h {m}m")
            } else if m > 0 {
                format!("{m}m {s}s")
            } else {
                format!("{s}s")
            }
        }
        _ => "-".to_string(),
    }
}

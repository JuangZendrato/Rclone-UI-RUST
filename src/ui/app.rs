//! Main application state, Elm update loop, Top Bar, and daemon/tray lifecycle.

use crate::history::{self, load_history_sync, save_history, LogEntry};
use crate::rclone::browser::{self, LsEntry};
use crate::rclone::command::{
    default_ignore_items, is_destructive_bare_root, ConflictResolution, IgnoreItem, TransferMode,
    TransferRequest,
};
use crate::rclone::log_parser::{ParsedLine, RcloneStats};
use crate::rclone::mount::{self, load_mount_config_sync, save_mount_config, MountConfig, MountEvent};
use crate::rclone::runner::{self, RunnerEvent};
use crate::scheduler::model::{
    load_schedules_sync, save_schedules, try_compute_next_run, ScheduleKind, ScheduledJob,
};
use crate::tray::{self, TrayAction, TrayHandle};
use crate::ui::{browser_view, monitor_view, mount_view, theme, transfer_view};
use chrono::{DateTime, Local, Utc};
use iced::widget::{button, column, container, row, rule, text};
use iced::{window, Alignment, Background, Border, Color, Element, Length, Subscription, Task, Theme};
use std::collections::{HashMap, HashSet, VecDeque};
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
}

/// Filter for the Monitor & Log viewer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFilter {
    Activity,
    ErrorsOnly,
    All,
}

/// Grace period for normal scheduler tick latency on `Daily` jobs (5 minutes).
const DAILY_GRACE_PERIOD_SECS: i64 = 300;

/// State of the currently running rclone transfer (Single Active Transfer policy).
#[derive(Debug, Clone)]
pub struct ActiveTransfer {
    pub id: u64,
    pub pid: u32,
    pub request: TransferRequest,
    pub command_preview: String,
    pub dry_run: bool,
    pub stats: RcloneStats,
    pub schedule_id: Option<Uuid>,
    pub schedule_revision: Option<u64>,
    pub detected_lock_file: Option<String>,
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
}

/// Inline modal state for picking a Cloud Remote folder (reusing `App.remotes` and `App.browser_cache`).
#[derive(Debug, Clone)]
pub struct RemotePickerModal {
    pub target: RemotePickerTarget,
    pub selected_remote: Option<String>,
    pub current_path: String,
    pub selected_path: Option<String>,
    pub expanded_paths: HashSet<String>,
    pub loading_branches: HashSet<String>,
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

/// Action to execute when the user confirms a critical action modal.
#[derive(Debug, Clone)]
pub enum ConfirmAction {
    StartTransfer {
        request: Box<TransferRequest>,
        schedule_id: Option<Uuid>,
        save_profile: Option<Box<ScheduledJob>>,
    },
    SaveNewSchedule(Box<ScheduledJob>),
    DeleteSchedule {
        id: Uuid,
    },
    StopActiveTransfer {
        transfer_id: u64,
    },
    UnmountDrive,
    ClearStaleLock {
        lock_path: String,
        retry_request: Box<TransferRequest>,
        schedule_id: Option<Uuid>,
    },
}

/// Confirmation modal state requiring explicit awareness checkbox acknowledgement.
#[derive(Debug, Clone)]
pub struct ConfirmModal {
    pub title: String,
    pub summary: String,
    pub awareness_text: String,
    pub proceed_label: String,
    pub acknowledged: bool,
    pub request: Option<TransferRequest>,
    pub bare_remote_warning: bool,
    pub action: ConfirmAction,
}

/// Stage of the `[ Save ] -> Saved -> Test Run -> Start BiSync -> Syncing` pipeline bar.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SavePipelineStage {
    #[default]
    Idle,
    SavedAndTesting {
        job_id: Uuid,
    },
    ReadyToSync {
        job_id: Uuid,
    },
    Syncing {
        job_id: Uuid,
    },
}

/// Which floating dropdown popover is currently open on the BiSync form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BiSyncDropdown {
    Schedule,
    IgnoreList,
    Conflict,
}

/// Unified form state on the BiSync tab (creates a new scheduled BiSync or edits an existing one).
#[derive(Debug, Clone)]
pub struct BiSyncForm {
    pub editing_id: Option<Uuid>,
    pub name: String,
    pub editing_title: bool,
    pub title_draft: String,
    pub name_edited_manually: bool,
    pub source: String,
    pub destination: String,
    pub conflict_resolution: ConflictResolution,
    pub ignore_items: Vec<IgnoreItem>,
    pub interval_value: String,
    pub interval_is_hours: bool,
    pub open_dropdown: Option<BiSyncDropdown>,
    pub adding_ignore: bool,
    pub new_ignore_input: String,
    pub error: Option<String>,
}

impl Default for BiSyncForm {
    fn default() -> Self {
        Self {
            editing_id: None,
            name: String::new(),
            editing_title: false,
            title_draft: String::new(),
            name_edited_manually: false,
            source: String::new(),
            destination: String::new(),
            conflict_resolution: ConflictResolution::Newer,
            ignore_items: default_ignore_items(),
            interval_value: "15".to_string(),
            interval_is_hours: false,
            open_dropdown: None,
            adding_ignore: false,
            new_ignore_input: String::new(),
            error: None,
        }
    }
}

impl BiSyncForm {
    /// Returns enabled `--exclude` patterns from the checklist.
    pub fn active_excludes(&self) -> Vec<String> {
        self.ignore_items
            .iter()
            .filter(|item| item.enabled)
            .map(|item| item.pattern.clone())
            .collect()
    }

    /// Human-readable summary for the Schedule dropdown button (e.g. `Every 15 Minutes`).
    pub fn schedule_summary(&self) -> String {
        let num = self.interval_value.trim();
        let num_display = if num.is_empty() { "?" } else { num };
        let unit = if self.interval_is_hours {
            if num == "1" {
                "Hour"
            } else {
                "Hours"
            }
        } else if num == "1" {
            "Minute"
        } else {
            "Minutes"
        };
        format!("Every {num_display} {unit}")
    }
}

/// Root Iced daemon state.
pub struct App {
    pub main_window: Option<window::Id>,
    pub active_tab: Tab,
    pub _tray: Option<TrayHandle>,
    pub tray_ids: Option<(String, String)>,

    // Unified BiSync & Schedule tab state
    pub bisync_form: BiSyncForm,
    pub save_pipeline: SavePipelineStage,
    pub show_confirm_command: bool,
    pub transfer_error: Option<String>,
    pub confirm_modal: Option<ConfirmModal>,
    pub remote_picker: Option<RemotePickerModal>,
    pub remote_picker_request_id: u64,

    // Active job & logs
    pub active_transfer: Option<ActiveTransfer>,
    pub next_transfer_id: u64,
    pub logs: VecDeque<LogEntry>,
    pub next_log_id: u64,
    pub selected_log_ids: HashSet<u64>,
    pub last_selected_log_id: Option<u64>,
    pub log_shift_held: bool,
    pub log_top_count: String,
    pub logs_copy_feedback: Option<String>,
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
    pub browser_selected_path: Option<String>,
    pub browser_expanded_paths: HashSet<String>,
    pub browser_loading_branches: HashSet<String>,
    pub browser_request_id: u64,
    pub show_hidden_files: bool,

    // Persisted BiSync schedules
    pub schedules: Vec<ScheduledJob>,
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

    // Unified BiSync tab
    StartEditingTitle,
    TitleDraftChanged(String),
    ConfirmEditTitle,
    CancelEditTitle,
    SourceChanged(String),
    DestinationChanged(String),
    SwapFolders,
    ConflictResolutionChanged(ConflictResolution),
    ToggleDropdown(BiSyncDropdown),
    CloseDropdowns,
    HandleEscape,
    FormIntervalChanged(String),
    IntervalUnitChanged(bool),
    ToggleIgnoreItem(usize, bool),
    StartAddingIgnore,
    NewIgnoreInputChanged(String),
    ConfirmAddIgnore,
    PickSourceFolder,
    PickDestinationFolder,
    SourceFolderPicked(Option<String>),
    DestinationFolderPicked(Option<String>),
    SaveAndDryRun,
    StartBiSyncAfterDryRun,
    SaveProfileOnly,
    CancelEditProfile,
    ToggleConfirmCommand,
    ConfirmModalToggleAck(bool),
    ConfirmModalProceed,
    ConfirmModalCancel,
    OpenRemotePicker(RemotePickerTarget),
    RemotePickerSelectRemote(String),
    RemotePickerNavigate(String),
    RemotePickerSelectPath(String),
    RemotePickerToggleBranch(String),
    RemotePickerUp,
    RemotePickerRefresh,
    RemotePickerLoaded {
        request_id: u64,
        path: String,
        result: Result<Vec<LsEntry>, String>,
    },
    RemotePickerBranchLoaded {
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
    BrowserSelectPath(String),
    BrowserToggleBranch(String),
    BrowserBranchLoaded {
        request_id: u64,
        path: String,
        result: Result<Vec<LsEntry>, String>,
    },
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
    LogModifiersChanged(bool),
    ToggleLogSelection(u64),
    LogTopCountChanged(String),
    SelectTopLogs,
    ClearLogSelection,
    CopyLogsToClipboard,
    CopySelectedShortcut,

    // Saved BiSync schedule actions
    SchedulerTick(DateTime<Utc>),
    ToggleSchedule(Uuid),
    TestRunSchedule(Uuid),
    RunScheduleNow(Uuid),
    EditSchedule(Uuid),
    DeleteSchedule(Uuid),
    SchedulesSaved(u64, Result<(), String>),
    HistorySaved(u64, Result<(), String>),

    // Mount tab
    MountRemoteChanged(String),
    MountPointChanged(String),
    PickMountPointFolder,
    MountPointPicked(Option<String>),
    ToggleAutoMount(bool),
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
        let mut logs = load_history_sync();
        if let Some(warn) = tray_warn {
            logs.push_back(LogEntry::new(
                now_hms(),
                "warn",
                format!("System tray inactive: {warn}"),
                false,
            ));
        }
        let mut next_log_id = 1u64;
        for entry in &mut logs {
            entry.id = next_log_id;
            next_log_id += 1;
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
            bisync_form: BiSyncForm::default(),
            save_pipeline: SavePipelineStage::Idle,
            show_confirm_command: false,
            transfer_error: None,
            confirm_modal: None,
            remote_picker: None,
            remote_picker_request_id: 0,
            active_transfer: None,
            next_transfer_id: 1,
            logs,
            next_log_id,
            selected_log_ids: HashSet::new(),
            last_selected_log_id: None,
            log_shift_held: false,
            log_top_count: "10".to_string(),
            logs_copy_feedback: None,
            log_filter: LogFilter::Activity,
            last_status_banner: None,
            remotes: Vec::new(),
            remotes_loading: true,
            remotes_request_id: 1,
            browser_path: home_dir.clone(),
            browser_loaded_path: home_dir.clone(),
            browser_target_path: home_dir.clone(),
            browser_state: BrowserLoadState::Idle,
            browser_cache: HashMap::new(),
            browser_selected_path: None,
            browser_expanded_paths: HashSet::new(),
            browser_loading_branches: HashSet::new(),
            browser_request_id: 1,
            show_hidden_files: false,
            schedules,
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
            let tag = if active.dry_run { " [Test Run]" } else { "" };
            format!("Rclone UI — BiSyncing{tag}")
        } else {
            "Rclone UI".to_string()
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

        if (self.active_tab == Tab::Monitor
            || self.active_tab == Tab::Transfer
            || self.active_tab == Tab::Mount)
            && self.confirm_modal.is_none()
            && self.remote_picker.is_none()
        {
            subs.push(iced::event::listen_with(|event, status, _id| match event {
                iced::Event::Keyboard(iced::keyboard::Event::ModifiersChanged(mods)) => {
                    Some(Message::LogModifiersChanged(mods.shift()))
                }
                iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                    key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                    ..
                }) => Some(Message::HandleEscape),
                iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                    key: iced::keyboard::Key::Character(c),
                    modifiers,
                    ..
                }) if status == iced::event::Status::Ignored
                    && modifiers.command()
                    && c.eq_ignore_ascii_case("c") =>
                {
                    Some(Message::CopySelectedShortcut)
                }
                iced::Event::Window(iced::window::Event::Unfocused) => {
                    Some(Message::LogModifiersChanged(false))
                }
                _ => None,
            }));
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
                    self.log_shift_held = false;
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
                            "Stopping active transfers before exiting...".to_string(),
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
                            "Stopping active transfers before exiting...".to_string(),
                        );
                    }
                    Task::none()
                } else {
                    iced::exit()
                }
            }
            Message::SelectTab(tab) => {
                self.active_tab = tab;
                self.log_shift_held = false;
                self.selected_log_ids.clear();
                self.last_selected_log_id = None;
                self.logs_copy_feedback = None;
                self.bisync_form.editing_title = false;
                self.bisync_form.open_dropdown = None;
                Task::none()
            }

            // Unified BiSync tab
            Message::StartEditingTitle => {
                if self.active_transfer.is_some() {
                    return Task::none();
                }
                self.bisync_form.title_draft = if self.bisync_form.name_edited_manually
                    && !self.bisync_form.name.trim().is_empty()
                {
                    self.bisync_form.name.clone()
                } else {
                    auto_bisync_title(&self.bisync_form.source, &self.bisync_form.destination)
                };
                self.bisync_form.editing_title = true;
                Task::none()
            }
            Message::TitleDraftChanged(v) => {
                self.bisync_form.title_draft = v;
                Task::none()
            }
            Message::ConfirmEditTitle => {
                let trimmed = self.bisync_form.title_draft.trim().to_string();
                if trimmed.is_empty() {
                    self.bisync_form.name.clear();
                    self.bisync_form.name_edited_manually = false;
                } else {
                    self.bisync_form.name = trimmed;
                    self.bisync_form.name_edited_manually = true;
                }
                self.bisync_form.editing_title = false;
                self.bisync_form.error = None;
                self.save_pipeline = SavePipelineStage::Idle;
                Task::none()
            }
            Message::CancelEditTitle => {
                self.bisync_form.editing_title = false;
                Task::none()
            }
            Message::SourceChanged(s) => {
                self.bisync_form.source = s;
                self.bisync_form.error = None;
                self.transfer_error = None;
                self.save_pipeline = SavePipelineStage::Idle;
                Task::none()
            }
            Message::DestinationChanged(d) => {
                self.bisync_form.destination = d;
                self.bisync_form.error = None;
                self.transfer_error = None;
                self.save_pipeline = SavePipelineStage::Idle;
                Task::none()
            }
            Message::SwapFolders => {
                std::mem::swap(&mut self.bisync_form.source, &mut self.bisync_form.destination);
                self.bisync_form.conflict_resolution = match self.bisync_form.conflict_resolution {
                    ConflictResolution::Path1 => ConflictResolution::Path2,
                    ConflictResolution::Path2 => ConflictResolution::Path1,
                    other => other,
                };
                self.bisync_form.error = None;
                self.transfer_error = None;
                self.save_pipeline = SavePipelineStage::Idle;
                Task::none()
            }
            Message::ConflictResolutionChanged(policy) => {
                self.bisync_form.conflict_resolution = policy;
                self.bisync_form.open_dropdown = None;
                self.save_pipeline = SavePipelineStage::Idle;
                Task::none()
            }
            Message::ToggleDropdown(which) => {
                let next = if self.bisync_form.open_dropdown == Some(which) {
                    None
                } else {
                    Some(which)
                };
                if self.bisync_form.open_dropdown == Some(BiSyncDropdown::IgnoreList)
                    && next != Some(BiSyncDropdown::IgnoreList)
                {
                    self.bisync_form.adding_ignore = false;
                    self.bisync_form.new_ignore_input.clear();
                }
                self.bisync_form.open_dropdown = next;
                Task::none()
            }
            Message::CloseDropdowns => {
                if self.bisync_form.open_dropdown == Some(BiSyncDropdown::IgnoreList) {
                    self.bisync_form.adding_ignore = false;
                    self.bisync_form.new_ignore_input.clear();
                }
                self.bisync_form.open_dropdown = None;
                Task::none()
            }
            Message::HandleEscape => {
                if self.bisync_form.open_dropdown.is_some() {
                    return self.update(Message::CloseDropdowns);
                }
                if self.bisync_form.editing_title {
                    self.bisync_form.editing_title = false;
                    return Task::none();
                }
                if !self.selected_log_ids.is_empty() {
                    return self.update(Message::ClearLogSelection);
                }
                Task::none()
            }
            Message::FormIntervalChanged(v) => {
                self.bisync_form.interval_value = v;
                self.bisync_form.error = None;
                self.save_pipeline = SavePipelineStage::Idle;
                Task::none()
            }
            Message::IntervalUnitChanged(is_hours) => {
                self.bisync_form.interval_is_hours = is_hours;
                self.bisync_form.error = None;
                self.save_pipeline = SavePipelineStage::Idle;
                Task::none()
            }
            Message::ToggleIgnoreItem(idx, enabled) => {
                if let Some(item) = self.bisync_form.ignore_items.get_mut(idx) {
                    item.enabled = enabled;
                    self.save_pipeline = SavePipelineStage::Idle;
                }
                Task::none()
            }
            Message::StartAddingIgnore => {
                self.bisync_form.adding_ignore = true;
                self.bisync_form.new_ignore_input.clear();
                Task::none()
            }
            Message::NewIgnoreInputChanged(v) => {
                self.bisync_form.new_ignore_input = v;
                Task::none()
            }
            Message::ConfirmAddIgnore => {
                let pattern = self.bisync_form.new_ignore_input.trim().to_string();
                if !pattern.is_empty() {
                    if let Some(existing) = self
                        .bisync_form
                        .ignore_items
                        .iter_mut()
                        .find(|i| i.pattern == pattern)
                    {
                        existing.enabled = true;
                    } else {
                        self.bisync_form.ignore_items.push(IgnoreItem {
                            pattern,
                            enabled: true,
                        });
                    }
                    self.save_pipeline = SavePipelineStage::Idle;
                }
                self.bisync_form.adding_ignore = false;
                self.bisync_form.new_ignore_input.clear();
                Task::none()
            }
            Message::PickSourceFolder => Task::perform(pick_folder_async(), Message::SourceFolderPicked),
            Message::PickDestinationFolder => {
                Task::perform(pick_folder_async(), Message::DestinationFolderPicked)
            }
            Message::SourceFolderPicked(path) => {
                if let Some(p) = path {
                    self.bisync_form.source = p;
                    self.bisync_form.error = None;
                    self.transfer_error = None;
                    self.save_pipeline = SavePipelineStage::Idle;
                }
                Task::none()
            }
            Message::DestinationFolderPicked(path) => {
                if let Some(p) = path {
                    self.bisync_form.destination = p;
                    self.bisync_form.error = None;
                    self.transfer_error = None;
                    self.save_pipeline = SavePipelineStage::Idle;
                }
                Task::none()
            }
            Message::SaveAndDryRun => {
                if self.active_transfer.is_some() {
                    let msg = "A BiSync transfer is already running. Wait for it to finish or click Stop first.";
                    self.transfer_error = Some(msg.to_string());
                    self.push_log("warn", msg, false);
                    return Task::none();
                }
                let job = match self.build_job_from_form() {
                    Ok(j) => j,
                    Err(err) => {
                        self.bisync_form.error = Some(err);
                        return Task::none();
                    }
                };
                let job_id = job.id;
                let req = TransferRequest {
                    source: job.source.clone(),
                    destination: job.destination.clone(),
                    mode: TransferMode::BiSync,
                    dry_run: true,
                    track_renames: true,
                    resync: job.needs_resync,
                    conflict_resolution: job.conflict_resolution,
                    excludes: job.active_excludes(),
                };
                self.upsert_schedule(job);
                self.scheduler_status = None;
                self.bisync_form.editing_title = false;
                self.save_pipeline = SavePipelineStage::SavedAndTesting { job_id };
                let save_task = self.save_schedules_task();
                let dry_task = self.start_transfer(req, None);
                Task::batch([save_task, dry_task])
            }
            Message::StartBiSyncAfterDryRun => {
                let SavePipelineStage::ReadyToSync { job_id } = self.save_pipeline else {
                    return Task::none();
                };
                let Some(job) = self.schedules.iter().find(|j| j.id == job_id).cloned() else {
                    self.save_pipeline = SavePipelineStage::Idle;
                    return Task::none();
                };
                if self.active_transfer.is_some() {
                    let msg = "A BiSync transfer is already running. Wait for it to finish or click Stop first.";
                    self.transfer_error = Some(msg.to_string());
                    self.push_log("warn", msg, false);
                    return Task::none();
                }
                let req = TransferRequest {
                    source: job.source.clone(),
                    destination: job.destination.clone(),
                    mode: TransferMode::BiSync,
                    dry_run: false,
                    track_renames: true,
                    resync: job.needs_resync,
                    conflict_resolution: job.conflict_resolution,
                    excludes: job.active_excludes(),
                };
                self.show_confirm_command = false;
                let bare_warning =
                    is_destructive_bare_root(req.mode, &req.source, &req.destination);
                self.confirm_modal = Some(start_transfer_confirm_modal(
                    req.clone(),
                    bare_warning,
                    ConfirmAction::StartTransfer {
                        request: Box::new(req),
                        schedule_id: Some(job_id),
                        save_profile: None,
                    },
                ));
                Task::none()
            }
            Message::SaveProfileOnly => {
                let is_new = self.bisync_form.editing_id.is_none();
                let job = match self.build_job_from_form() {
                    Ok(j) => j,
                    Err(err) => {
                        self.bisync_form.error = Some(err);
                        return Task::none();
                    }
                };
                if is_new {
                    let req = TransferRequest {
                        source: job.source.clone(),
                        destination: job.destination.clone(),
                        mode: TransferMode::BiSync,
                        dry_run: false,
                        track_renames: true,
                        resync: job.needs_resync,
                        conflict_resolution: job.conflict_resolution,
                        excludes: job.active_excludes(),
                    };
                    let bare_warning =
                        is_destructive_bare_root(req.mode, &req.source, &req.destination);
                    self.show_confirm_command = false;
                    let mut modal = start_transfer_confirm_modal(
                        req,
                        bare_warning,
                        ConfirmAction::SaveNewSchedule(Box::new(job)),
                    );
                    modal.title = "Save Active BiSync Schedule?".to_string();
                    modal.summary = "This schedule will be active and run automatically on its cadence while the app is open.".to_string();
                    modal.proceed_label = "Yes, Save Active Schedule".to_string();
                    self.confirm_modal = Some(modal);
                    return Task::none();
                }
                self.upsert_schedule(job);
                self.bisync_form = BiSyncForm::default();
                self.scheduler_status = None;
                self.save_schedules_task()
            }
            Message::CancelEditProfile => {
                self.bisync_form = BiSyncForm::default();
                Task::none()
            }
            Message::ToggleConfirmCommand => {
                self.show_confirm_command = !self.show_confirm_command;
                Task::none()
            }
            Message::ConfirmModalToggleAck(ack) => {
                if let Some(modal) = &mut self.confirm_modal {
                    modal.acknowledged = ack;
                }
                Task::none()
            }
            Message::ConfirmModalProceed => {
                let Some(modal) = self.confirm_modal.take() else {
                    return Task::none();
                };
                if !modal.acknowledged {
                    self.confirm_modal = Some(modal);
                    return Task::none();
                }
                match modal.action {
                    ConfirmAction::StartTransfer {
                        request,
                        schedule_id,
                        save_profile,
                    } => {
                        let mut save_task = Task::none();
                        if let Some(job) = save_profile {
                            self.upsert_schedule(*job);
                            self.bisync_form = BiSyncForm::default();
                            self.scheduler_status = None;
                            save_task = self.save_schedules_task();
                        }
                        if let SavePipelineStage::ReadyToSync { job_id } = self.save_pipeline {
                            if schedule_id == Some(job_id) {
                                self.save_pipeline = SavePipelineStage::Syncing { job_id };
                            }
                        }
                        let run_task = self.start_transfer(*request, schedule_id);
                        Task::batch([save_task, run_task])
                    }
                    ConfirmAction::SaveNewSchedule(job) => {
                        if self.schedule_load_error.is_some() {
                            return Task::none();
                        }
                        self.upsert_schedule(*job);
                        self.bisync_form = BiSyncForm::default();
                        self.scheduler_status = None;
                        self.save_schedules_task()
                    }
                    ConfirmAction::DeleteSchedule { id } => {
                        if self.schedule_load_error.is_some() {
                            return Task::none();
                        }
                        if self
                            .active_transfer
                            .as_ref()
                            .is_some_and(|a| a.schedule_id == Some(id))
                        {
                            self.scheduler_status = Some(
                                "Cannot delete this schedule while it is actively syncing. Stop the transfer first."
                                    .to_string(),
                            );
                            return Task::none();
                        }
                        if self.bisync_form.editing_id == Some(id) {
                            self.bisync_form = BiSyncForm::default();
                        }
                        self.schedules.retain(|j| j.id != id);
                        self.save_schedules_task()
                    }
                    ConfirmAction::StopActiveTransfer { transfer_id } => {
                        if let Some(active) = &self.active_transfer {
                            if active.id == transfer_id {
                                let dry_run = active.dry_run;
                                self.cancel_active_if_any();
                                self.push_log("warn", "Stopping transfer...", dry_run);
                            }
                        }
                        Task::none()
                    }
                    ConfirmAction::UnmountDrive => {
                        self.cancel_mount_if_any();
                        self.push_log("info", "[Mount] Unmounting cloud drive...", false);
                        Task::none()
                    }
                    ConfirmAction::ClearStaleLock {
                        lock_path,
                        retry_request,
                        schedule_id,
                    } => {
                        if let Err(err) = std::fs::remove_file(&lock_path) {
                            if err.kind() != std::io::ErrorKind::NotFound {
                                let msg = format!("Failed to remove stale lock file '{lock_path}': {err}");
                                self.transfer_error = Some(msg.clone());
                                self.push_log("error", msg, false);
                                return Task::none();
                            }
                        }
                        self.push_log(
                            "info",
                            format!("[BiSync] Removed stale lock file: {lock_path}"),
                            retry_request.dry_run,
                        );
                        self.start_transfer(*retry_request, schedule_id)
                    }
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
            Message::RemotePickerSelectPath(path) => {
                if let Some(picker) = &mut self.remote_picker {
                    picker.selected_path = Some(path);
                }
                Task::none()
            }
            Message::RemotePickerToggleBranch(path) => {
                let Some(picker) = &mut self.remote_picker else {
                    return Task::none();
                };
                if picker.expanded_paths.remove(&path) {
                    return Task::none();
                }
                picker.expanded_paths.insert(path.clone());
                if self.browser_cache.contains_key(&path)
                    || !picker.loading_branches.insert(path.clone())
                {
                    return Task::none();
                }
                let req_id = self.remote_picker_request_id;
                Task::perform(
                    async move {
                        let res = browser::list_path(path.clone())
                            .await
                            .map_err(|e| e.to_string());
                        (path, res)
                    },
                    move |(path, result)| Message::RemotePickerBranchLoaded {
                        request_id: req_id,
                        path,
                        result,
                    },
                )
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
            Message::RemotePickerBranchLoaded {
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
                picker.loading_branches.remove(&path);
                match result {
                    Ok(entries) => {
                        picker.error = None;
                        self.browser_cache.insert(path, entries);
                    }
                    Err(err) => {
                        picker.expanded_paths.remove(&path);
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
                let final_path = picker
                    .selected_path
                    .unwrap_or_else(|| picker.current_path.clone());
                match picker.target {
                    RemotePickerTarget::TransferSource => {
                        self.bisync_form.source = final_path;
                        self.bisync_form.error = None;
                        self.transfer_error = None;
                    }
                    RemotePickerTarget::TransferDest => {
                        self.bisync_form.destination = final_path;
                        self.bisync_form.error = None;
                        self.transfer_error = None;
                    }
                    RemotePickerTarget::MountRemote => {
                        self.mount_config.remote_path = final_path;
                        self.mount_error = None;
                        return self.save_mount_config_task();
                    }
                }
                Task::none()
            }
            Message::RemotePickerCancel => {
                self.remote_picker = None;
                Task::none()
            }
            Message::StopActiveTransfer => {
                let Some(active) = &self.active_transfer else {
                    return Task::none();
                };
                self.show_confirm_command = false;
                self.confirm_modal = Some(ConfirmModal {
                    title: "Stop Active BiSync?".to_string(),
                    summary: "Stopping a sync while it is running will immediately interrupt file transfers.".to_string(),
                    awareness_text: "I understand stopping mid-sync interrupts active transfers and the app will need to re-check both folders on the next sync, which may take longer.".to_string(),
                    proceed_label: "Yes, Stop Sync".to_string(),
                    acknowledged: false,
                    request: None,
                    bare_remote_warning: false,
                    action: ConfirmAction::StopActiveTransfer {
                        transfer_id: active.id,
                    },
                });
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
                self.browser_selected_path = None;
                self.browser_expanded_paths.clear();
                self.browser_loading_branches.clear();
                self.browser_request_id += 1;
                if let Some(cached) = self.browser_cache.get(&path) {
                    self.browser_loaded_path = path;
                    self.browser_state = BrowserLoadState::Loaded(cached.clone());
                    return Task::none();
                }
                self.browser_state = BrowserLoadState::Loading;
                self.fetch_browser_task(path, self.browser_request_id)
            }
            Message::BrowserSelectPath(path) => {
                self.browser_selected_path = Some(path);
                Task::none()
            }
            Message::BrowserToggleBranch(path) => {
                if self.browser_expanded_paths.remove(&path) {
                    return Task::none();
                }
                self.browser_expanded_paths.insert(path.clone());
                if self.browser_cache.contains_key(&path)
                    || !self.browser_loading_branches.insert(path.clone())
                {
                    return Task::none();
                }
                let req_id = self.browser_request_id;
                Task::perform(
                    async move {
                        let res = browser::list_path(path.clone())
                            .await
                            .map_err(|e| e.to_string());
                        (path, res)
                    },
                    move |(path, result)| Message::BrowserBranchLoaded {
                        request_id: req_id,
                        path,
                        result,
                    },
                )
            }
            Message::BrowserBranchLoaded {
                request_id,
                path,
                result,
            } => {
                if request_id != self.browser_request_id {
                    return Task::none();
                }
                self.browser_loading_branches.remove(&path);
                match result {
                    Ok(entries) => {
                        self.browser_cache.insert(path, entries);
                    }
                    Err(err) => {
                        self.browser_expanded_paths.remove(&path);
                        self.push_log("warn", format!("Failed to expand folder: {err}"), false);
                    }
                }
                Task::none()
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
                self.browser_selected_path = None;
                self.browser_expanded_paths.clear();
                self.browser_loading_branches.clear();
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
                self.bisync_form.source = path;
                self.bisync_form.error = None;
                self.active_tab = Tab::Transfer;
                Task::none()
            }
            Message::UseAsDestination(path) => {
                self.bisync_form.destination = path;
                self.bisync_form.error = None;
                self.active_tab = Tab::Transfer;
                Task::none()
            }

            // Monitor & Log tab
            Message::SetLogFilter(f) => {
                self.log_filter = f;
                self.logs_copy_feedback = None;
                Task::none()
            }
            Message::LogModifiersChanged(shift) => {
                self.log_shift_held = shift;
                Task::none()
            }
            Message::ToggleLogSelection(id) => {
                self.logs_copy_feedback = None;
                if self.log_shift_held {
                    if let Some(anchor) = self.last_selected_log_id {
                        let visible_ids: Vec<u64> = self
                            .visible_log_entries()
                            .into_iter()
                            .map(|e| e.id)
                            .collect();
                        if let (Some(a), Some(b)) = (
                            visible_ids.iter().position(|&x| x == anchor),
                            visible_ids.iter().position(|&x| x == id),
                        ) {
                            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                            for &vid in &visible_ids[lo..=hi] {
                                self.selected_log_ids.insert(vid);
                            }
                            self.last_selected_log_id = Some(id);
                            return Task::none();
                        }
                    }
                }
                if !self.selected_log_ids.remove(&id) {
                    self.selected_log_ids.insert(id);
                }
                self.last_selected_log_id = Some(id);
                Task::none()
            }
            Message::LogTopCountChanged(val) => {
                self.log_top_count = val;
                self.logs_copy_feedback = None;
                Task::none()
            }
            Message::SelectTopLogs => {
                self.logs_copy_feedback = None;
                let Ok(count) = self.log_top_count.trim().parse::<usize>() else {
                    return Task::none();
                };
                if count == 0 {
                    return Task::none();
                }
                let top_ids: Vec<u64> = self
                    .visible_log_entries()
                    .into_iter()
                    .take(count)
                    .map(|e| e.id)
                    .collect();
                self.selected_log_ids = top_ids.iter().copied().collect();
                self.last_selected_log_id = top_ids.last().copied();
                Task::none()
            }
            Message::ClearLogSelection => {
                self.selected_log_ids.clear();
                self.last_selected_log_id = None;
                self.logs_copy_feedback = None;
                Task::none()
            }
            Message::CopyLogsToClipboard => {
                let visible = self.visible_log_entries();
                let any_visible_selected = visible
                    .iter()
                    .any(|e| self.selected_log_ids.contains(&e.id));
                let chosen: Vec<&LogEntry> = if any_visible_selected {
                    visible
                        .into_iter()
                        .filter(|e| self.selected_log_ids.contains(&e.id))
                        .collect()
                } else {
                    visible
                };
                let count = chosen.len();
                if count == 0 {
                    self.logs_copy_feedback = Some("No matching log entries to copy.".to_string());
                    return Task::none();
                }
                let text_dump: String = chosen
                    .into_iter()
                    .rev()
                    .map(|l| {
                        let tag = if l.dry_run { "[Test Run] " } else { "" };
                        format!("[{}] [{}] {tag}{}", l.timestamp, l.level.to_uppercase(), l.message)
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                self.logs_copy_feedback = Some(format!(
                    "Copied {count} log {}.",
                    if count == 1 { "entry" } else { "entries" }
                ));
                iced::clipboard::write(text_dump)
            }
            Message::CopySelectedShortcut => {
                if self.selected_log_ids.is_empty()
                    || (self.active_tab == Tab::Transfer && self.bisync_form.editing_title)
                {
                    return Task::none();
                }
                self.update(Message::CopyLogsToClipboard)
            }

            // Saved BiSync schedule actions
            Message::SchedulerTick(now) => self.handle_scheduler_tick(now),
            Message::ToggleSchedule(id) => {
                if let Some(load_err) = &self.schedule_load_error {
                    self.scheduler_status = Some(format!(
                        "Cannot update schedule until the schedule file error is resolved: {load_err}"
                    ));
                    return Task::none();
                }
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
            Message::TestRunSchedule(id) => {
                if let Some(job) = self.schedules.iter().find(|j| j.id == id).cloned() {
                    let req = TransferRequest {
                        source: job.source.clone(),
                        destination: job.destination.clone(),
                        mode: job.mode,
                        dry_run: true,
                        track_renames: true,
                        resync: job.needs_resync,
                        conflict_resolution: job.conflict_resolution,
                        excludes: job.active_excludes(),
                    };
                    return self.start_transfer(req, Some(id));
                }
                Task::none()
            }
            Message::RunScheduleNow(id) => {
                if let Some(job) = self.schedules.iter().find(|j| j.id == id).cloned() {
                    let req = TransferRequest {
                        source: job.source.clone(),
                        destination: job.destination.clone(),
                        mode: job.mode,
                        dry_run: false,
                        track_renames: true,
                        resync: job.needs_resync,
                        conflict_resolution: job.conflict_resolution,
                        excludes: job.active_excludes(),
                    };
                    if let Err(err) = req.validate() {
                        self.scheduler_status = Some(err.to_string());
                        return Task::none();
                    }
                    self.show_confirm_command = false;
                    let bare_warning =
                        is_destructive_bare_root(req.mode, &req.source, &req.destination);
                    self.confirm_modal = Some(start_transfer_confirm_modal(
                        req.clone(),
                        bare_warning,
                        ConfirmAction::StartTransfer {
                            request: Box::new(req),
                            schedule_id: Some(id),
                            save_profile: None,
                        },
                    ));
                }
                Task::none()
            }
            Message::EditSchedule(id) => {
                if self.active_transfer.is_some() {
                    return Task::none();
                }
                if let Some(job) = self.schedules.iter().find(|j| j.id == id) {
                    let (interval_value, interval_is_hours) = match job.schedule {
                        ScheduleKind::Interval { minutes } if minutes >= 60 && minutes % 60 == 0 => {
                            ((minutes / 60).to_string(), true)
                        }
                        ScheduleKind::Interval { minutes } => (minutes.to_string(), false),
                        ScheduleKind::Daily { .. } => ("15".to_string(), false),
                    };
                    self.bisync_form = BiSyncForm {
                        editing_id: Some(id),
                        name: job.name.clone(),
                        editing_title: false,
                        title_draft: String::new(),
                        name_edited_manually: true,
                        source: job.source.clone(),
                        destination: job.destination.clone(),
                        conflict_resolution: job.conflict_resolution,
                        ignore_items: if job.ignore_items.is_empty() {
                            default_ignore_items()
                        } else {
                            job.ignore_items.clone()
                        },
                        interval_value,
                        interval_is_hours,
                        open_dropdown: None,
                        adding_ignore: false,
                        new_ignore_input: String::new(),
                        error: None,
                    };
                    self.save_pipeline = SavePipelineStage::Idle;
                }
                Task::none()
            }
            Message::DeleteSchedule(id) => {
                if let Some(load_err) = &self.schedule_load_error {
                    self.scheduler_status = Some(format!(
                        "Cannot delete schedule until the schedule file error is resolved: {load_err}"
                    ));
                    return Task::none();
                }
                if self
                    .active_transfer
                    .as_ref()
                    .is_some_and(|a| a.schedule_id == Some(id))
                {
                    self.scheduler_status = Some(
                        "Cannot delete this schedule while it is actively syncing. Stop the transfer first."
                            .to_string(),
                    );
                    return Task::none();
                }
                let Some(job) = self.schedules.iter().find(|j| j.id == id) else {
                    return Task::none();
                };
                self.show_confirm_command = false;
                self.confirm_modal = Some(ConfirmModal {
                    title: format!("Delete Schedule '{}'?", job.name),
                    summary: format!(
                        "This will stop automatic BiSync between '{}' and '{}' and remove this saved schedule.",
                        job.source, job.destination
                    ),
                    awareness_text: "I understand this saved schedule will be permanently deleted (your actual files will not be deleted).".to_string(),
                    proceed_label: "Yes, Delete Schedule".to_string(),
                    acknowledged: false,
                    request: None,
                    bare_remote_warning: false,
                    action: ConfirmAction::DeleteSchedule { id },
                });
                Task::none()
            }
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
            Message::StartMount => {
                let save = self.save_mount_config_task();
                let start = self.start_mount();
                Task::batch([save, start])
            }
            Message::StopMount => {
                let Some(active) = &self.active_mount else {
                    return Task::none();
                };
                self.show_confirm_command = false;
                self.confirm_modal = Some(ConfirmModal {
                    title: "Unmount Cloud Drive?".to_string(),
                    summary: format!(
                        "This will disconnect '{}' from '{}'.",
                        active.remote_path, active.mount_point
                    ),
                    awareness_text: "I understand any open files inside the mounted folder may fail to save if I unmount now.".to_string(),
                    proceed_label: "Yes, Unmount".to_string(),
                    acknowledged: false,
                    request: None,
                    bare_remote_warning: false,
                    action: ConfirmAction::UnmountDrive,
                });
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
            transfer_view::view_confirm_modal(modal, self.show_confirm_command)
        } else if let Some(picker) = &self.remote_picker {
            transfer_view::view_remote_picker_modal(self, picker)
        } else {
            match self.active_tab {
                Tab::Transfer => transfer_view::view(self),
                Tab::Mount => mount_view::view(self),
                Tab::Browser => browser_view::view(self),
                Tab::Monitor => monitor_view::view(self),
            }
        };

        let footer = self.view_footer();
        container(
            column![
                top_bar,
                rule::Rule::horizontal(1),
                container(body).width(Length::Fill).height(Length::Fill),
                rule::Rule::horizontal(1),
                footer,
            ]
            .spacing(10)
            .padding([12, 16]),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    fn view_top_bar(&self) -> Element<'_, Message> {
        let tab_btn = |label: &'static str, tab: Tab, tip: &'static str| {
            let is_active = self.active_tab == tab;
            let underline_color = if is_active {
                theme::ACCENT_PRIMARY
            } else {
                Color::TRANSPARENT
            };
            let btn = column![
                button(text(label).size(14))
                    .on_press(Message::SelectTab(tab))
                    .style(theme::tab_button(is_active))
                    .padding([6, 12]),
                container(iced::widget::Space::new(Length::Fill, 2))
                    .width(Length::Fixed(48.0))
                    .height(Length::Fixed(2.0))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(underline_color)),
                        ..Default::default()
                    }),
            ]
            .spacing(2)
            .align_x(Alignment::Center);
            theme::with_tooltip(btn, tip)
        };

        let tabs = row![
            tab_btn("BiSync", Tab::Transfer, "Two-way sync and automatic schedules between Folder 1 and Folder 2."),
            tab_btn("Mount", Tab::Mount, "Connect a cloud folder so you can browse and open it directly in your file manager."),
            tab_btn("Browse", Tab::Browser, "Explore local and cloud folders."),
            tab_btn("Logs", Tab::Monitor, "View live transfer progress and saved session logs."),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let status_pill: Element<'_, Message> = if let Some(active) = &self.active_transfer {
            let tag = if active.dry_run { " [Test Run]" } else { "" };
            let pct = if active.stats.total_bytes > 0 {
                (active.stats.bytes as f64 / active.stats.total_bytes as f64 * 100.0).min(100.0)
            } else {
                0.0
            };
            let label = format!("BiSyncing{tag} • {:.0}%", pct);
            container(
                text(label)
                    .size(12)
                    .font(iced::Font::MONOSPACE)
                    .color(Color::from_rgb(0.88, 0.95, 1.0)),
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
            })
            .into()
        } else {
            let mounted_label = self
                .active_mount
                .as_ref()
                .map(|m| format!("Mounted: {}", m.remote_path));
            let idle_text = self
                .last_status_banner
                .clone()
                .or(mounted_label)
                .unwrap_or_else(|| "Ready".to_string());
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

    fn view_footer(&self) -> Element<'_, Message> {
        let active_count = self.schedules.iter().filter(|s| s.enabled).count();
        let auto_sync_text = if active_count == 0 {
            "Auto-sync: no active schedules".to_string()
        } else if active_count == 1 {
            "Auto-sync: 1 active schedule".to_string()
        } else {
            format!("Auto-sync: {active_count} active schedules")
        };

        let mount_text = if let Some(m) = &self.active_mount {
            format!("Mounted: {} -> {}", m.remote_path, m.mount_point)
        } else {
            "No cloud drive mounted".to_string()
        };

        row![
            text(auto_sync_text).size(12).color(theme::TEXT_MUTED),
            iced::widget::horizontal_space(),
            text(mount_text).size(12).color(theme::TEXT_MUTED),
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
        self.bisync_form.editing_title = false;
        self.bisync_form.open_dropdown = None;
        let preview = request.preview_string();
        let dry_run = request.dry_run;
        let (cancel_tx, cancel_rx) = watch::channel(false);

        let schedule_revision = schedule_id.and_then(|sid| {
            self.schedules
                .iter()
                .find(|j| j.id == sid)
                .map(|j| j.revision)
        });

        self.next_transfer_id += 1;
        let transfer_id = self.next_transfer_id;
        self.active_transfer = Some(ActiveTransfer {
            id: transfer_id,
            pid: 0,
            request: request.clone(),
            command_preview: preview.clone(),
            dry_run,
            stats: RcloneStats::default(),
            schedule_id,
            schedule_revision,
            detected_lock_file: None,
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
                self.push_log("info", "Transfer started", dry_run);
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
                        if let Some(lock_path) = extract_bisync_lock_path(&full) {
                            if let Some(active) = &mut self.active_transfer {
                                active.detected_lock_file = Some(lock_path);
                            }
                        }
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
                match self.save_pipeline.clone() {
                    SavePipelineStage::SavedAndTesting { job_id } if dry_run => {
                        if success {
                            self.save_pipeline = SavePipelineStage::ReadyToSync { job_id };
                        } else {
                            self.save_pipeline = SavePipelineStage::Idle;
                        }
                    }
                    SavePipelineStage::Syncing { .. } if !dry_run => {
                        self.save_pipeline = SavePipelineStage::Idle;
                    }
                    _ => {}
                }
                let summary = if cancelled {
                    "Stopped by user".to_string()
                } else if success {
                    if dry_run {
                        "Test run completed — No files were modified".to_string()
                    } else {
                        "Transfer completed successfully".to_string()
                    }
                } else {
                    format!("Transfer failed (error code {})", exit_code.unwrap_or(-1))
                };
                self.last_status_banner = Some(summary.clone());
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

                let mut tasks = vec![self.save_history_task()];
                let needs_baseline_rebuild = !dry_run
                    && !success
                    && !cancelled
                    && finished.as_ref().is_some_and(|f| {
                        f.recent_highlights.iter().any(|h| {
                            let lower = h.to_lowercase();
                            lower.contains("cannot find prior")
                                || lower.contains("must run --resync")
                        })
                    });
                if let Some(sched_id) = finished.as_ref().and_then(|f| f.schedule_id) {
                    let expected_rev = finished.as_ref().and_then(|f| f.schedule_revision);
                    let now = Utc::now();
                    if let Some(job) = self.schedules.iter_mut().find(|j| j.id == sched_id) {
                        if expected_rev == Some(job.revision) {
                            job.last_run = Some(now);
                            job.last_status = Some(summary.clone());
                            if !dry_run && success {
                                job.needs_resync = false;
                            } else if needs_baseline_rebuild {
                                job.needs_resync = true;
                            }
                            job.advance_next_run(now);
                        } else if matches!(job.schedule, ScheduleKind::Interval { .. })
                            && job.next_run.is_some_and(|n| n <= now)
                        {
                            job.advance_next_run(now);
                        }
                    }
                    tasks.push(self.save_schedules_task());
                }
                if needs_baseline_rebuild {
                    self.push_log(
                        "warn",
                        "BiSync baseline will be rebuilt automatically on the next run.",
                        dry_run,
                    );
                }

                if !success && !cancelled {
                    if let Some(f) = &finished {
                        if let Some(lock_path) = &f.detected_lock_file {
                            match inspect_stale_bisync_lock(lock_path) {
                                Ok(LockCheck::Stale) if self.confirm_modal.is_none() => {
                                    self.show_confirm_command = false;
                                    self.confirm_modal = Some(ConfirmModal {
                                        title: "Stale BiSync Lock Found".to_string(),
                                        summary: format!(
                                            "A previous BiSync run was interrupted and left a lock file behind (no active rclone process holds it): {lock_path}"
                                        ),
                                        awareness_text: "I understand the previous sync did not finish cleanly and want to remove the stale lock file and retry BiSync.".to_string(),
                                        proceed_label: "Remove Lock & Retry".to_string(),
                                        acknowledged: false,
                                        request: None,
                                        bare_remote_warning: false,
                                        action: ConfirmAction::ClearStaleLock {
                                            lock_path: lock_path.clone(),
                                            retry_request: Box::new(f.request.clone()),
                                            schedule_id: f.schedule_id,
                                        },
                                    });
                                }
                                Ok(LockCheck::ActivePid(pid)) => {
                                    self.transfer_error = Some(format!(
                                        "Another rclone bisync process (PID {pid}) is still running for this folder."
                                    ));
                                }
                                _ => {}
                            }
                        }
                    }
                }

                // Send a native KDE Plasma notification for real transfers, scheduled runs, or when in tray.
                if !dry_run || finished.as_ref().and_then(|f| f.schedule_id).is_some() || self.main_window.is_none() {
                    let title = if let Some(name) = &schedule_name {
                        format!("Schedule '{name}'")
                    } else if dry_run {
                        "Test Run Complete".to_string()
                    } else {
                        "BiSync Complete".to_string()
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
                self.last_status_banner = Some(format!("Failed to start: {err}"));
                self.push_log("error", &err, dry_run);
                let schedule_name = failed
                    .as_ref()
                    .and_then(|f| f.schedule_id)
                    .and_then(|sid| self.schedules.iter().find(|j| j.id == sid))
                    .map(|j| j.name.clone());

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
            MountEvent::Started { pid } => {
                if let Some(active) = &mut self.active_mount {
                    active.pid = pid;
                }
                self.push_log("info", "[Mount] Cloud drive connected", false);
                Task::none()
            }
            MountEvent::Log(line) => {
                let level = classify_mount_log_level(&line);
                self.push_log(level, format!("[Mount] {line}"), false);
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
                    "Cloud drive disconnected unexpectedly. Check Logs for details.".to_string()
                };
                let unexpected = !cancelled && exit_code != Some(0);
                if unexpected {
                    self.mount_error = Some(msg.clone());
                }
                self.push_log(
                    if unexpected { "error" } else { "info" },
                    format!("[Mount] {msg}"),
                    false,
                );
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
                job.last_status = Some("Skipped (missed scheduled time)".to_string());
                skipped_names.push(job.name.clone());
            }
        }
        if !skipped_names.is_empty() {
            for name in skipped_names {
                self.push_log(
                    "warn",
                    format!("[Scheduler] '{name}' was skipped because its scheduled time passed while the app was closed or busy."),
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
            track_renames: true,
            resync: job.needs_resync,
            conflict_resolution: job.conflict_resolution,
            excludes: job.active_excludes(),
        };
        let id = job.id;
        self.push_log("info", format!("[Scheduler] Running schedule '{job_name}'"), false);
        self.start_transfer(req, Some(id))
    }

    fn build_job_from_form(&self) -> Result<ScheduledJob, String> {
        let form = &self.bisync_form;
        let excludes = form.active_excludes();
        let test_req = TransferRequest {
            source: form.source.clone(),
            destination: form.destination.clone(),
            mode: TransferMode::BiSync,
            dry_run: false,
            track_renames: true,
            resync: true,
            conflict_resolution: form.conflict_resolution,
            excludes: excludes.clone(),
        };
        test_req.validate().map_err(|e| e.to_string())?;

        let raw_val = form
            .interval_value
            .trim()
            .parse::<u64>()
            .map_err(|_| "Schedule interval must be a positive number.".to_string())?;
        if raw_val == 0 {
            return Err("Schedule interval must be at least 1.".to_string());
        }
        let mins = if form.interval_is_hours {
            raw_val
                .checked_mul(60)
                .ok_or_else(|| "Schedule interval is too large.".to_string())?
        } else {
            raw_val
        };
        let schedule_kind = ScheduleKind::Interval { minutes: mins };

        let now = Utc::now();
        try_compute_next_run(schedule_kind, now)?;

        if let Some(load_err) = &self.schedule_load_error {
            return Err(format!(
                "Cannot save until the schedule file error is resolved: {load_err}"
            ));
        }

        let name = if form.name.trim().is_empty() {
            default_profile_name(&form.source, &form.destination)
        } else {
            form.name.trim().to_string()
        };

        if let Some(edit_id) = form.editing_id {
            if let Some(mut updated) = self.schedules.iter().find(|j| j.id == edit_id).cloned() {
                let paths_changed =
                    updated.source != form.source || updated.destination != form.destination;
                let filters_changed = updated.active_excludes() != excludes;
                let schedule_changed = updated.schedule != schedule_kind;
                updated.name = name;
                updated.source = form.source.clone();
                updated.destination = form.destination.clone();
                updated.mode = TransferMode::BiSync;
                updated.track_renames = true;
                updated.conflict_resolution = form.conflict_resolution;
                updated.ignore_items = form.ignore_items.clone();
                if paths_changed || filters_changed {
                    updated.needs_resync = true;
                }
                updated.schedule = schedule_kind;
                updated.bump_revision();
                if schedule_changed || updated.next_run.is_none() {
                    updated.advance_next_run(now);
                }
                return Ok(updated);
            }
        }

        let mut job = ScheduledJob::try_new(
            name,
            form.source.clone(),
            form.destination.clone(),
            TransferMode::BiSync,
            schedule_kind,
            now,
        )?;
        job.track_renames = true;
        job.conflict_resolution = form.conflict_resolution;
        job.ignore_items = form.ignore_items.clone();
        Ok(job)
    }

    fn upsert_schedule(&mut self, job: ScheduledJob) {
        if let Some(existing) = self.schedules.iter_mut().find(|j| j.id == job.id) {
            *existing = job;
        } else {
            self.schedules.push(job);
        }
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

    fn visible_log_entries(&self) -> Vec<&LogEntry> {
        match self.active_tab {
            Tab::Transfer => monitor_view::filtered_bisync_logs(self),
            Tab::Mount => monitor_view::filtered_mount_logs(self),
            _ => monitor_view::filtered_visible_logs(self),
        }
    }

    fn save_history_task(&mut self) -> Task<Message> {
        self.history_save_seq += 1;
        let seq = self.history_save_seq;
        let logs: Vec<LogEntry> = self.logs.iter().cloned().collect();
        Task::perform(save_history(seq, logs), move |res| {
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
            RemotePickerTarget::TransferSource => self.bisync_form.source.trim(),
            RemotePickerTarget::TransferDest => self.bisync_form.destination.trim(),
            RemotePickerTarget::MountRemote => self.mount_config.remote_path.trim(),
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
            selected_path: None,
            expanded_paths: HashSet::new(),
            loading_branches: HashSet::new(),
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
            picker.selected_path = None;
            picker.expanded_paths.clear();
            picker.loading_branches.clear();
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
            if let Some(evicted) = self.logs.pop_front() {
                self.selected_log_ids.remove(&evicted.id);
                if self.last_selected_log_id == Some(evicted.id) {
                    self.last_selected_log_id = None;
                }
            }
        }
        let mut entry = LogEntry::new(now_hms(), level, message, dry_run);
        entry.id = self.next_log_id;
        self.next_log_id += 1;
        self.logs.push_back(entry);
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

pub fn short_folder_name(path: &str, fallback: &str) -> String {
    let trimmed = path.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return fallback.to_string();
    }
    let after_remote = trimmed
        .split_once(':')
        .map(|(_, rest)| rest.trim_start_matches('/'))
        .filter(|rest| !rest.is_empty())
        .unwrap_or(trimmed);
    after_remote
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(after_remote)
        .to_string()
}

pub fn auto_bisync_title(source: &str, destination: &str) -> String {
    format!(
        "BiSync {} & {}",
        short_folder_name(source, "Folder 1"),
        short_folder_name(destination, "Folder 2"),
    )
}

fn default_profile_name(source: &str, destination: &str) -> String {
    auto_bisync_title(source, destination)
}

fn start_transfer_confirm_modal(
    req: TransferRequest,
    bare_remote_warning: bool,
    action: ConfirmAction,
) -> ConfirmModal {
    let conflict_note = match req.conflict_resolution {
        ConflictResolution::Newer => {
            "and on conflict the older copy is permanently replaced by the newer file"
        }
        ConflictResolution::Path1 => {
            "and on conflict Folder 1 permanently overwrites Folder 2"
        }
        ConflictResolution::Path2 => {
            "and on conflict Folder 2 permanently overwrites Folder 1"
        }
        ConflictResolution::KeepBoth => "and on conflict both versions are kept",
    };
    let awareness_text = if bare_remote_warning {
        format!(
            "I understand this targets the top-level cloud root (modifying or deleting files across my entire drive), mirrors new/updated/deleted files, {conflict_note}."
        )
    } else {
        format!(
            "I understand two-way BiSync mirrors new, updated, and deleted files between Folder 1 and Folder 2, {conflict_note}."
        )
    };
    ConfirmModal {
        title: "Confirm Two-Way BiSync".to_string(),
        summary: "Two-way BiSync will keep Folder 1 and Folder 2 identical in both directions."
            .to_string(),
        awareness_text: awareness_text.to_string(),
        proceed_label: "Yes, Start BiSync".to_string(),
        acknowledged: false,
        request: Some(req),
        bare_remote_warning,
        action,
    }
}

/// Classifies verbose `rclone mount -v` log lines so background VFS cache
/// maintenance stays out of the default `Activity` view while remaining visible
/// under `All (incl. Debug)`.
fn classify_mount_log_level(line: &str) -> &'static str {
    let lower = line.to_ascii_lowercase();
    if lower.contains("vfs cache: cleaned:") {
        "debug"
    } else if lower.contains("error") {
        "error"
    } else if lower.contains("warning") || lower.contains("notice") {
        "warn"
    } else {
        "info"
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum LockCheck {
    Stale,
    ActivePid(String),
}

fn extract_bisync_lock_path(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let marker = "prior lock file found:";
    let idx = lower.find(marker)?;
    let rest = line[idx + marker.len()..].trim();
    let first_line = rest.lines().next()?.trim();
    let trimmed = first_line.trim_matches(|c| c == '"' || c == '\'');
    trimmed
        .ends_with(".lck")
        .then(|| trimmed.to_string())
}

fn inspect_stale_bisync_lock(lock_path: &str) -> Result<LockCheck, ()> {
    let path = std::path::Path::new(lock_path);
    if !lock_path.ends_with(".lck") || !path.is_file() {
        return Err(());
    }
    let content = std::fs::read_to_string(path).map_err(|_| ())?;
    if let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) {
        if let Some(pid) = json.get("PID").and_then(|v| v.as_str()) {
            let pid_trimmed = pid.trim();
            if !pid_trimmed.is_empty() && pid_trimmed.chars().all(|c| c.is_ascii_digit()) {
                let comm_path = format!("/proc/{pid_trimmed}/comm");
                if let Ok(comm) = std::fs::read_to_string(comm_path) {
                    if comm.trim().eq_ignore_ascii_case("rclone") {
                        return Ok(LockCheck::ActivePid(pid_trimmed.to_string()));
                    }
                }
            }
        }
    }
    Ok(LockCheck::Stale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_bisync_lock_path_parses_notice_line() {
        let line = "Failed to bisync: prior lock file found: /home/juangz/.cache/rclone/bisync/home_juangz_Documents..goog_Documents.lck \nTip: ...";
        assert_eq!(
            extract_bisync_lock_path(line).as_deref(),
            Some("/home/juangz/.cache/rclone/bisync/home_juangz_Documents..goog_Documents.lck")
        );
        assert_eq!(extract_bisync_lock_path("normal log line"), None);
    }

    #[test]
    fn start_transfer_confirm_modal_requires_awareness_acknowledgement() {
        let req = TransferRequest {
            source: "/tmp/a".to_string(),
            destination: "goog:Backup".to_string(),
            mode: TransferMode::BiSync,
            dry_run: false,
            track_renames: false,
            resync: false,
            conflict_resolution: ConflictResolution::Newer,
            excludes: Vec::new(),
        };
        let modal = start_transfer_confirm_modal(
            req.clone(),
            false,
            ConfirmAction::StartTransfer {
                request: Box::new(req),
                schedule_id: None,
                save_profile: None,
            },
        );
        assert!(!modal.acknowledged);
        assert!(!modal.awareness_text.is_empty());
    }

    #[test]
    fn classify_mount_log_level_separates_vfs_cache_noise() {
        assert_eq!(
            classify_mount_log_level(
                "2026/11/28 23:45:00 INFO  : vfs cache: cleaned: objects 0 (was 0) in use 0, to upload 0, uploading 0, total size 0 (was 0)"
            ),
            "debug"
        );
        assert_eq!(
            classify_mount_log_level("2026/11/28 23:45:10 ERROR : IO error: permission denied"),
            "error"
        );
        assert_eq!(
            classify_mount_log_level("2026/11/28 23:45:12 NOTICE: cache warming up"),
            "warn"
        );
        assert_eq!(
            classify_mount_log_level("2026/11/28 23:45:15 INFO  : notes.md: Copied (new)"),
            "info"
        );
    }

    #[test]
    fn auto_bisync_title_formats_defaults_and_paths() {
        assert_eq!(auto_bisync_title("", ""), "BiSync Folder 1 & Folder 2");
        assert_eq!(
            auto_bisync_title("/home/juangz/Documents", "goog:Backup"),
            "BiSync Documents & Backup"
        );
        assert_eq!(
            auto_bisync_title("/home/juangz/Projects/", ""),
            "BiSync Projects & Folder 2"
        );
    }
}

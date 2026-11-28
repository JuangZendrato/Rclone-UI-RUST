//! Unified BiSync & Schedules tab: two-way sync form, inline progress/summary,
//! saved BiSync schedules list, Confirm BiSync modal, and Cloud Remote Folder Picker.

use crate::history::RunSummary;
use crate::rclone::browser;
use crate::rclone::command::{mode_plain_english_hint, TransferMode, TransferRequest};
use crate::ui::app::{
    format_bytes, format_eta, ActiveTransfer, App, ConfirmModal, Message, RemotePickerModal,
    RemotePickerTarget, Tab,
};
use crate::ui::theme;
use chrono::Local;
use iced::widget::{
    button, checkbox, column, container, progress_bar, row, rule, scrollable, text, text_input,
};
use iced::{Alignment, Color, Element, Length};

pub fn view(app: &App) -> Element<'_, Message> {
    let form = &app.bisync_form;
    let is_editing = form.editing_id.is_some();

    let source_row = row![
        text("Folder 1:").width(120).size(14),
        text_input("e.g. /home/user/Documents or gdrive:Backup", &form.source)
            .on_input(Message::SourceChanged)
            .padding(8)
            .width(Length::Fill),
        theme::with_tooltip(
            button(text("Local Folder").size(13))
                .on_press(Message::PickSourceFolder)
                .style(theme::button_secondary)
                .padding([8, 12]),
            "Choose a folder on this computer.",
        ),
        theme::with_tooltip(
            button(text("Cloud Remote").size(13))
                .on_press(Message::OpenRemotePicker(RemotePickerTarget::TransferSource))
                .style(theme::button_secondary)
                .padding([8, 12]),
            "Choose a folder on your cloud storage (e.g. Google Drive).",
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let dest_row = row![
        text("Folder 2:").width(120).size(14),
        text_input("e.g. gdrive:Backup/Documents", &form.destination)
            .on_input(Message::DestinationChanged)
            .padding(8)
            .width(Length::Fill),
        theme::with_tooltip(
            button(text("Local Folder").size(13))
                .on_press(Message::PickDestinationFolder)
                .style(theme::button_secondary)
                .padding([8, 12]),
            "Choose a destination folder on this computer.",
        ),
        theme::with_tooltip(
            button(text("Cloud Remote").size(13))
                .on_press(Message::OpenRemotePicker(RemotePickerTarget::TransferDest))
                .style(theme::button_secondary)
                .padding([8, 12]),
            "Choose or create a folder on your cloud storage.",
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let name_row = row![
        text("Name:").width(120).size(14),
        text_input("Optional (auto-named from folders if blank)", &form.name)
            .on_input(Message::FormNameChanged)
            .padding(8)
            .width(Length::Fill),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let cadence_row: Element<'_, Message> = if form.is_daily {
        row![
            text("Schedule:").width(120).size(14),
            theme::with_tooltip(
                button(text("Interval").size(12))
                    .on_press(Message::FormKindChanged(false))
                    .style(theme::button_secondary)
                    .padding([6, 10]),
                "Repeat automatically every N minutes while the app is open.",
            ),
            theme::with_tooltip(
                button(text("Daily").size(12))
                    .on_press(Message::FormKindChanged(true))
                    .style(theme::button_primary)
                    .padding([6, 10]),
                "Run once per day at a chosen local time.",
            ),
            text("at").size(13).color(theme::TEXT_MUTED),
            text_input("22", &form.daily_hour)
                .on_input(Message::FormHourChanged)
                .width(48)
                .padding(6),
            text(":").size(14),
            text_input("00", &form.daily_minute)
                .on_input(Message::FormMinuteChanged)
                .width(48)
                .padding(6),
            text("(24-hour local time)").size(12).color(theme::TEXT_MUTED),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    } else {
        row![
            text("Schedule:").width(120).size(14),
            theme::with_tooltip(
                button(text("Interval").size(12))
                    .on_press(Message::FormKindChanged(false))
                    .style(theme::button_primary)
                    .padding([6, 10]),
                "Repeat automatically every N minutes while the app is open.",
            ),
            theme::with_tooltip(
                button(text("Daily").size(12))
                    .on_press(Message::FormKindChanged(true))
                    .style(theme::button_secondary)
                    .padding([6, 10]),
                "Run once per day at a chosen local time.",
            ),
            text("Every").size(13).color(theme::TEXT_MUTED),
            text_input("60", &form.interval_minutes)
                .on_input(Message::FormIntervalChanged)
                .width(72)
                .padding(6),
            text("minutes").size(13).color(theme::TEXT_MUTED),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    };

    let options_row = row![
        iced::widget::Space::with_width(128),
        column![
            theme::with_tooltip(
                checkbox("Keep newer file if both sides changed", form.resolve_newer_conflict)
                    .on_toggle(Message::ToggleResolveNewer)
                    .size(16)
                    .text_size(13),
                "If a file is edited on both sides, the newer version is kept and replaces the older one cleanly.",
            ),
            theme::with_tooltip(
                checkbox("Detect renamed or moved files", form.track_renames)
                    .on_toggle(Message::ToggleTrackRenames)
                    .size(16)
                    .text_size(13),
                "Renames or moves matching files in the cloud instead of deleting and re-uploading them.",
            ),
        ]
        .spacing(6),
    ];

    let needs_resync = form
        .editing_id
        .and_then(|id| app.schedules.iter().find(|j| j.id == id))
        .is_none_or(|j| {
            j.needs_resync || j.source != form.source || j.destination != form.destination
        });

    let preview_req = TransferRequest {
        source: form.source.clone(),
        destination: form.destination.clone(),
        mode: TransferMode::BiSync,
        dry_run: false,
        track_renames: form.track_renames,
        resync: needs_resync,
        resolve_newer_conflict: form.resolve_newer_conflict,
    };
    let is_valid = preview_req.validate().is_ok();
    let is_busy = app.active_transfer.is_some();
    let can_start = is_valid && !is_busy;
    let can_swap = !is_busy && (!form.source.trim().is_empty() || !form.destination.trim().is_empty());

    let toggle_label = if app.show_raw_command {
        "Hide Command"
    } else {
        "Show Command"
    };
    let mut summary_col = column![
        row![
            text(mode_plain_english_hint(TransferMode::BiSync))
                .size(13)
                .color(theme::TEXT_MUTED)
                .width(Length::Fill),
            theme::with_tooltip(
                button(text(toggle_label).size(12))
                    .on_press(Message::ToggleRawCommand)
                    .style(theme::button_secondary)
                    .padding([4, 10]),
                "Show or hide the exact rclone command that will run.",
            ),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    ]
    .spacing(6);

    if app.show_raw_command {
        summary_col = summary_col.push(
            text(preview_req.preview_string())
                .size(12)
                .font(iced::Font::MONOSPACE)
                .color(theme::TEXT_PRIMARY),
        );
    }

    let summary_box = container(summary_col)
        .padding(12)
        .width(Length::Fill)
        .style(theme::subtle_box_style);

    let dry_run_btn = theme::with_tooltip(
        button(text("Test Run").size(14))
            .on_press_maybe(can_start.then_some(Message::RequestDryRun))
            .style(theme::button_secondary)
            .padding([10, 18]),
        "Preview which files will be synced without saving a schedule or modifying any files.",
    );

    let run_label = if is_editing { "Save & Run" } else { "Run & Save" };
    let run_btn = theme::with_tooltip(
        button(text(run_label).size(14))
            .on_press_maybe(can_start.then_some(Message::RequestRunAndSave))
            .style(theme::button_primary)
            .padding([10, 18]),
        "Save this BiSync pair as an active schedule and start syncing now.",
    );

    let swap_btn = theme::with_tooltip(
        button(text("Swap Folders").size(13))
            .on_press_maybe(can_swap.then_some(Message::SwapPaths))
            .style(theme::button_secondary)
            .padding([10, 14]),
        "Swap Folder 1 and Folder 2.",
    );

    let mut action_row = row![dry_run_btn, run_btn].spacing(10).align_y(Alignment::Center);
    if is_editing {
        action_row = action_row
            .push(
                theme::with_tooltip(
                    button(text("Save Only").size(13))
                        .on_press_maybe(is_valid.then_some(Message::SaveProfileOnly))
                        .style(theme::button_secondary)
                        .padding([10, 14]),
                    "Save your edits without running BiSync immediately.",
                ),
            )
            .push(
                button(text("Cancel Edit").size(13))
                    .on_press(Message::CancelEditProfile)
                    .style(theme::button_secondary)
                    .padding([10, 14]),
            );
    }
    action_row = action_row.push(swap_btn);
    if !is_valid {
        action_row = action_row.push(
            text("Select both Folder 1 and Folder 2 to continue.")
                .size(12)
                .color(theme::TEXT_MUTED),
        );
    }

    let form_title = if is_editing {
        "Edit BiSync Schedule"
    } else {
        "Two-Way BiSync"
    };

    let mut form_col = column![
        source_row,
        dest_row,
        name_row,
        cadence_row,
        options_row,
        summary_box,
        action_row,
    ]
    .spacing(12);

    if let Some(err) = &form.error {
        form_col = form_col.push(
            container(text(err).size(13))
                .padding(10)
                .width(Length::Fill)
                .style(theme::error_box_style),
        );
    }

    let form_card = container(form_col)
        .padding(16)
        .width(Length::Fill)
        .style(theme::card_style);

    let mut content = column![text(form_title).size(20), form_card].spacing(14);

    if let Some(err) = app.transfer_error.as_ref().or(app.scheduler_status.as_ref()) {
        content = content.push(
            container(text(err).size(13))
                .padding(10)
                .width(Length::Fill)
                .style(theme::error_box_style),
        );
    }

    if let Some(active) = &app.active_transfer {
        content = content.push(view_inline_progress(active));
    } else if let Some(summary) = &app.last_run_summary {
        content = content.push(view_inline_summary(summary));
    }

    content = content.push(view_saved_schedules(app));

    scrollable(container(content).padding([4, 16]).width(Length::Fill))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn view_saved_schedules(app: &App) -> Element<'_, Message> {
    let mut section = column![
        text("Saved BiSync Schedules").size(17),
        text("Saved pairs sync automatically while the app is running (including in the system tray).")
            .size(12)
            .color(theme::TEXT_MUTED),
    ]
    .spacing(8);

    if app.schedules.is_empty() {
        section = section.push(
            container(
                text("No saved BiSync pairs yet. Choose Folder 1 and Folder 2 above and click 'Run & Save'.")
                    .size(13)
                    .color(theme::TEXT_MUTED),
            )
            .padding(14)
            .width(Length::Fill)
            .style(theme::subtle_box_style),
        );
    } else {
        for job in &app.schedules {
            let next_str = job
                .next_run
                .map(|dt| dt.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string())
                .unwrap_or_else(|| "-".to_string());
            let last_str = job.last_status.as_deref().unwrap_or("Never run");
            let state_label = if job.enabled { "Active" } else { "Paused" };
            let state_color = if job.enabled {
                theme::ACCENT_SUCCESS
            } else {
                theme::TEXT_MUTED
            };

            let card = container(
                column![
                    row![
                        text(&job.name).size(15),
                        container(text(state_label).size(11).color(state_color))
                            .padding([2, 8])
                            .style(theme::badge_style),
                        iced::widget::horizontal_space(),
                        text(job.schedule.label()).size(12).color(theme::ACCENT_PRIMARY),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    text(format!("{}  <->  {}", job.source, job.destination))
                        .size(12)
                        .font(iced::Font::MONOSPACE)
                        .color(theme::TEXT_MUTED),
                    text(format!("Next run: {next_str}  |  Last: {last_str}"))
                        .size(12)
                        .color(theme::TEXT_MUTED),
                    row![
                        theme::with_tooltip(
                            button(text("Test Run").size(12))
                                .on_press_maybe(
                                    app.active_transfer
                                        .is_none()
                                        .then_some(Message::TestRunSchedule(job.id))
                                )
                                .style(theme::button_secondary)
                                .padding([5, 10]),
                            "Preview changes for this pair without modifying any files.",
                        ),
                        theme::with_tooltip(
                            button(text("Run Now").size(12))
                                .on_press_maybe(
                                    app.active_transfer
                                        .is_none()
                                        .then_some(Message::RunScheduleNow(job.id))
                                )
                                .style(theme::button_primary)
                                .padding([5, 10]),
                            "Run two-way BiSync for this pair immediately.",
                        ),
                        theme::with_tooltip(
                            button(text(if job.enabled { "Pause" } else { "Enable" }).size(12))
                                .on_press(Message::ToggleSchedule(job.id))
                                .style(theme::button_secondary)
                                .padding([5, 10]),
                            "Pause or resume automatic runs for this schedule.",
                        ),
                        theme::with_tooltip(
                            button(text("Edit").size(12))
                                .on_press(Message::EditSchedule(job.id))
                                .style(theme::button_secondary)
                                .padding([5, 10]),
                            "Load this pair into the form above to change folders or schedule.",
                        ),
                        theme::with_tooltip(
                            button(text("Delete").size(12))
                                .on_press(Message::DeleteSchedule(job.id))
                                .style(theme::button_danger)
                                .padding([5, 10]),
                            "Remove this saved BiSync schedule.",
                        ),
                    ]
                    .spacing(8),
                ]
                .spacing(6),
            )
            .padding(12)
            .width(Length::Fill)
            .style(theme::card_style);

            section = section.push(card);
        }
    }

    section.into()
}

fn view_inline_progress(active: &ActiveTransfer) -> Element<'_, Message> {
    let s = &active.stats;
    let pct = if s.total_bytes > 0 {
        (s.bytes as f32 / s.total_bytes as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let heading = if active.dry_run {
        "Running Test Preview (no files will be modified)..."
    } else {
        "BiSyncing files..."
    };

    let mut box_col = column![
        row![
            text(heading).size(14).color(theme::ACCENT_PRIMARY),
            iced::widget::horizontal_space(),
            theme::with_tooltip(
                button(text("View Full Logs").size(12))
                    .on_press(Message::SelectTab(Tab::Monitor))
                    .style(theme::button_secondary)
                    .padding([4, 10]),
                "Open the Activity & Logs tab for full details.",
            ),
            theme::with_tooltip(
                button(text("Stop").size(12))
                    .on_press(Message::StopActiveTransfer)
                    .style(theme::button_danger)
                    .padding([4, 12]),
                "Safely stop the current transfer.",
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        progress_bar(0.0..=1.0, pct),
        text(format!(
            "{} / {} ({:.1}%) | Speed: {}/s | Time left: {} | Files: {}/{} | Errors: {}",
            format_bytes(s.bytes),
            format_bytes(s.total_bytes),
            pct * 100.0,
            format_bytes(s.speed as u64),
            format_eta(s.eta),
            s.transfers,
            s.total_transfers,
            s.errors
        ))
        .size(12)
        .font(iced::Font::MONOSPACE),
    ]
    .spacing(8);

    if let Some(first) = s.transferring.first() {
        box_col = box_col.push(
            text(format!("Current file: {} ({}%)", first.name, first.percentage))
                .size(12)
                .font(iced::Font::MONOSPACE)
                .color(theme::TEXT_MUTED),
        );
    }

    container(box_col)
        .padding(14)
        .width(Length::Fill)
        .style(theme::card_style)
        .into()
}

fn view_inline_summary(summary: &RunSummary) -> Element<'_, Message> {
    let title_color = if summary.success {
        theme::ACCENT_SUCCESS
    } else if summary.cancelled {
        theme::ACCENT_WARNING
    } else {
        theme::ACCENT_DANGER
    };
    let tag = if summary.dry_run { " [Test Run]" } else { "" };
    let prefix = summary
        .schedule_name
        .as_ref()
        .map(|n| format!("Schedule '{n}' — "))
        .unwrap_or_default();

    let mut col = column![
        row![
            text(format!("{prefix}{}{tag}", summary.headline))
                .size(14)
                .color(title_color),
            iced::widget::horizontal_space(),
            theme::with_tooltip(
                button(text("View Full Logs").size(12))
                    .on_press(Message::SelectTab(Tab::Monitor))
                    .style(theme::button_secondary)
                    .padding([4, 10]),
                "Open the Activity & Logs tab for full details.",
            ),
            theme::with_tooltip(
                button(text("Dismiss").size(12))
                    .on_press(Message::DismissRunSummary)
                    .style(theme::button_secondary)
                    .padding([4, 10]),
                "Hide this summary card.",
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(6);

    if summary.highlights.is_empty() {
        col = col.push(
            text("No file changes or errors were reported.")
                .size(12)
                .color(theme::TEXT_MUTED),
        );
    } else {
        for item in &summary.highlights {
            col = col.push(
                text(format!("• {item}"))
                    .size(12)
                    .font(iced::Font::MONOSPACE)
                    .color(theme::TEXT_MUTED),
            );
        }
    }

    container(col)
        .padding(14)
        .width(Length::Fill)
        .style(theme::card_style)
        .into()
}

pub fn view_confirm_modal(modal: &ConfirmModal, show_command: bool) -> Element<'_, Message> {
    let mut card = column![
        text("Confirm BiSync").size(20),
        text("Two-way BiSync will keep Folder 1 and Folder 2 identical. New, updated, and deleted files will be mirrored in both directions.")
            .size(14),
        container(
            column![
                row![
                    text("Folder 1:").width(100).size(13).color(theme::TEXT_MUTED),
                    text(&modal.request.source)
                        .size(13)
                        .font(iced::Font::MONOSPACE),
                ]
                .spacing(8),
                row![
                    text("Folder 2:").width(100).size(13).color(theme::TEXT_MUTED),
                    text(&modal.request.destination)
                        .size(13)
                        .font(iced::Font::MONOSPACE),
                ]
                .spacing(8),
            ]
            .spacing(6),
        )
        .padding(12)
        .width(Length::Fill)
        .style(theme::subtle_box_style),
    ]
    .spacing(12);

    if modal.bare_remote_warning {
        card = card.push(
            container(
                text("Warning: You selected the top-level root of your cloud drive (e.g. 'gdrive:'). BiSyncing here may modify or delete files across your entire cloud drive.")
                    .size(13),
            )
            .padding(12)
            .width(Length::Fill)
            .style(theme::error_box_style),
        );
    }

    card = card.push(
        row![
            button(text(if show_command { "Hide Command" } else { "Show Command" }).size(12))
                .on_press(Message::ToggleConfirmCommand)
                .style(theme::button_secondary)
                .padding([5, 10]),
        ],
    );

    if show_command {
        card = card.push(
            container(
                text(modal.request.preview_string())
                    .size(12)
                    .font(iced::Font::MONOSPACE),
            )
            .padding(10)
            .width(Length::Fill)
            .style(theme::subtle_box_style),
        );
    }

    card = card.push(
        row![
            button(text("Cancel").size(14))
                .on_press(Message::ConfirmModalCancel)
                .style(theme::button_secondary)
                .padding([10, 18]),
            button(text("Yes, Start BiSync").size(14))
                .on_press(Message::ConfirmModalProceed)
                .style(theme::button_danger)
                .padding([10, 18]),
        ]
        .spacing(12),
    );

    container(
        container(card)
            .padding(24)
            .max_width(720)
            .style(theme::card_style),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .center_x(Length::Fill)
    .center_y(Length::Fill)
    .into()
}

pub fn view_remote_picker_modal<'a>(
    app: &'a App,
    picker: &'a RemotePickerModal,
) -> Element<'a, Message> {
    let mut remote_row = row![text("Cloud accounts:").size(13).color(theme::TEXT_MUTED)].spacing(8);
    if app.remotes_loading && app.remotes.is_empty() {
        remote_row = remote_row.push(text("Loading cloud accounts...").size(13));
    } else if app.remotes.is_empty() {
        remote_row = remote_row.push(
            text("No cloud accounts found. Add one in a terminal with 'rclone config', then refresh.")
                .size(13)
                .color(Color::from_rgb(1.0, 0.72, 0.72)),
        );
    } else {
        for r in &app.remotes {
            let is_sel = picker.selected_remote.as_deref() == Some(r.as_str());
            let btn = button(text(format!("Cloud: {r}:")).size(12))
                .on_press(Message::RemotePickerSelectRemote(r.clone()))
                .padding([6, 10]);
            remote_row = remote_row.push(if is_sel {
                btn.style(theme::button_primary)
            } else {
                btn.style(theme::button_secondary)
            });
        }
    }

    let can_up = !picker.current_path.is_empty()
        && browser::parent_path(&picker.current_path).is_some();
    let nav_row = row![
        button(text("Up").size(12))
            .on_press_maybe(can_up.then_some(Message::RemotePickerUp))
            .style(theme::button_secondary)
            .padding([6, 12]),
        container(
            text(if picker.current_path.is_empty() {
                "No cloud account selected"
            } else {
                &picker.current_path
            })
            .size(13)
            .font(iced::Font::MONOSPACE),
        )
        .padding([6, 10])
        .width(Length::Fill)
        .style(theme::subtle_box_style),
        button(text("Refresh").size(12))
            .on_press_maybe((!picker.current_path.is_empty()).then_some(Message::RemotePickerRefresh))
            .style(theme::button_secondary)
            .padding([6, 12]),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let folder_list: Element<'a, Message> = if picker.loading {
        container(text("Loading folders...").size(13).color(theme::TEXT_MUTED))
            .padding(16)
            .into()
    } else if let Some(err) = &picker.error {
        container(text(format!("Failed to load: {err}")).size(13))
            .padding(12)
            .width(Length::Fill)
            .style(theme::error_box_style)
            .into()
    } else if let Some(entries) = app.browser_cache.get(&picker.current_path) {
        let dirs: Vec<_> = entries.iter().filter(|e| e.is_dir).collect();
        if dirs.is_empty() {
            container(
                text("No subfolders here. You can select this folder or type a new subfolder name below.")
                    .size(13)
                    .color(theme::TEXT_MUTED),
            )
            .padding(16)
            .into()
        } else {
            let mut col = column![].spacing(4);
            for dir in dirs {
                let next_path = browser::join_path(&picker.current_path, &dir.name);
                col = col.push(
                    button(text(format!("Folder: {}", dir.name)).size(13))
                        .on_press(Message::RemotePickerNavigate(next_path))
                        .style(theme::button_secondary)
                        .width(Length::Fill)
                        .padding([6, 10]),
                );
            }
            scrollable(container(col).padding([4, 14]))
                .height(Length::Fixed(240.0))
                .width(Length::Fill)
                .into()
        }
    } else {
        container(text("Select a cloud account above.").size(13).color(theme::TEXT_MUTED))
            .padding(16)
            .into()
    };

    let subfolder_row = row![
        text("New subfolder (optional):").size(13),
        text_input("Optional: type a new folder name to create during BiSync", &picker.new_subfolder_name)
            .on_input(Message::RemotePickerNewFolderChanged)
            .padding(7)
            .width(Length::Fill),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let can_confirm = picker.selected_remote.is_some() && !picker.current_path.is_empty();
    let preview_target = if can_confirm {
        browser::join_remote_picker_path(&picker.current_path, &picker.new_subfolder_name)
    } else {
        "-".to_string()
    };

    let card = column![
        text("Select Cloud Folder").size(18),
        remote_row,
        nav_row,
        container(folder_list)
            .width(Length::Fill)
            .style(theme::subtle_box_style),
        subfolder_row,
        text(format!("Selected path: {preview_target}"))
            .size(12)
            .font(iced::Font::MONOSPACE)
            .color(theme::TEXT_MUTED),
        rule::Rule::horizontal(1),
        row![
            button(text("Cancel").size(13))
                .on_press(Message::RemotePickerCancel)
                .style(theme::button_secondary)
                .padding([8, 16]),
            button(text("Select This Folder").size(13))
                .on_press_maybe(can_confirm.then_some(Message::RemotePickerConfirm))
                .style(theme::button_primary)
                .padding([8, 16]),
        ]
        .spacing(10),
    ]
    .spacing(12);

    container(
        container(card)
            .padding(20)
            .max_width(760)
            .style(theme::card_style),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .center_x(Length::Fill)
    .center_y(Length::Fill)
    .into()
}

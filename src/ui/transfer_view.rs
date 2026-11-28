//! Tab 1: Minimalist English Transfer view, inline live progress/summary,
//! destructive confirmation modal, and inline Cloud Remote Folder Picker modal.

use crate::rclone::browser;
use crate::rclone::command::{mode_plain_english_hint, TransferMode, TransferRequest};
use crate::ui::app::{
    format_bytes, format_eta, App, ConfirmAction, ConfirmModal, Message, RemotePickerModal,
    RemotePickerTarget, Tab,
};
use crate::ui::theme;
use iced::widget::{
    button, checkbox, column, container, progress_bar, row, rule, scrollable, text, text_input,
};
use iced::{Alignment, Color, Element, Length};

pub fn view(app: &App) -> Element<'_, Message> {
    let source_row = row![
        text("Source:").width(110).size(14),
        text_input("e.g. /home/user/Documents or goog:Backup", &app.source_input)
            .on_input(Message::SourceChanged)
            .padding(8)
            .width(Length::Fill),
        button(text("Local Folder").size(13))
            .on_press(Message::PickSourceFolder)
            .style(theme::button_secondary)
            .padding([8, 12]),
        button(text("Cloud Remote").size(13))
            .on_press(Message::OpenRemotePicker(RemotePickerTarget::TransferSource))
            .style(theme::button_secondary)
            .padding([8, 12]),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let dest_row = row![
        text("Destination:").width(110).size(14),
        text_input("e.g. goog:Backup/Documents", &app.destination_input)
            .on_input(Message::DestinationChanged)
            .padding(8)
            .width(Length::Fill),
        button(text("Local Folder").size(13))
            .on_press(Message::PickDestinationFolder)
            .style(theme::button_secondary)
            .padding([8, 12]),
        button(text("Cloud Remote").size(13))
            .on_press(Message::OpenRemotePicker(RemotePickerTarget::TransferDest))
            .style(theme::button_secondary)
            .padding([8, 12]),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mode_btn = |mode: TransferMode| {
        let selected = app.mode == mode;
        let btn = button(text(mode.label()).size(13))
            .on_press(Message::ModeSelected(mode))
            .padding([8, 14]);
        if selected {
            if mode.is_destructive() {
                btn.style(theme::button_danger)
            } else {
                btn.style(theme::button_primary)
            }
        } else {
            btn.style(theme::button_secondary)
        }
    };

    let mode_row = row![
        text("Mode:").width(110).size(14),
        mode_btn(TransferMode::Copy),
        mode_btn(TransferMode::Move),
        mode_btn(TransferMode::Sync),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let preview_req = TransferRequest {
        source: app.source_input.clone(),
        destination: app.destination_input.clone(),
        mode: app.mode,
        dry_run: false,
        track_renames: app.track_renames,
    };
    let is_valid = preview_req.validate().is_ok();
    let is_busy = app.active_transfer.is_some();
    let can_start = is_valid && !is_busy;
    let can_swap = !is_busy
        && (!app.source_input.trim().is_empty() || !app.destination_input.trim().is_empty());

    let swap_row = row![
        iced::widget::Space::with_width(118),
        button(text("Swap Source <-> Destination").size(12))
            .on_press_maybe(can_swap.then_some(Message::SwapPaths))
            .style(theme::button_secondary)
            .padding([5, 12]),
    ]
    .align_y(Alignment::Center);

    let toggle_label = if app.show_raw_command {
        "Hide Command"
    } else {
        "Show Command"
    };
    let mut summary_col = column![
        row![
            text(mode_plain_english_hint(app.mode))
                .size(13)
                .color(theme::TEXT_MUTED)
                .width(Length::Fill),
            button(text(toggle_label).size(12))
                .on_press(Message::ToggleRawCommand)
                .style(theme::button_secondary)
                .padding([4, 10]),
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

    let dry_run_btn = button(text("Test (Dry-Run)").size(14))
        .on_press_maybe(can_start.then_some(Message::RequestDryRun))
        .style(theme::button_secondary)
        .padding([10, 18]);

    let run_btn = button(text("Run Now").size(14))
        .on_press_maybe(can_start.then_some(Message::RequestRun))
        .style(if app.mode.is_destructive() {
            theme::button_danger
        } else {
            theme::button_primary
        })
        .padding([10, 18]);

    let mut action_row = row![dry_run_btn, run_btn]
        .spacing(12)
        .align_y(Alignment::Center);
    if !is_valid {
        action_row = action_row.push(
            text("Choose both a Source and Destination to enable actions.")
                .size(12)
                .color(theme::TEXT_MUTED),
        );
    }

    let mut content = column![
        text("Transfer & Sync").size(20),
        source_row,
        swap_row,
        dest_row,
        mode_row,
    ]
    .spacing(12);

    if app.mode == TransferMode::Sync {
        content = content.push(
            row![
                iced::widget::Space::with_width(118),
                column![
                    checkbox("Detect renamed files (--track-renames)", app.track_renames)
                        .on_toggle(Message::ToggleTrackRenames)
                        .size(16)
                        .text_size(13),
                    text("Renames moved or renamed files on the cloud instead of re-uploading them.")
                        .size(12)
                        .color(theme::TEXT_MUTED),
                ]
                .spacing(3),
            ],
        );
    }

    content = content.push(summary_box).push(action_row);

    if let Some(err) = &app.transfer_error {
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

    scrollable(container(content).padding([4, 16]).width(Length::Fill))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn view_inline_progress(active: &crate::ui::app::ActiveTransfer) -> Element<'_, Message> {
    let s = &active.stats;
    let pct = if s.total_bytes > 0 {
        (s.bytes as f32 / s.total_bytes as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let heading = if active.dry_run {
        "Running Dry-Run (Simulation — no files will be modified)..."
    } else {
        "Transferring files..."
    };

    let mut box_col = column![
        row![
            text(heading).size(14).color(theme::ACCENT_PRIMARY),
            iced::widget::horizontal_space(),
            button(text("View Full Logs").size(12))
                .on_press(Message::SelectTab(Tab::Monitor))
                .style(theme::button_secondary)
                .padding([4, 10]),
            button(text("Stop").size(12))
                .on_press(Message::StopActiveTransfer)
                .style(theme::button_danger)
                .padding([4, 12]),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        progress_bar(0.0..=1.0, pct),
        text(format!(
            "PID {} | {} / {} ({:.1}%) | Speed: {}/s | ETA: {} | Files: {}/{} | Errors: {}",
            active.pid,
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

fn view_inline_summary(summary: &crate::history::RunSummary) -> Element<'_, Message> {
    let title_color = if summary.success {
        theme::ACCENT_SUCCESS
    } else if summary.cancelled {
        theme::ACCENT_WARNING
    } else {
        theme::ACCENT_DANGER
    };
    let tag = if summary.dry_run { " [DRY-RUN]" } else { "" };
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
            button(text("View Full Logs").size(12))
                .on_press(Message::SelectTab(Tab::Monitor))
                .style(theme::button_secondary)
                .padding([4, 10]),
            button(text("Dismiss").size(12))
                .on_press(Message::DismissRunSummary)
                .style(theme::button_secondary)
                .padding([4, 10]),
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

pub fn view_confirm_modal(modal: &ConfirmModal) -> Element<'_, Message> {
    let (title, proceed_label) = match &modal.action {
        ConfirmAction::StartTransfer { .. } => ("Confirm Destructive Operation", "Yes, Run Now"),
        ConfirmAction::SaveSchedule { .. } => ("Confirm Destructive Schedule", "Save Schedule"),
    };

    let mode_warning = match modal.request.mode {
        TransferMode::Move => {
            "Move will transfer files to Destination and DELETE the originals from Source."
        }
        TransferMode::Sync => {
            "Sync will mirror Source to Destination and DELETE extra files in Destination."
        }
        TransferMode::Copy => "",
    };

    let mut card = column![
        text(title).size(20),
        text(mode_warning).size(14),
        text("Command to be executed:").size(12).color(theme::TEXT_MUTED),
        container(
            text(modal.request.preview_string())
                .size(13)
                .font(iced::Font::MONOSPACE)
        )
        .padding(10)
        .width(Length::Fill)
        .style(theme::subtle_box_style),
    ]
    .spacing(12);

    if modal.bare_remote_warning {
        let root_warn = match modal.request.mode {
            TransferMode::Move => {
                "WARNING: Source is a bare remote root (e.g. 'goog:')! Move will transfer and DELETE all files from the root of that cloud drive."
            }
            _ => {
                "WARNING: Destination is a bare remote root (e.g. 'goog:')! Sync can delete existing files at the root of your cloud drive."
            }
        };
        card = card.push(
            container(text(root_warn).size(13))
                .padding(12)
                .width(Length::Fill)
                .style(theme::error_box_style),
        );
    }

    card = card.push(
        row![
            button(text("Cancel").size(14))
                .on_press(Message::ConfirmModalCancel)
                .style(theme::button_secondary)
                .padding([10, 18]),
            button(text(proceed_label).size(14))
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
    let mut remote_row = row![text("Remotes:").size(13).color(theme::TEXT_MUTED)].spacing(8);
    if app.remotes_loading && app.remotes.is_empty() {
        remote_row = remote_row.push(text("Loading remotes...").size(13));
    } else if app.remotes.is_empty() {
        remote_row = remote_row.push(
            text("No rclone remotes found. Configure one with 'rclone config'.")
                .size(13)
                .color(Color::from_rgb(1.0, 0.72, 0.72)),
        );
    } else {
        for r in &app.remotes {
            let is_sel = picker.selected_remote.as_deref() == Some(r.as_str());
            let btn = button(text(format!("[CLOUD] {r}:")).size(12))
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
                "No remote selected"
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
                    button(text(format!("[DIR] {}", dir.name)).size(13))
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
        container(text("Select a cloud remote above.").size(13).color(theme::TEXT_MUTED))
            .padding(16)
            .into()
    };

    let subfolder_row = row![
        text("New subfolder (optional):").size(13),
        text_input("e.g. Backups/2026", &picker.new_subfolder_name)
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
        text("Select Cloud Remote Folder").size(18),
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

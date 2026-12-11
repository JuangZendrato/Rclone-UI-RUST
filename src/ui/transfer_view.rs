//! Unified BiSync & Schedules tab: compact two-way setup form, Save -> Test Run -> BiSync
//! pipeline bar with 4-line DRY log preview, saved BiSync schedules list, Confirm BiSync modal,
//! and Cloud Remote Folder Picker.

use crate::rclone::browser;
use crate::rclone::command::ConflictResolution;
use crate::ui::app::{
    auto_bisync_title, format_bytes, format_eta, ActiveTransfer, App, BiSyncDropdown, BiSyncForm,
    ConfirmModal, Message, RemotePickerModal, RemotePickerTarget, SavePipelineStage,
};
use crate::ui::dropdown::AnchoredDropdown;
use crate::ui::{browser_view, monitor_view, theme};
use chrono::Local;
use iced::widget::{
    button, checkbox, column, container, progress_bar, row, rule, scrollable, svg, text, text_input,
};
use iced::{Alignment, Background, Border, Color, Element, Length};

use theme::{CLOUD_SVG, FOLDER_SVG};
const SWAP_SVG: &[u8] = include_bytes!("../../assets/swap.svg");
const CHEVRON_SVG: &[u8] = include_bytes!("../../assets/chevron_down.svg");
const CHECK_SVG: &[u8] = include_bytes!("../../assets/check.svg");
const ARROW_LR_SVG: &[u8] = include_bytes!("../../assets/arrow_left_right.svg");

pub fn view(app: &App) -> Element<'_, Message> {
    let is_editing = app.bisync_form.editing_id.is_some();

    let mut content = column![].spacing(14);
    if !is_editing {
        let form_card = container(
            container(view_bisync_form_body(app, &app.bisync_form, false))
                .padding(16)
                .max_width(820)
                .width(Length::Fill)
                .style(theme::card_style),
        )
        .width(Length::Fill)
        .center_x(Length::Fill);

        content = content.push(form_card);
        content = content.push(
            container(monitor_view::view_bisync_dry_log(app))
                .padding(12)
                .width(Length::Fill)
                .style(theme::card_style),
        );
    }

    if let Some(err) = app.transfer_error.as_ref().or(app.scheduler_status.as_ref()) {
        content = content.push(
            container(text(err).size(13))
                .padding(10)
                .width(Length::Fill)
                .style(theme::error_box_style),
        );
    }

    content = content.push(view_saved_schedules(app));

    let body = container(content).padding([4, 16]).width(Length::Fill);

    scrollable(body)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn path_bar_with_icons<'a>(
    placeholder: &'static str,
    value: &'a str,
    locked: bool,
    on_input: fn(String) -> Message,
    on_local: Message,
    on_cloud: Message,
) -> Element<'a, Message> {
    let input = text_input(placeholder, value)
        .on_input_maybe((!locked).then_some(on_input))
        .padding([8, 10])
        .width(Length::Fill)
        .style(|_t, status| text_input::Style {
            background: Background::Color(Color::TRANSPARENT),
            border: Border::default(),
            icon: theme::TEXT_MUTED,
            placeholder: theme::TEXT_MUTED,
            value: if matches!(status, text_input::Status::Disabled) {
                theme::TEXT_MUTED
            } else {
                theme::TEXT_PRIMARY
            },
            selection: theme::ACCENT_PRIMARY,
        });

    let folder_btn = theme::with_tooltip(
        button(theme::icon_svg(FOLDER_SVG, 16.0, locked))
            .on_press_maybe((!locked).then_some(on_local))
            .style(theme::icon_button)
            .padding([6, 8]),
        if locked {
            "Locked while BiSync is running."
        } else {
            "Choose a local folder on this computer."
        },
    );

    let cloud_btn = theme::with_tooltip(
        button(theme::icon_svg(CLOUD_SVG, 16.0, locked))
            .on_press_maybe((!locked).then_some(on_cloud))
            .style(theme::icon_button)
            .padding([6, 8]),
        if locked {
            "Locked while BiSync is running."
        } else {
            "Choose a cloud folder (e.g. Google Drive)."
        },
    );

    container(
        row![input, folder_btn, cloud_btn]
            .spacing(4)
            .align_y(Alignment::Center),
    )
    .padding([2, 4])
    .width(Length::Fill)
    .style(theme::subtle_box_style)
    .into()
}

fn view_bisync_form_body<'a>(
    app: &'a App,
    form: &'a BiSyncForm,
    is_editing: bool,
) -> Element<'a, Message> {
    let active = if !is_editing {
        app.active_transfer.as_ref()
    } else {
        None
    };
    let is_sync_locked = active.is_some();

    let display_source = active
        .map(|a| a.request.source.as_str())
        .unwrap_or(form.source.as_str());
    let display_dest = active
        .map(|a| a.request.destination.as_str())
        .unwrap_or(form.destination.as_str());

    let folder1_bar = path_bar_with_icons(
        "Folder 1 (e.g. /home/user/Documents or goog:Backup)",
        display_source,
        is_sync_locked,
        Message::SourceChanged,
        Message::PickSourceFolder,
        Message::OpenRemotePicker(RemotePickerTarget::TransferSource),
    );

    let swap_row = container(
        theme::with_tooltip(
            button(
                container(
                    svg(svg::Handle::from_memory(SWAP_SVG))
                        .width(Length::Fixed(16.0))
                        .height(Length::Fixed(16.0))
                        .style(move |_t, _s| svg::Style {
                            color: is_sync_locked.then_some(theme::TEXT_MUTED),
                        }),
                )
                .width(Length::Fill)
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill),
            )
            .on_press_maybe((!is_sync_locked).then_some(Message::SwapFolders))
            .style(theme::circle_icon_button)
            .width(Length::Fixed(32.0))
            .height(Length::Fixed(32.0))
            .padding(0),
            if is_sync_locked {
                "Locked while BiSync is running."
            } else {
                "Swap Folder 1 and Folder 2."
            },
        ),
    )
    .width(Length::Fill)
    .center_x(Length::Fill);

    let folder2_bar = path_bar_with_icons(
        "Folder 2 (e.g. goog:Documents)",
        display_dest,
        is_sync_locked,
        Message::DestinationChanged,
        Message::PickDestinationFolder,
        Message::OpenRemotePicker(RemotePickerTarget::TransferDest),
    );

    let dropdown_chevron = || {
        svg(svg::Handle::from_memory(CHEVRON_SVG))
            .width(Length::Fixed(12.0))
            .height(Length::Fixed(12.0))
    };

    let schedule_open = !is_sync_locked && form.open_dropdown == Some(BiSyncDropdown::Schedule);
    let schedule_trigger = theme::with_tooltip(
        button(
            row![
                text(format!("Schedule: {}", form.schedule_summary())).size(12),
                dropdown_chevron(),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .on_press_maybe((!is_sync_locked).then_some(Message::ToggleDropdown(BiSyncDropdown::Schedule)))
        .style(theme::dropdown_trigger(schedule_open))
        .padding([6, 12]),
        "Set how often this pair syncs automatically.",
    );

    let schedule_menu = schedule_open.then(|| {
        let unit_btn = |label: &'static str, is_hours: bool| {
            let active_unit = form.interval_is_hours == is_hours;
            button(text(label).size(12))
                .on_press(Message::IntervalUnitChanged(is_hours))
                .style(if active_unit {
                    theme::button_primary
                } else {
                    theme::button_secondary
                })
                .padding([5, 10])
        };
        container(
            row![
                text("Every").size(12).color(theme::TEXT_MUTED),
                text_input("15", &form.interval_value)
                    .on_input(Message::FormIntervalChanged)
                    .width(56)
                    .padding([5, 8])
                    .size(12),
                unit_btn("Minutes", false),
                unit_btn("Hours", true),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding(10)
        .style(theme::dropdown_card_style)
        .into()
    });
    let schedule_dropdown = AnchoredDropdown::new(schedule_trigger, schedule_menu, Message::CloseDropdowns);

    let active_ignore_count = form.ignore_items.iter().filter(|i| i.enabled).count();
    let ignore_open = !is_sync_locked && form.open_dropdown == Some(BiSyncDropdown::IgnoreList);
    let ignore_trigger = theme::with_tooltip(
        button(
            row![
                text(format!("Ignore List ({active_ignore_count} active)")).size(12),
                dropdown_chevron(),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .on_press_maybe((!is_sync_locked).then_some(Message::ToggleDropdown(BiSyncDropdown::IgnoreList)))
        .style(theme::dropdown_trigger(ignore_open))
        .padding([6, 12]),
        "Choose folders and file patterns to skip during BiSync.",
    );

    let ignore_menu = ignore_open.then(|| {
        let mut list_col = column![].spacing(6);
        for (idx, item) in form.ignore_items.iter().enumerate() {
            list_col = list_col.push(
                checkbox(&item.pattern, item.enabled)
                    .on_toggle(move |checked| Message::ToggleIgnoreItem(idx, checked))
                    .size(15)
                    .text_size(12),
            );
        }

        let bottom_add: Element<'_, Message> = if form.adding_ignore {
            row![
                text_input("e.g. *.tmp or dist/**", &form.new_ignore_input)
                    .on_input(Message::NewIgnoreInputChanged)
                    .on_submit(Message::ConfirmAddIgnore)
                    .padding([5, 8])
                    .size(12)
                    .width(Length::Fill),
                button(
                    container(
                        svg(svg::Handle::from_memory(CHECK_SVG))
                            .width(Length::Fixed(12.0))
                            .height(Length::Fixed(12.0))
                            .style(|_t, _s| svg::Style {
                                color: Some(Color::WHITE),
                            }),
                    )
                    .center_x(Length::Fill)
                    .center_y(Length::Fill),
                )
                .on_press(Message::ConfirmAddIgnore)
                .style(theme::button_primary)
                .width(Length::Fixed(32.0))
                .height(Length::Fixed(28.0))
                .padding(0),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .into()
        } else {
            button(
                container(text("+ Add").size(12))
                    .width(Length::Fill)
                    .center_x(Length::Fill),
            )
            .on_press(Message::StartAddingIgnore)
            .style(theme::dropdown_trigger(false))
            .width(Length::Fill)
            .padding([6, 10])
            .into()
        };

        let ignore_col = column![
            scrollable(list_col)
                .width(Length::Fill)
                .height(Length::Shrink),
            rule::Rule::horizontal(1),
            bottom_add,
        ]
        .spacing(8);

        container(ignore_col)
            .padding(10)
            .width(Length::Fixed(280.0))
            .max_height(280.0)
            .style(theme::dropdown_card_style)
            .into()
    });
    let ignore_dropdown = AnchoredDropdown::new(ignore_trigger, ignore_menu, Message::CloseDropdowns);

    let conflict_open = !is_sync_locked && form.open_dropdown == Some(BiSyncDropdown::Conflict);
    let conflict_label = match form.conflict_resolution {
        ConflictResolution::Newer => "Newer wins",
        ConflictResolution::Path1 => "Folder 1 wins",
        ConflictResolution::Path2 => "Folder 2 wins",
        ConflictResolution::KeepBoth => "Keep both",
    };
    let conflict_trigger = theme::with_tooltip(
        button(
            row![
                text(format!("On Conflict: {conflict_label}")).size(12),
                dropdown_chevron(),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .on_press_maybe((!is_sync_locked).then_some(Message::ToggleDropdown(BiSyncDropdown::Conflict)))
        .style(theme::dropdown_trigger(conflict_open))
        .padding([6, 12]),
        "Choose what happens when a file was modified on both sides.",
    );

    let conflict_menu = conflict_open.then(|| {
        let option = |label: &'static str, policy: ConflictResolution| {
            let selected = form.conflict_resolution == policy;
            let mut row_content = row![
                text(label).size(12).color(if selected {
                    theme::ACCENT_PRIMARY
                } else {
                    theme::TEXT_PRIMARY
                }),
                iced::widget::horizontal_space(),
            ]
            .align_y(Alignment::Center);
            if selected {
                row_content = row_content.push(
                    svg(svg::Handle::from_memory(CHECK_SVG))
                        .width(Length::Fixed(12.0))
                        .height(Length::Fixed(12.0)),
                );
            }
            button(row_content)
                .on_press(Message::ConflictResolutionChanged(policy))
                .style(theme::icon_button)
                .width(Length::Fill)
                .padding([6, 10])
        };

        container(
            column![
                option("Newer wins", ConflictResolution::Newer),
                option("Folder 1 wins", ConflictResolution::Path1),
                option("Folder 2 wins", ConflictResolution::Path2),
            ]
            .spacing(2),
        )
        .padding(6)
        .width(Length::Fixed(190.0))
        .style(theme::dropdown_card_style)
        .into()
    });
    let conflict_dropdown = AnchoredDropdown::new(conflict_trigger, conflict_menu, Message::CloseDropdowns);

    let options_row = container(
        row![schedule_dropdown, ignore_dropdown, conflict_dropdown]
            .spacing(10)
            .align_y(Alignment::Center)
            .wrap(),
    )
    .width(Length::Fill)
    .center_x(Length::Fill);

    let mut form_col = column![].spacing(8);

    if !is_editing {
        if let Some(active_tx) = active {
            let active_title = active_tx
                .schedule_id
                .and_then(|sid| app.schedules.iter().find(|j| j.id == sid))
                .map(|j| j.name.clone())
                .unwrap_or_else(|| auto_bisync_title(display_source, display_dest));

            form_col = form_col.push(
                container(text(active_title).size(16).color(theme::TEXT_PRIMARY))
                    .width(Length::Fill)
                    .center_x(Length::Fill),
            );
        } else {
            form_col = form_col.push(form_title_row(form));
        }
    }

    form_col = form_col.push(folder1_bar).push(swap_row).push(folder2_bar);

    form_col = form_col.push(options_row);

    let is_valid = !form.source.trim().is_empty()
        && !form.destination.trim().is_empty()
        && form.source != form.destination;
    let is_busy = app.active_transfer.is_some();
    let can_start = is_valid && !is_busy;

    if is_editing {
        let edit_actions = row![
            theme::with_tooltip(
                button(
                    container(text("Save Changes").size(13))
                        .width(Length::Fill)
                        .center_x(Length::Fill),
                )
                .on_press_maybe(is_valid.then_some(Message::SaveProfileOnly))
                .style(theme::button_primary)
                .width(Length::Fill)
                .padding([10, 16]),
                "Save your changes to this schedule.",
            ),
            button(
                container(text("Cancel Edit").size(13))
                    .width(Length::Fill)
                    .center_x(Length::Fill),
            )
            .on_press(Message::CancelEditProfile)
            .style(theme::button_danger_subtle)
            .width(Length::Fill)
            .padding([10, 16]),
        ]
        .spacing(10)
        .width(Length::Fill)
        .align_y(Alignment::Center);
        form_col = form_col.push(edit_actions);
    } else {
        let primary_bar: Element<'_, Message> = if let Some(active_tx) = active {
            view_live_progress_bar(active_tx)
        } else {
            let (bar_label, bar_msg, bar_is_primary) = match &app.save_pipeline {
                SavePipelineStage::Idle => (
                    "Save".to_string(),
                    can_start.then_some(Message::SaveAndDryRun),
                    true,
                ),
                SavePipelineStage::SavedAndTesting { .. } => (
                    "Saved ✓   >   Test Run...".to_string(),
                    None,
                    false,
                ),
                SavePipelineStage::ReadyToSync { .. } => (
                    "Saved ✓   >   Test Run ✓   >   Start BiSync".to_string(),
                    (!is_busy).then_some(Message::StartBiSyncAfterDryRun),
                    true,
                ),
                SavePipelineStage::Syncing { .. } => (
                    "Saved ✓   >   Test Run ✓   >   Syncing...".to_string(),
                    None,
                    false,
                ),
            };

            button(
                container(text(bar_label).size(14))
                    .width(Length::Fill)
                    .center_x(Length::Fill),
            )
            .on_press_maybe(bar_msg)
            .style(if bar_is_primary {
                theme::button_primary
            } else {
                theme::button_secondary
            })
            .width(Length::Fill)
            .padding([10, 16])
            .into()
        };

        form_col = form_col.push(
            container(primary_bar)
                .width(Length::Fill)
                .center_y(Length::Fixed(78.0)),
        );
    }

    if let Some(err) = &form.error {
        form_col = form_col.push(
            container(text(err).size(13))
                .padding(10)
                .width(Length::Fill)
                .style(theme::error_box_style),
        );
    }

    form_col.into()
}

fn form_title_row(form: &BiSyncForm) -> Element<'_, Message> {
    if form.editing_title {
        container(
            row![
                text_input("BiSync Folder 1 & Folder 2", &form.title_draft)
                    .on_input(Message::TitleDraftChanged)
                    .on_submit(Message::ConfirmEditTitle)
                    .padding([5, 8])
                    .size(15)
                    .width(Length::Fixed(360.0)),
                button(text("Save").size(12))
                    .on_press(Message::ConfirmEditTitle)
                    .style(theme::button_primary)
                    .padding([5, 10]),
                button(text("Cancel").size(12))
                    .on_press(Message::CancelEditTitle)
                    .style(theme::button_secondary)
                    .padding([5, 10]),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .center_x(Length::Fill)
        .into()
    } else {
        let display_title = if form.name_edited_manually && !form.name.trim().is_empty() {
            form.name.clone()
        } else {
            auto_bisync_title(&form.source, &form.destination)
        };
        container(theme::with_tooltip(
            button(text(display_title).size(16))
                .on_press(Message::StartEditingTitle)
                .style(theme::icon_button)
                .padding([4, 12]),
            "Click to rename this BiSync pair (press Esc to cancel).",
        ))
        .width(Length::Fill)
        .center_x(Length::Fill)
        .into()
    }
}

fn view_live_progress_bar(active: &ActiveTransfer) -> Element<'_, Message> {
    let s = &active.stats;
    let pct = if s.total_bytes > 0 {
        (s.bytes as f32 / s.total_bytes as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let heading = if active.dry_run {
        "Test Run (Dry Run) — previewing changes..."
    } else {
        "BiSyncing files..."
    };
    let current_suffix = s
        .transferring
        .first()
        .map(|f| format!("  •  {} ({}%)", f.name, f.percentage))
        .unwrap_or_default();

    let col = column![
        text(heading).size(13).color(theme::ACCENT_PRIMARY),
        progress_bar(0.0..=1.0, pct).height(Length::Fixed(8.0)),
        text(format!(
            "{} / {} ({:.1}%)  •  {}/s  •  ETA {}  •  Files {}/{}  •  Errors {}{}",
            format_bytes(s.bytes),
            format_bytes(s.total_bytes),
            pct * 100.0,
            format_bytes(s.speed as u64),
            format_eta(s.eta),
            s.transfers,
            s.total_transfers,
            s.errors,
            current_suffix,
        ))
        .size(11)
        .font(iced::Font::MONOSPACE)
        .color(theme::TEXT_MUTED),
    ]
    .spacing(5);

    container(col)
        .padding([8, 12])
        .width(Length::Fill)
        .center_y(Length::Fixed(78.0))
        .style(theme::subtle_box_style)
        .into()
}

fn view_saved_schedules(app: &App) -> Element<'_, Message> {
    let mut section = column![text("Saved BiSync Schedules").size(17)].spacing(8);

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
            let is_being_edited = app.bisync_form.editing_id == Some(job.id);
            if app.bisync_form.editing_id.is_some() && !is_being_edited {
                continue;
            }
            let is_running_this = app
                .active_transfer
                .as_ref()
                .is_some_and(|a| a.schedule_id == Some(job.id));
            let can_run_card = !is_being_edited && app.active_transfer.is_none();

            let next_str = if !job.enabled {
                "Paused".to_string()
            } else {
                job.next_run
                    .map(|dt| dt.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string())
                    .unwrap_or_else(|| "-".to_string())
            };
            let last_str = job.last_status.as_deref().unwrap_or("Never run");
            let last_lower = last_str.to_ascii_lowercase();
            let last_failed = last_lower.contains("failed") || last_lower.contains("error");
            let last_stopped = last_lower.contains("stopped");
            let last_color = if last_lower.contains("completed") {
                theme::ACCENT_SUCCESS
            } else if last_stopped {
                theme::ACCENT_WARNING
            } else if last_failed {
                theme::ACCENT_DANGER
            } else {
                theme::TEXT_MUTED
            };

            let state_label = if job.enabled { "Active" } else { "Paused" };
            let state_color = if job.enabled {
                theme::ACCENT_SUCCESS
            } else {
                theme::TEXT_MUTED
            };

            let mut title_group = row![
                theme::status_dot(last_color),
                text(&job.name).size(15),
                container(
                    container(text(state_label).size(11).color(state_color))
                        .width(Length::Fill)
                        .center_x(Length::Fill),
                )
                .width(Length::Fixed(64.0))
                .padding([2, 0])
                .style(theme::badge_style),
            ]
            .spacing(8)
            .align_y(Alignment::Center);

            if last_failed {
                title_group = title_group.push(
                    container(
                        container(text("Failed").size(11).color(theme::ACCENT_DANGER))
                            .width(Length::Fill)
                            .center_x(Length::Fill),
                    )
                    .width(Length::Fixed(64.0))
                    .padding([2, 0])
                    .style(theme::badge_style),
                );
            } else if last_stopped {
                title_group = title_group.push(
                    container(
                        container(text("Stopped").size(11).color(theme::ACCENT_WARNING))
                            .width(Length::Fill)
                            .center_x(Length::Fill),
                    )
                    .width(Length::Fixed(64.0))
                    .padding([2, 0])
                    .style(theme::badge_style),
                );
            }

            if is_being_edited {
                title_group = title_group.push(
                    container(
                        container(text("Editing").size(11).color(theme::ACCENT_PRIMARY))
                            .width(Length::Fill)
                            .center_x(Length::Fill),
                    )
                    .width(Length::Fixed(64.0))
                    .padding([2, 0])
                    .style(theme::badge_style),
                );
            }

            let run_tip = if is_being_edited {
                "Save or cancel your edits in the form above before running this schedule."
            } else if app.active_transfer.is_some() {
                "Disabled while another BiSync transfer is running."
            } else {
                "Run two-way BiSync for this pair immediately."
            };

            let card: Element<'_, Message> = if is_being_edited {
                let mut pills = row![
                    theme::status_dot(last_color),
                    container(
                        container(text(state_label).size(11).color(state_color))
                            .width(Length::Fill)
                            .center_x(Length::Fill),
                    )
                    .width(Length::Fixed(64.0))
                    .padding([2, 0])
                    .style(theme::badge_style),
                ]
                .spacing(8)
                .align_y(Alignment::Center);

                if last_failed {
                    pills = pills.push(
                        container(
                            container(text("Failed").size(11).color(theme::ACCENT_DANGER))
                                .width(Length::Fill)
                                .center_x(Length::Fill),
                        )
                        .width(Length::Fixed(64.0))
                        .padding([2, 0])
                        .style(theme::badge_style),
                    );
                } else if last_stopped {
                    pills = pills.push(
                        container(
                            container(text("Stopped").size(11).color(theme::ACCENT_WARNING))
                                .width(Length::Fill)
                                .center_x(Length::Fill),
                        )
                        .width(Length::Fixed(64.0))
                        .padding([2, 0])
                        .style(theme::badge_style),
                    );
                }

                pills = pills.push(
                    container(
                        container(text("Editing").size(11).color(theme::ACCENT_PRIMARY))
                            .width(Length::Fill)
                            .center_x(Length::Fill),
                    )
                    .width(Length::Fixed(64.0))
                    .padding([2, 0])
                    .style(theme::badge_style),
                );

                let status_row = container(pills)
                    .width(Length::Fill)
                    .center_x(Length::Fill);

                container(
                    container(
                        column![
                            form_title_row(&app.bisync_form),
                            status_row,
                            view_bisync_form_body(app, &app.bisync_form, true),
                        ]
                        .spacing(8),
                    )
                    .padding(16)
                    .max_width(820)
                    .width(Length::Fill)
                    .style(move |t| {
                        let mut s = theme::card_style(t);
                        s.border.color = theme::ACCENT_PRIMARY;
                        s.border.width = 1.5;
                        s
                    }),
                )
                .width(Length::Fill)
                .center_x(Length::Fill)
                .into()
            } else {
                let running_dry = is_running_this
                    && app.active_transfer.as_ref().is_some_and(|a| a.dry_run);
                let running_sync = is_running_this
                    && app.active_transfer.as_ref().is_some_and(|a| !a.dry_run);

                let test_run_btn = theme::with_tooltip(
                    button(
                        container(text(if running_dry { "Stop" } else { "Test Run" }).size(12))
                            .width(Length::Fill)
                            .center_x(Length::Fill),
                    )
                    .on_press_maybe(if running_dry {
                        Some(Message::StopActiveTransfer)
                    } else if can_run_card {
                        Some(Message::TestRunSchedule(job.id))
                    } else {
                        None
                    })
                    .style(move |t, s| {
                        if running_dry {
                            theme::button_danger(t, s)
                        } else {
                            theme::button_accent_subtle(
                                Color::from_rgb(0.76, 0.68, 0.96),
                                Color::from_rgb(0.55, 0.45, 0.85),
                                Color::WHITE,
                            )(t, s)
                        }
                    })
                    .width(Length::Fill)
                    .padding([4, 0]),
                    if running_dry {
                        "Stop this running Test Run."
                    } else {
                        "Preview changes for this pair without modifying any files."
                    },
                );

                let run_now_btn = theme::with_tooltip(
                    button(
                        container(text(if running_sync { "Stop" } else { "Run Now" }).size(12))
                            .width(Length::Fill)
                            .center_x(Length::Fill),
                    )
                    .on_press_maybe(if running_sync {
                        Some(Message::StopActiveTransfer)
                    } else if can_run_card {
                        Some(Message::RunScheduleNow(job.id))
                    } else {
                        None
                    })
                    .style(move |t, s| {
                        if running_sync {
                            theme::button_danger(t, s)
                        } else {
                            theme::button_accent_subtle(
                                Color::from_rgb(0.46, 0.84, 0.60),
                                theme::ACCENT_SUCCESS,
                                Color::WHITE,
                            )(t, s)
                        }
                    })
                    .width(Length::Fill)
                    .padding([4, 0]),
                    if running_sync {
                        "Stop this running BiSync."
                    } else {
                        run_tip
                    },
                );

                let top_actions = row![test_run_btn, run_now_btn]
                    .spacing(6)
                    .width(Length::Fixed(216.0))
                    .align_y(Alignment::Center);

                let bottom_actions = row![
                    theme::with_tooltip(
                        button(
                            container(text(if job.enabled { "Pause" } else { "Resume" }).size(12))
                                .width(Length::Fill)
                                .center_x(Length::Fill),
                        )
                        .on_press(Message::ToggleSchedule(job.id))
                        .style(move |t, s| {
                            if job.enabled {
                                theme::button_accent_subtle(
                                    Color::from_rgb(0.95, 0.72, 0.42),
                                    theme::ACCENT_WARNING,
                                    theme::BG_SUBTLE,
                                )(t, s)
                            } else {
                                theme::button_accent_subtle(
                                    Color::from_rgb(0.50, 0.80, 0.96),
                                    theme::ACCENT_PRIMARY,
                                    theme::BG_SUBTLE,
                                )(t, s)
                            }
                        })
                        .width(Length::Fill)
                        .padding([4, 0]),
                        "Pause or resume automatic runs for this schedule.",
                    ),
                    theme::with_tooltip(
                        button(
                            container(text("Edit").size(12))
                                .width(Length::Fill)
                                .center_x(Length::Fill),
                        )
                        .on_press_maybe(
                            app.active_transfer
                                .is_none()
                                .then_some(Message::EditSchedule(job.id)),
                        )
                        .style(theme::button_accent_subtle(
                            Color::from_rgb(0.52, 0.78, 0.96),
                            theme::ACCENT_PRIMARY,
                            theme::BG_SUBTLE,
                        ))
                        .width(Length::Fill)
                        .padding([4, 0]),
                        if app.active_transfer.is_some() {
                            "Disabled while a BiSync transfer is running."
                        } else {
                            "Expand this schedule card to edit its folders, schedule, or options."
                        },
                    ),
                    theme::with_tooltip(
                        button(
                            container(text("Delete").size(12))
                                .width(Length::Fill)
                                .center_x(Length::Fill),
                        )
                        .on_press_maybe((!is_running_this).then_some(Message::DeleteSchedule(job.id)))
                        .style(theme::button_danger_subtle)
                        .width(Length::Fill)
                        .padding([4, 0]),
                        if is_running_this {
                            "Stop the active transfer before deleting this schedule."
                        } else {
                            "Remove this saved BiSync schedule."
                        },
                    ),
                ]
                .spacing(6)
                .width(Length::Fixed(216.0))
                .align_y(Alignment::Center);

                let actions_col = column![top_actions, bottom_actions]
                    .spacing(6)
                    .width(Length::Fixed(216.0));

                let last_block = row![
                    text("Last: ").size(12).color(theme::TEXT_MUTED),
                    text(last_str).size(12).color(last_color),
                ]
                .align_y(Alignment::Center);

                let next_block = row![
                    text(format!("Next: {next_str}"))
                        .size(12)
                        .color(theme::TEXT_MUTED),
                    text(format!(" ({})", job.schedule.label()))
                        .size(12)
                        .color(theme::ACCENT_PRIMARY),
                ]
                .align_y(Alignment::Center);

                let meta_col = column![last_block, next_block]
                    .spacing(6)
                    .width(Length::Fixed(260.0));

                let right_col = row![meta_col, actions_col]
                    .spacing(12)
                    .align_y(Alignment::Center);

                let path_chip = |path: &str| {
                    let icon_bytes = if path.contains(':') {
                        CLOUD_SVG
                    } else {
                        FOLDER_SVG
                    };
                    container(
                        row![
                            theme::icon_svg(icon_bytes, 14.0, false),
                            text(path.to_string())
                                .size(12)
                                .line_height(1.1)
                                .color(theme::TEXT_PRIMARY),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                    .padding([4, 8])
                    .style(theme::path_chip_style)
                };

                let path_row = row![
                    iced::widget::Space::with_width(8),
                    path_chip(&job.source),
                    svg(svg::Handle::from_memory(ARROW_LR_SVG))
                        .width(Length::Fixed(14.0))
                        .height(Length::Fixed(14.0)),
                    path_chip(&job.destination),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .wrap();

                let left_col = column![title_group, path_row]
                    .spacing(6)
                    .width(Length::Fill);

                container(
                    row![left_col, right_col]
                        .spacing(12)
                        .align_y(Alignment::Center),
                )
                .padding([10, 12])
                .width(Length::Fill)
                .style(theme::card_style)
                .into()
            };

            section = section.push(card);
        }
    }

    section.into()
}

pub fn view_confirm_modal(modal: &ConfirmModal, show_command: bool) -> Element<'_, Message> {
    let mut card = column![
        text(&modal.title).size(20),
        text(&modal.summary).size(14),
    ]
    .spacing(12);

    if let Some(req) = &modal.request {
        card = card.push(
            container(
                column![
                    row![
                        text("Folder 1:").width(100).size(13).color(theme::TEXT_MUTED),
                        text(&req.source).size(13).font(iced::Font::MONOSPACE),
                    ]
                    .spacing(8),
                    row![
                        text("Folder 2:").width(100).size(13).color(theme::TEXT_MUTED),
                        text(&req.destination).size(13).font(iced::Font::MONOSPACE),
                    ]
                    .spacing(8),
                ]
                .spacing(6),
            )
            .padding(12)
            .width(Length::Fill)
            .style(theme::subtle_box_style),
        );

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
                    text(req.preview_string())
                        .size(12)
                        .font(iced::Font::MONOSPACE),
                )
                .padding(10)
                .width(Length::Fill)
                .style(theme::subtle_box_style),
            );
        }
    }

    card = card.push(
        container(
            checkbox(&modal.awareness_text, modal.acknowledged)
                .on_toggle(Message::ConfirmModalToggleAck)
                .size(18)
                .text_size(13),
        )
        .padding(12)
        .width(Length::Fill)
        .style(theme::subtle_box_style),
    );

    card = card.push(
        row![
            button(text("Cancel").size(14))
                .on_press(Message::ConfirmModalCancel)
                .style(theme::button_secondary)
                .padding([10, 18]),
            button(text(&modal.proceed_label).size(14))
                .on_press_maybe(modal.acknowledged.then_some(Message::ConfirmModalProceed))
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
    let mut remote_row = row![text("Cloud accounts:").size(13).color(theme::TEXT_MUTED)]
        .spacing(8)
        .align_y(Alignment::Center);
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
            remote_row = remote_row.push(
                button(
                    row![theme::cloud_pill(), text(format!("{r}:")).size(12)]
                        .spacing(6)
                        .align_y(Alignment::Center),
                )
                .on_press(Message::RemotePickerSelectRemote(r.clone()))
                .style(theme::sidebar_item(is_sel))
                .padding([5, 10]),
            );
        }
    }

    let can_up = !picker.current_path.is_empty()
        && browser::parent_path(&picker.current_path).is_some();

    let breadcrumb_bar: Element<'a, Message> = if picker.current_path.is_empty() {
        text("No cloud account selected")
            .size(13)
            .color(theme::TEXT_MUTED)
            .into()
    } else {
        let mut crumbs = row![].spacing(4).align_y(Alignment::Center);
        let segments = browser::breadcrumb_segments(&picker.current_path);
        let total = segments.len();
        for (idx, (label, seg_path)) in segments.into_iter().enumerate() {
            if idx > 0 {
                crumbs = crumbs.push(text(">").size(12).color(theme::TEXT_MUTED));
            }
            let is_last = idx + 1 == total;
            crumbs = crumbs.push(
                button(
                    text(label)
                        .size(12)
                        .color(if is_last {
                            theme::TEXT_PRIMARY
                        } else {
                            theme::TEXT_MUTED
                        }),
                )
                .on_press(Message::RemotePickerNavigate(seg_path))
                .style(button::text)
                .padding([2, 4]),
            );
        }
        scrollable(crumbs)
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new().width(0).scroller_width(0),
            ))
            .width(Length::Fill)
            .into()
    };

    let nav_row = row![
        theme::with_tooltip(
            button(text("Up").size(12))
                .on_press_maybe(can_up.then_some(Message::RemotePickerUp))
                .style(theme::button_secondary)
                .padding([6, 12]),
            "Go up to the parent folder.",
        ),
        container(breadcrumb_bar)
            .padding([5, 10])
            .width(Length::Fill)
            .style(theme::subtle_box_style),
        theme::with_tooltip(
            button(text("Open").size(12))
                .on_press_maybe(
                    picker
                        .selected_path
                        .as_ref()
                        .filter(|p| p.as_str() != picker.current_path)
                        .cloned()
                        .map(Message::RemotePickerNavigate),
                )
                .style(theme::button_secondary)
                .padding([6, 12]),
            "Enter the highlighted folder.",
        ),
        theme::with_tooltip(
            button(text("Refresh").size(12))
                .on_press_maybe((!picker.current_path.is_empty()).then_some(Message::RemotePickerRefresh))
                .style(theme::button_secondary)
                .padding([6, 12]),
            "Reload folders from the cloud.",
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let table_header = container(
        row![
            iced::widget::Space::with_width(28),
            text("Name")
                .size(12)
                .width(Length::Fill)
                .color(theme::TEXT_MUTED),
            text("Date")
                .size(12)
                .width(Length::Fixed(128.0))
                .color(theme::TEXT_MUTED),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([6, 10])
    .width(Length::Fill)
    .style(theme::card_style);

    let folder_list: Element<'a, Message> = if picker.loading {
        container(text("Loading folders...").size(13).color(theme::TEXT_MUTED))
            .padding(16)
            .width(Length::Fill)
            .height(Length::Fill)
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
                text("No subfolders here. Click 'Select This Folder' to choose this directory.")
                    .size(13)
                    .color(theme::TEXT_MUTED),
            )
            .padding(16)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
        } else {
            let mut col = column![].spacing(2);
            let mut row_idx = 0usize;
            push_branch_rows(
                app,
                picker,
                &picker.current_path,
                0,
                &mut row_idx,
                &mut col,
            );
            column![
                table_header,
                scrollable(container(col).padding([2, 4]))
                    .height(Length::Fill)
                    .width(Length::Fill),
            ]
            .spacing(2)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
        }
    } else {
        container(text("Select a cloud account above.").size(13).color(theme::TEXT_MUTED))
            .padding(16)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    };

    let can_confirm = picker.selected_remote.is_some() && !picker.current_path.is_empty();
    let preview_target = if can_confirm {
        picker
            .selected_path
            .as_deref()
            .unwrap_or(&picker.current_path)
    } else {
        "-"
    };

    let card = column![
        text("Select Cloud Folder").size(18),
        remote_row,
        nav_row,
        container(folder_list)
            .width(Length::Fill)
            .height(Length::Fixed(260.0))
            .style(theme::subtle_box_style),
        row![
            text("Selected:").size(12).color(theme::TEXT_MUTED),
            container(
                text(preview_target)
                    .size(12)
                    .font(iced::Font::MONOSPACE)
                    .color(theme::TEXT_PRIMARY),
            )
            .padding([5, 10])
            .width(Length::Fill)
            .style(theme::subtle_box_style),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        rule::Rule::horizontal(1),
        row![
            iced::widget::horizontal_space(),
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

fn push_branch_rows<'a>(
    app: &'a App,
    picker: &'a RemotePickerModal,
    parent_path: &str,
    depth: usize,
    row_idx: &mut usize,
    col: &mut iced::widget::Column<'a, Message>,
) {
    let Some(entries) = app.browser_cache.get(parent_path) else {
        return;
    };
    let dirs: Vec<_> = entries.iter().filter(|e| e.is_dir).collect();
    for dir in dirs {
        let full_path = browser::join_path(parent_path, &dir.name);
        let is_expanded = picker.expanded_paths.contains(&full_path);
        let is_branch_loading = picker.loading_branches.contains(&full_path);
        let is_selected = picker.selected_path.as_deref() == Some(full_path.as_str());

        let indent = iced::widget::Space::with_width((depth * 18) as f32);
        let toggle_btn = theme::tree_toggle_button(
            is_expanded,
            is_branch_loading,
            Message::RemotePickerToggleBranch(full_path.clone()),
        );

        let select_btn = button(
            row![
                theme::dir_pill(),
                text(&dir.name).size(13).width(Length::Fill),
                text(browser_view::format_mod_time(&dir.mod_time))
                    .size(12)
                    .font(iced::Font::MONOSPACE)
                    .width(Length::Fixed(128.0))
                    .color(theme::TEXT_MUTED),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .on_press(Message::RemotePickerSelectPath(full_path.clone()))
        .style(move |t, s| {
            if is_selected {
                theme::sidebar_item(true)(t, s)
            } else {
                button::text(t, s)
            }
        })
        .width(Length::Fill)
        .padding([4, 6]);

        let row_container = container(
            row![indent, toggle_btn, select_btn]
                .spacing(4)
                .align_y(Alignment::Center),
        )
        .padding([1, 6])
        .width(Length::Fill)
        .style(theme::table_row_style(*row_idx % 2 == 1 && !is_selected));

        *row_idx += 1;
        *col = std::mem::replace(col, column![]).push(row_container);

        if is_expanded {
            if is_branch_loading {
                *col = std::mem::replace(col, column![]).push(
                    container(
                        row![
                            iced::widget::Space::with_width(((depth + 1) * 18 + 26) as f32),
                            text("Loading subfolders...")
                                .size(12)
                                .color(theme::TEXT_MUTED),
                        ]
                        .align_y(Alignment::Center),
                    )
                    .padding([3, 6]),
                );
            } else if let Some(child_entries) = app.browser_cache.get(&full_path) {
                let has_child_dirs = child_entries.iter().any(|e| e.is_dir);
                if has_child_dirs {
                    push_branch_rows(app, picker, &full_path, depth + 1, row_idx, col);
                } else {
                    *col = std::mem::replace(col, column![]).push(
                        container(
                            row![
                                iced::widget::Space::with_width(((depth + 1) * 18 + 26) as f32),
                                text("(no subfolders)")
                                    .size(12)
                                    .color(theme::TEXT_MUTED),
                            ]
                            .align_y(Alignment::Center),
                        )
                        .padding([3, 6]),
                    );
                }
            }
        }
    }
}

//! Tab: Automatic Schedules view with aligned 120px form labels and clear CTA hierarchy.

use crate::rclone::command::mode_plain_english_hint;
use crate::ui::app::{App, Message, RemotePickerTarget, ScheduleForm};
use crate::ui::theme;
use chrono::Local;
use iced::widget::{button, checkbox, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Color, Element, Length};

pub fn view(app: &App) -> Element<'_, Message> {
    let mut header = row![
        text("Automatic Schedules").size(20),
        iced::widget::horizontal_space(),
    ]
    .align_y(Alignment::Center);

    if app.schedule_form.is_none() {
        header = header.push(
            theme::with_tooltip(
                button(text("+ New Schedule").size(13))
                    .on_press(Message::OpenNewScheduleForm)
                    .style(theme::button_primary)
                    .padding([7, 14]),
                "Create a recurring automatic sync schedule.",
            ),
        );
    }

    let mut root = column![
        header,
        text("Schedules run automatically while the app is open (including when minimized to the system tray).")
            .size(12)
            .color(theme::TEXT_MUTED),
    ]
    .spacing(12);

    if let Some(err) = &app.scheduler_status {
        root = root.push(
            container(text(err).size(13))
                .padding(10)
                .width(Length::Fill)
                .style(theme::error_box_style),
        );
    }

    if let Some(form) = &app.schedule_form {
        root = root.push(view_form(app.schedule_form_seq, form));
    }

    if app.schedules.is_empty() {
        root = root.push(
            container(
                text("No saved schedules yet. Click '+ New Schedule' to automate a sync.")
                    .size(13)
                    .color(theme::TEXT_MUTED),
            )
            .padding(16)
            .width(Length::Fill)
            .style(theme::subtle_box_style),
        );
    } else {
        let mut list = column![].spacing(8);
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
                    text(format!("{}  ->  {}", job.source, job.destination))
                        .size(12)
                        .font(iced::Font::MONOSPACE)
                        .color(theme::TEXT_MUTED),
                    text(format!("Next run: {next_str}  |  Last: {last_str}"))
                        .size(12)
                        .color(theme::TEXT_MUTED),
                    row![
                        theme::with_tooltip(
                            button(text(if job.enabled { "Pause" } else { "Enable" }).size(12))
                                .on_press(Message::ToggleSchedule(job.id))
                                .style(theme::button_secondary)
                                .padding([5, 10]),
                            "Pause or resume this automatic schedule.",
                        ),
                        theme::with_tooltip(
                            button(text("Run Now").size(12))
                                .on_press(Message::RunScheduleNow(job.id))
                                .style(theme::button_primary)
                                .padding([5, 10]),
                            "Run this scheduled sync immediately (asks for confirmation first).",
                        ),
                        theme::with_tooltip(
                            button(text("Edit").size(12))
                                .on_press(Message::OpenEditScheduleForm(job.id))
                                .style(theme::button_secondary)
                                .padding([5, 10]),
                            "Change folders, timing, or rename detection for this schedule.",
                        ),
                        theme::with_tooltip(
                            button(text("Delete").size(12))
                                .on_press(Message::DeleteSchedule(job.id))
                                .style(theme::button_danger)
                                .padding([5, 10]),
                            "Permanently remove this schedule.",
                        ),
                    ]
                    .spacing(8),
                ]
                .spacing(6),
            )
            .padding(12)
            .width(Length::Fill)
            .style(theme::card_style);

            list = list.push(card);
        }

        root = root.push(
            scrollable(container(list).padding([0, 14]))
                .width(Length::Fill)
                .height(Length::Fill),
        );
    }

    root.width(Length::Fill).height(Length::Fill).into()
}

fn view_form(form_seq: u64, form: &ScheduleForm) -> Element<'_, Message> {
    let title = if form.editing_id.is_some() {
        "Edit Schedule"
    } else {
        "New Schedule"
    };

    let cadence_row: Element<'_, Message> = if form.is_daily {
        row![
            text("Run daily at:").width(120).size(13),
            text_input("22", &form.daily_hour)
                .on_input(Message::ScheduleFormHour)
                .width(50)
                .padding(6),
            text(":").size(14),
            text_input("00", &form.daily_minute)
                .on_input(Message::ScheduleFormMinute)
                .width(50)
                .padding(6),
            text("(24-hour local time)").size(12).color(theme::TEXT_MUTED),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    } else {
        row![
            text("Every (minutes):").width(120).size(13),
            text_input("60", &form.interval_minutes)
                .on_input(Message::ScheduleFormInterval)
                .width(80)
                .padding(6),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    };

    let mut col = column![
        text(title).size(16),
        row![
            text("Name:").width(120).size(13),
            text_input("e.g. Daily Documents Backup", &form.name)
                .on_input(Message::ScheduleFormName)
                .padding(6)
                .width(Length::Fill),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        row![
            text("Source:").width(120).size(13),
            text_input("e.g. /home/user/Documents", &form.source)
                .on_input(Message::ScheduleFormSource)
                .padding(6)
                .width(Length::Fill),
            theme::with_tooltip(
                button(text("Local Folder").size(12))
                    .on_press(Message::PickScheduleSourceLocal)
                    .style(theme::button_secondary)
                    .padding([6, 10]),
                "Choose a folder on this computer.",
            ),
            theme::with_tooltip(
                button(text("Cloud Remote").size(12))
                    .on_press(Message::OpenRemotePicker(RemotePickerTarget::ScheduleSource(form_seq)))
                    .style(theme::button_secondary)
                    .padding([6, 10]),
                "Choose a folder on your cloud storage.",
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        row![
            text("Destination:").width(120).size(13),
            text_input("e.g. gdrive:Backup/Documents", &form.destination)
                .on_input(Message::ScheduleFormDestination)
                .padding(6)
                .width(Length::Fill),
            theme::with_tooltip(
                button(text("Local Folder").size(12))
                    .on_press(Message::PickScheduleDestLocal)
                    .style(theme::button_secondary)
                    .padding([6, 10]),
                "Choose a destination folder on this computer.",
            ),
            theme::with_tooltip(
                button(text("Cloud Remote").size(12))
                    .on_press(Message::OpenRemotePicker(RemotePickerTarget::ScheduleDest(form_seq)))
                    .style(theme::button_secondary)
                    .padding([6, 10]),
                "Choose or create a destination folder on your cloud storage.",
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        row![
            text("Frequency:").width(120).size(13),
            theme::with_tooltip(
                button(text("Interval").size(12))
                    .on_press(Message::ScheduleFormKind(false))
                    .style(if !form.is_daily {
                        theme::button_primary
                    } else {
                        theme::button_secondary
                    })
                    .padding([5, 10]),
                "Repeat every N minutes while the app is running.",
            ),
            theme::with_tooltip(
                button(text("Daily").size(12))
                    .on_press(Message::ScheduleFormKind(true))
                    .style(if form.is_daily {
                        theme::button_primary
                    } else {
                        theme::button_secondary
                    })
                    .padding([5, 10]),
                "Run once a day at a specific local time.",
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        cadence_row,
        row![
            iced::widget::Space::with_width(128),
            theme::with_tooltip(
                checkbox("Detect renamed or moved files", form.track_renames)
                    .on_toggle(Message::ScheduleFormTrackRenames)
                    .size(16)
                    .text_size(12),
                "Renames or moves matching files in the cloud instead of deleting and re-uploading them.",
            ),
        ],
        container(
            text(mode_plain_english_hint(form.mode))
                .size(12)
                .color(theme::TEXT_MUTED),
        )
        .padding(8)
        .width(Length::Fill)
        .style(theme::subtle_box_style),
    ]
    .spacing(8);

    if let Some(err) = &form.error {
        col = col.push(
            text(err)
                .size(12)
                .color(Color::from_rgb(1.0, 0.72, 0.74)),
        );
    }

    col = col.push(
        row![
            button(text("Save Schedule").size(13))
                .on_press(Message::SaveScheduleForm)
                .style(theme::button_primary)
                .padding([7, 14]),
            button(text("Cancel").size(13))
                .on_press(Message::CloseScheduleForm)
                .style(theme::button_secondary)
                .padding([7, 14]),
        ]
        .spacing(8),
    );

    container(col)
        .padding(14)
        .width(Length::Fill)
        .style(theme::card_style)
        .into()
}

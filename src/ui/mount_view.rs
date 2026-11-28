//! Tab: Cloud Drive Mount view (`rclone mount`) with auto-mount option and Open in Dolphin.

use crate::rclone::mount::{mount_preview_string, validate_and_prepare_mount_point};
use crate::ui::app::{App, Message, RemotePickerTarget};
use crate::ui::theme;
use iced::widget::{button, checkbox, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Length};

pub fn view(app: &App) -> Element<'_, Message> {
    let is_mounted = app.active_mount.is_some();

    let remote_row = row![
        text("Cloud Remote:").width(130).size(14),
        text_input("e.g. goog:", &app.mount_config.remote_path)
            .on_input(Message::MountRemoteChanged)
            .padding(8)
            .width(Length::Fill),
        theme::with_tooltip(
            button(text("Cloud Remote").size(13))
                .on_press_maybe((!is_mounted).then_some(Message::OpenRemotePicker(RemotePickerTarget::MountRemote)))
                .style(theme::button_secondary)
                .padding([8, 12]),
            "Browse and choose which cloud drive or subfolder to mount.",
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mount_point_row = row![
        text("Mount Folder:").width(130).size(14),
        text_input("e.g. /home/juangz/My Drive", &app.mount_config.mount_point)
            .on_input(Message::MountPointChanged)
            .padding(8)
            .width(Length::Fill),
        theme::with_tooltip(
            button(text("Local Folder").size(13))
                .on_press_maybe((!is_mounted).then_some(Message::PickMountPointFolder))
                .style(theme::button_secondary)
                .padding([8, 12]),
            "Choose an empty local folder on your PC where the cloud drive will appear.",
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let auto_mount_row = row![
        iced::widget::Space::with_width(138),
        theme::with_tooltip(
            checkbox("Connect automatically when app opens", app.mount_config.auto_mount)
                .on_toggle(Message::ToggleAutoMount)
                .size(16)
                .text_size(13),
            "Automatically mount this cloud drive as soon as you open Rclone UI RUST, so Dolphin is ready right away.",
        ),
    ];

    let toggle_label = if app.show_mount_command {
        "Hide Command"
    } else {
        "Show Command"
    };
    let mut info_col = column![
        row![
            text("Access your Google Drive directly in Dolphin without storing duplicate copies on your PC.")
                .size(13)
                .color(theme::TEXT_MUTED)
                .width(Length::Fill),
            theme::with_tooltip(
                button(text(toggle_label).size(12))
                    .on_press(Message::ToggleMountCommand)
                    .style(theme::button_secondary)
                    .padding([4, 10]),
                "Show or hide the exact rclone mount terminal command.",
            ),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    ]
    .spacing(6);

    if app.show_mount_command {
        info_col = info_col.push(
            text(mount_preview_string(
                &app.mount_config.remote_path,
                &app.mount_config.mount_point,
            ))
            .size(12)
            .font(iced::Font::MONOSPACE)
            .color(theme::TEXT_PRIMARY),
        );
    }

    let info_box = container(info_col)
        .padding(12)
        .width(Length::Fill)
        .style(theme::subtle_box_style);

    let can_mount = !is_mounted
        && !app.mount_config.remote_path.trim().is_empty()
        && !app.mount_config.mount_point.trim().is_empty();
    let _ = validate_and_prepare_mount_point;

    let mount_btn: Element<'_, Message> = if is_mounted {
        theme::with_tooltip(
            button(text("Unmount").size(14))
                .on_press(Message::StopMount)
                .style(theme::button_danger)
                .padding([10, 18]),
            "Safely disconnect the mounted cloud drive from your local folder.",
        )
    } else {
        theme::with_tooltip(
            button(text("Mount").size(14))
                .on_press_maybe(can_mount.then_some(Message::StartMount))
                .style(theme::button_primary)
                .padding([10, 18]),
            "Connect your cloud drive to the local Mount Folder so you can browse and open files in Dolphin.",
        )
    };

    let open_btn = theme::with_tooltip(
        button(text("Open in Dolphin").size(14))
            .on_press_maybe(is_mounted.then_some(Message::OpenMountedFolder))
            .style(theme::button_secondary)
            .padding([10, 18]),
        "Open the mounted folder directly in Dolphin file manager.",
    );

    let mut content = column![
        text("Mount Cloud Drive").size(20),
        remote_row,
        mount_point_row,
        auto_mount_row,
        info_box,
        row![mount_btn, open_btn]
            .spacing(12)
            .align_y(Alignment::Center),
    ]
    .spacing(12);

    if let Some(err) = &app.mount_error {
        content = content.push(
            container(text(err).size(13))
                .padding(10)
                .width(Length::Fill)
                .style(theme::error_box_style),
        );
    }

    if let Some(active) = &app.active_mount {
        content = content.push(
            container(
                column![
                    text(format!("Connected (PID {})", active.pid))
                        .size(14)
                        .color(theme::ACCENT_SUCCESS),
                    text(format!("{}  ->  {}", active.remote_path, active.mount_point))
                        .size(12)
                        .font(iced::Font::MONOSPACE)
                        .color(theme::TEXT_PRIMARY),
                    text("Keep Rclone UI RUST running (or minimized to System Tray) to keep this folder accessible in Dolphin.")
                        .size(12)
                        .color(theme::TEXT_MUTED),
                ]
                .spacing(4),
            )
            .padding(14)
            .width(Length::Fill)
            .style(theme::card_style),
        );
    } else {
        content = content.push(
            container(
                text("Not mounted. Click 'Mount' to make your Cloud Remote accessible inside Dolphin.")
                    .size(13)
                    .color(theme::TEXT_MUTED),
            )
            .padding(14)
            .width(Length::Fill)
            .style(theme::subtle_box_style),
        );
    }

    scrollable(container(content).padding([4, 16]).width(Length::Fill))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

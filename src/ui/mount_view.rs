//! Tab: Cloud Drive Mount view (`rclone mount`) with locked inputs while mounted.

use crate::rclone::mount::mount_preview_string;
use crate::ui::app::{App, Message, RemotePickerTarget};
use crate::ui::theme;
use iced::widget::{button, checkbox, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Length};

pub fn view(app: &App) -> Element<'_, Message> {
    let is_mounted = app.active_mount.is_some();

    let remote_input = text_input("e.g. gdrive:", &app.mount_config.remote_path).padding(8).width(Length::Fill);
    let remote_input = if is_mounted {
        remote_input
    } else {
        remote_input.on_input(Message::MountRemoteChanged)
    };

    let remote_row = row![
        text("Cloud Remote:").width(120).size(14),
        remote_input,
        theme::with_tooltip(
            button(text("Browse Cloud").size(13))
                .on_press_maybe((!is_mounted).then_some(Message::OpenRemotePicker(RemotePickerTarget::MountRemote)))
                .style(theme::button_secondary)
                .padding([8, 12]),
            "Choose which cloud drive or folder to mount.",
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mount_input = text_input("e.g. /home/user/My Drive", &app.mount_config.mount_point).padding(8).width(Length::Fill);
    let mount_input = if is_mounted {
        mount_input
    } else {
        mount_input.on_input(Message::MountPointChanged)
    };

    let mount_point_row = row![
        text("Mount Folder:").width(120).size(14),
        mount_input,
        theme::with_tooltip(
            button(text("Local Folder").size(13))
                .on_press_maybe((!is_mounted).then_some(Message::PickMountPointFolder))
                .style(theme::button_secondary)
                .padding([8, 12]),
            "Choose an empty local folder on your computer where the cloud drive will appear.",
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let auto_mount_row = row![
        iced::widget::Space::with_width(128),
        theme::with_tooltip(
            checkbox("Connect automatically when app opens", app.mount_config.auto_mount)
                .on_toggle(Message::ToggleAutoMount)
                .size(16)
                .text_size(13),
            "Automatically connect this cloud drive when the app opens.",
        ),
    ];

    let toggle_label = if app.show_mount_command {
        "Hide Command"
    } else {
        "Show Command"
    };
    let mut info_col = column![
        row![
            text("Access your cloud files directly in your file manager without storing duplicate copies on your PC.")
                .size(13)
                .color(theme::TEXT_MUTED)
                .width(Length::Fill),
            theme::with_tooltip(
                button(text(toggle_label).size(12))
                    .on_press(Message::ToggleMountCommand)
                    .style(theme::button_secondary)
                    .padding([4, 10]),
                "Show or hide the exact mount command.",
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

    let mount_btn: Element<'_, Message> = if is_mounted {
        theme::with_tooltip(
            button(text("Unmount").size(14))
                .on_press(Message::StopMount)
                .style(theme::button_secondary)
                .padding([10, 18]),
            "Safely disconnect the mounted cloud drive from your local folder.",
        )
    } else {
        theme::with_tooltip(
            button(text("Mount").size(14))
                .on_press_maybe(can_mount.then_some(Message::StartMount))
                .style(theme::button_primary)
                .padding([10, 18]),
            "Connect your cloud drive to the local Mount Folder so you can browse and open files.",
        )
    };

    let open_btn = theme::with_tooltip(
        button(text("Open Folder").size(14))
            .on_press_maybe(is_mounted.then_some(Message::OpenMountedFolder))
            .style(theme::button_secondary)
            .padding([10, 18]),
        "Open the mounted folder in your file manager.",
    );

    let form_card = container(
        column![
            remote_row,
            mount_point_row,
            auto_mount_row,
            info_box,
            row![mount_btn, open_btn]
                .spacing(12)
                .align_y(Alignment::Center),
        ]
        .spacing(12),
    )
    .padding(16)
    .width(Length::Fill)
    .style(theme::card_style);

    let mut content = column![text("Mount Cloud Drive").size(20), form_card].spacing(14);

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
                    text("Connected").size(14).color(theme::ACCENT_SUCCESS),
                    text(format!("{}  ->  {}", active.remote_path, active.mount_point))
                        .size(12)
                        .font(iced::Font::MONOSPACE)
                        .color(theme::TEXT_PRIMARY),
                    text("Keep this app running (or minimized to the system tray) to keep the mounted folder accessible.")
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
                text("Not mounted. Click Mount to access your cloud folder on this computer.")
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

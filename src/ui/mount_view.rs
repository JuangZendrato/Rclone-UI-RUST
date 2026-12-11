//! Tab: Cloud Drive Mount view (`rclone mount`) styled consistently with the BiSync tab.

use crate::ui::app::{short_folder_name, App, Message, RemotePickerTarget};
use crate::ui::{monitor_view, theme};
use iced::widget::{button, checkbox, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Length};

fn mount_card_title(remote_path: &str, mount_point: &str) -> String {
    let remote = remote_path.trim();
    let local = mount_point.trim();
    if remote.is_empty() || local.is_empty() {
        "Mount Cloud Drive".to_string()
    } else {
        format!("Mount {remote} -> {}", short_folder_name(local, local))
    }
}

fn mount_path_bar<'a>(
    placeholder: &'static str,
    value: &'a str,
    locked: bool,
    icon_bytes: &'static [u8],
    tooltip: &'static str,
    on_input: fn(String) -> Message,
    on_pick: Message,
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

    let icon_btn = theme::with_tooltip(
        button(theme::icon_svg(icon_bytes, 16.0, locked))
            .on_press_maybe((!locked).then_some(on_pick))
            .style(theme::icon_button)
            .padding([6, 8]),
        if locked {
            "Locked while Cloud Drive is mounted."
        } else {
            tooltip
        },
    );

    container(
        row![input, icon_btn]
            .spacing(4)
            .align_y(Alignment::Center),
    )
    .padding([2, 4])
    .width(Length::Fill)
    .style(theme::subtle_box_style)
    .into()
}

pub fn view(app: &App) -> Element<'_, Message> {
    let is_mounted = app.active_mount.is_some();

    let title = mount_card_title(&app.mount_config.remote_path, &app.mount_config.mount_point);
    let mut header_row = row![text(title).size(16).color(theme::TEXT_PRIMARY)]
        .spacing(10)
        .align_y(Alignment::Center);
    if is_mounted {
        header_row = header_row.push(
            container(text("Connected").size(11))
                .padding([2, 8])
                .style(theme::colored_badge_style(
                    Color::from_rgb(0.11, 0.25, 0.17),
                    theme::ACCENT_SUCCESS,
                    Color::from_rgb(0.72, 0.96, 0.80),
                )),
        );
    }

    let remote_bar = mount_path_bar(
        "Cloud Remote (e.g. gdrive:)",
        &app.mount_config.remote_path,
        is_mounted,
        theme::CLOUD_SVG,
        "Choose which cloud drive or folder to mount.",
        Message::MountRemoteChanged,
        Message::OpenRemotePicker(RemotePickerTarget::MountRemote),
    );

    let mount_point_bar = mount_path_bar(
        "Mount Folder (e.g. /home/user/My Drive)",
        &app.mount_config.mount_point,
        is_mounted,
        theme::FOLDER_SVG,
        "Choose an empty local folder on your computer where the cloud drive will appear.",
        Message::MountPointChanged,
        Message::PickMountPointFolder,
    );

    let auto_mount_row = container(
        theme::with_tooltip(
            checkbox("Connect automatically when app opens", app.mount_config.auto_mount)
                .on_toggle(Message::ToggleAutoMount)
                .size(16)
                .text_size(13),
            "Automatically connect this cloud drive when the app opens.",
        ),
    )
    .width(Length::Fill)
    .center_x(Length::Fill);

    let can_mount = !is_mounted
        && !app.mount_config.remote_path.trim().is_empty()
        && !app.mount_config.mount_point.trim().is_empty();

    let action_bar: Element<'_, Message> = if is_mounted {
        row![
            theme::with_tooltip(
                button(
                    container(text("Unmount").size(14))
                        .width(Length::Fill)
                        .center_x(Length::Fill),
                )
                .on_press(Message::StopMount)
                .style(theme::button_danger_subtle)
                .width(Length::Fill)
                .padding([10, 16]),
                "Safely disconnect the mounted cloud drive from your local folder.",
            ),
            theme::with_tooltip(
                button(
                    container(text("Open Folder").size(14))
                        .width(Length::Fill)
                        .center_x(Length::Fill),
                )
                .on_press(Message::OpenMountedFolder)
                .style(theme::button_secondary)
                .width(Length::Fill)
                .padding([10, 16]),
                "Open the mounted folder in your file manager.",
            ),
        ]
        .spacing(10)
        .width(Length::Fill)
        .into()
    } else {
        theme::with_tooltip(
            button(
                container(text("Mount").size(14))
                    .width(Length::Fill)
                    .center_x(Length::Fill),
            )
            .on_press_maybe(can_mount.then_some(Message::StartMount))
            .style(theme::button_primary)
            .width(Length::Fill)
            .padding([10, 16]),
            "Connect your cloud drive to the local Mount Folder so you can browse and open files.",
        )
    };

    let form_card = container(
        container(
            column![
                container(header_row)
                    .width(Length::Fill)
                    .center_x(Length::Fill),
                remote_bar,
                mount_point_bar,
                auto_mount_row,
                action_bar,
            ]
            .spacing(10),
        )
        .padding(16)
        .max_width(820)
        .width(Length::Fill)
        .style(theme::card_style),
    )
    .width(Length::Fill)
    .center_x(Length::Fill);

    let mut content = column![form_card].spacing(14);

    if let Some(err) = &app.mount_error {
        content = content.push(
            container(text(err).size(13))
                .padding(10)
                .width(Length::Fill)
                .style(theme::error_box_style),
        );
    }

    content = content.push(
        container(monitor_view::view_mount_activity_log(app))
            .padding(12)
            .width(Length::Fill)
            .style(theme::card_style),
    );

    let body = container(content).padding([4, 16]).width(Length::Fill);

    scrollable(body)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

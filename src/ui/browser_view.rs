//! Tab 2: Remote & Local Browser with 1-click Source/Destination selection.

use crate::rclone::browser;
use crate::ui::app::{format_bytes, App, BrowserLoadState, Message};
use iced::widget::{button, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Length};

pub fn view(app: &App) -> Element<'_, Message> {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());

    let mut remotes_col = column![
        row![
            text("Remotes (rclone.conf)").size(14),
            iced::widget::horizontal_space(),
            button(text("Reload").size(12))
                .on_press(Message::RefreshRemotes)
                .style(button::secondary)
                .padding([4, 8]),
        ]
        .align_y(Alignment::Center),
        button(text("Folder Lokal (Home)").size(13))
            .on_press(Message::NavigateTo(home))
            .style(button::secondary)
            .width(Length::Fill)
            .padding([6, 10]),
    ]
    .spacing(8)
    .width(220);

    if app.remotes_loading {
        remotes_col = remotes_col.push(text("Memuat remote...").size(12));
    } else if app.remotes.is_empty() {
        remotes_col = remotes_col.push(text("Tidak ada remote ditemukan.").size(12));
    } else {
        for r in &app.remotes {
            let remote_root = format!("{r}:");
            remotes_col = remotes_col.push(
                button(text(format!("☁ {r}:")).size(13))
                    .on_press(Message::NavigateTo(remote_root))
                    .style(button::secondary)
                    .width(Length::Fill)
                    .padding([6, 10]),
            );
        }
    }

    let nav_bar = row![
        button(text("Naik").size(13))
            .on_press(Message::NavigateUp)
            .style(button::secondary)
            .padding([6, 12]),
        text_input("Path...", &app.browser_path)
            .on_input(Message::BrowserPathChanged)
            .on_submit(Message::NavigateTo(app.browser_path.clone()))
            .padding(7)
            .width(Length::Fill),
        button(text("Buka").size(13))
            .on_press(Message::NavigateTo(app.browser_path.clone()))
            .style(button::primary)
            .padding([6, 12]),
        button(text("Refresh").size(13))
            .on_press(Message::RefreshBrowser)
            .style(button::secondary)
            .padding([6, 12]),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let is_loading = matches!(app.browser_state, BrowserLoadState::Loading);
    let mut source_btn = button(text("Jadikan Sumber").size(12))
        .style(button::primary)
        .padding([5, 10]);
    let mut dest_btn = button(text("Jadikan Tujuan").size(12))
        .style(button::secondary)
        .padding([5, 10]);
    if !is_loading {
        source_btn = source_btn.on_press(Message::UseAsSource(app.browser_loaded_path.clone()));
        dest_btn = dest_btn.on_press(Message::UseAsDestination(app.browser_loaded_path.clone()));
    }
    let quick_assign = row![source_btn, dest_btn].spacing(8);

    let list_area: Element<'_, Message> = match &app.browser_state {
        BrowserLoadState::Idle => text("Pilih remote atau folder lokal.").size(13).into(),
        BrowserLoadState::Loading => text("Memuat isi direktori...").size(13).into(),
        BrowserLoadState::Error(err) => container(
            text(format!("Gagal memuat: {err}"))
                .size(13)
                .color(Color::from_rgb(1.0, 0.72, 0.72)),
        )
        .padding(10)
        .into(),
        BrowserLoadState::Loaded(entries) => {
            if entries.is_empty() {
                text("Folder kosong.").size(13).into()
            } else {
                let mut items_col = column![].spacing(4);
                for entry in entries {
                    let full_path = browser::join_path(&app.browser_loaded_path, &entry.name);
                    let size_label = if entry.is_dir {
                        "DIR".to_string()
                    } else if entry.size >= 0 {
                        format_bytes(entry.size as u64)
                    } else {
                        "-".to_string()
                    };

                    let name_btn: Element<'_, Message> = if entry.is_dir {
                        button(text(format!("[DIR] {}", entry.name)).size(13))
                            .on_press(Message::NavigateTo(full_path.clone()))
                            .style(button::text)
                            .width(Length::Fill)
                            .into()
                    } else {
                        text(format!("      {}", entry.name))
                            .size(13)
                            .width(Length::Fill)
                            .into()
                    };

                    let row_item = row![
                        name_btn,
                        text(size_label).size(12).width(80),
                        button(text("Sumber").size(11))
                            .on_press(Message::UseAsSource(full_path.clone()))
                            .style(button::secondary)
                            .padding([3, 8]),
                        button(text("Tujuan").size(11))
                            .on_press(Message::UseAsDestination(full_path))
                            .style(button::secondary)
                            .padding([3, 8]),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center);

                    items_col = items_col.push(row_item);
                }
                scrollable(items_col).height(Length::Fill).into()
            }
        }
    };

    let right_col = column![
        nav_bar,
        quick_assign,
        container(list_area)
            .padding(10)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|_| container::Style {
                background: Some(Background::Color(Color::from_rgb(0.10, 0.11, 0.14))),
                border: Border {
                    radius: 6.0.into(),
                    width: 1.0,
                    color: Color::from_rgb(0.22, 0.25, 0.30),
                },
                ..Default::default()
            }),
    ]
    .spacing(10)
    .width(Length::Fill)
    .height(Length::Fill);

    row![remotes_col, right_col]
        .spacing(16)
        .height(Length::Fill)
        .into()
}

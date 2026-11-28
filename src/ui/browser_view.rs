//! Tab 2: Remote & Local Browser with [CLOUD] prefix, dotfile filter, and scrollbar-safe layout.

use crate::rclone::browser;
use crate::ui::app::{format_bytes, App, BrowserLoadState, Message};
use crate::ui::theme;
use iced::widget::{button, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Length};

pub fn view(app: &App) -> Element<'_, Message> {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());

    let mut sidebar = column![
        row![
            text("Locations").size(15),
            iced::widget::horizontal_space(),
            button(text("Reload").size(12))
                .on_press(Message::RefreshRemotes)
                .style(theme::button_secondary)
                .padding([4, 8]),
        ]
        .align_y(Alignment::Center),
        button(text("Local Home").size(13))
            .on_press(Message::NavigateTo(home))
            .style(theme::button_secondary)
            .width(Length::Fill)
            .padding([6, 10]),
    ]
    .spacing(8)
    .width(Length::Fixed(210.0));

    if app.remotes_loading {
        sidebar = sidebar.push(
            text("Loading remotes...")
                .size(12)
                .color(theme::TEXT_MUTED),
        );
    } else if app.remotes.is_empty() {
        sidebar = sidebar.push(
            text("No rclone remotes found.")
                .size(12)
                .color(theme::TEXT_MUTED),
        );
    } else {
        for r in &app.remotes {
            let remote_root = format!("{r}:");
            sidebar = sidebar.push(
                button(text(format!("[CLOUD] {remote_root}")).size(13))
                    .on_press(Message::NavigateTo(remote_root))
                    .style(theme::button_secondary)
                    .width(Length::Fill)
                    .padding([6, 10]),
            );
        }
    }

    let hidden_label = if app.show_hidden_files {
        "Hide dotfiles"
    } else {
        "Show hidden"
    };

    let nav_bar = row![
        theme::with_tooltip(
            button(text("Up").size(13))
                .on_press(Message::NavigateUp)
                .style(theme::button_secondary)
                .padding([6, 12]),
            "Go up to the parent folder.",
        ),
        text_input("Path...", &app.browser_path)
            .on_input(Message::BrowserPathChanged)
            .on_submit(Message::NavigateTo(app.browser_path.clone()))
            .padding(7)
            .width(Length::Fill),
        theme::with_tooltip(
            button(text("Open").size(13))
                .on_press(Message::NavigateTo(app.browser_path.clone()))
                .style(theme::button_primary)
                .padding([6, 12]),
            "Open the folder path typed in the address box.",
        ),
        theme::with_tooltip(
            button(text("Refresh").size(13))
                .on_press(Message::RefreshBrowser)
                .style(theme::button_secondary)
                .padding([6, 12]),
            "Reload this folder's contents from disk or cloud.",
        ),
        theme::with_tooltip(
            button(text(hidden_label).size(12))
                .on_press(Message::ToggleShowHiddenFiles)
                .style(if app.show_hidden_files {
                    theme::button_primary
                } else {
                    theme::button_secondary
                })
                .padding([6, 10]),
            "Show or hide hidden files and folders starting with a dot (.).",
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let is_loading = matches!(app.browser_state, BrowserLoadState::Loading);
    let quick_assign = row![
        theme::with_tooltip(
            button(text("Set as Source").size(12))
                .on_press_maybe((!is_loading).then(|| Message::UseAsSource(app.browser_loaded_path.clone())))
                .style(theme::button_primary)
                .padding([5, 10]),
            "Use the currently open folder as the Source on the Transfer tab.",
        ),
        theme::with_tooltip(
            button(text("Set as Destination").size(12))
                .on_press_maybe(
                    (!is_loading).then(|| Message::UseAsDestination(app.browser_loaded_path.clone()))
                )
                .style(theme::button_secondary)
                .padding([5, 10]),
            "Use the currently open folder as the Destination on the Transfer tab.",
        ),
    ]
    .spacing(8);

    let list_area: Element<'_, Message> = match &app.browser_state {
        BrowserLoadState::Idle => text("Select a cloud remote or local folder.")
            .size(13)
            .color(theme::TEXT_MUTED)
            .into(),
        BrowserLoadState::Loading => text("Loading directory...")
            .size(13)
            .color(theme::TEXT_MUTED)
            .into(),
        BrowserLoadState::Error(err) => container(text(format!("Failed to load: {err}")).size(13))
            .padding(12)
            .width(Length::Fill)
            .style(theme::error_box_style)
            .into(),
        BrowserLoadState::Loaded(entries) => {
            let visible = browser::filter_entries(entries, app.show_hidden_files);
            if visible.is_empty() {
                let msg = if entries.is_empty() {
                    "This folder is empty."
                } else {
                    "Only hidden dotfiles are here. Click 'Show hidden' to view them."
                };
                container(text(msg).size(13).color(theme::TEXT_MUTED))
                    .padding(16)
                    .into()
            } else {
                let mut items_col = column![].spacing(4);
                for entry in visible {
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
                            .padding([4, 6])
                            .into()
                    } else {
                        text(format!("      {}", entry.name))
                            .size(13)
                            .width(Length::Fill)
                            .into()
                    };

                    let row_item = row![
                        name_btn,
                        text(size_label)
                            .size(12)
                            .font(iced::Font::MONOSPACE)
                            .width(Length::Fixed(76.0))
                            .color(theme::TEXT_MUTED),
                        button(text("Source").size(11))
                            .on_press(Message::UseAsSource(full_path.clone()))
                            .style(theme::button_secondary)
                            .padding([3, 8]),
                        button(text("Dest").size(11))
                            .on_press(Message::UseAsDestination(full_path))
                            .style(theme::button_secondary)
                            .padding([3, 8]),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center);

                    items_col = items_col.push(row_item);
                }

                // Right padding ensures the vertical scrollbar never clips the Dest button.
                scrollable(container(items_col).padding([6, 16]))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into()
            }
        }
    };

    let right_pane = column![
        nav_bar,
        quick_assign,
        container(list_area)
            .padding(4)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::subtle_box_style),
    ]
    .spacing(8)
    .width(Length::Fill)
    .height(Length::Fill);

    row![sidebar, right_pane]
        .spacing(14)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

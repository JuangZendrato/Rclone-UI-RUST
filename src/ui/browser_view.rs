//! Tab: Remote & Local File Browser with clean badges, hidden-file toggle, and uncluttered rows.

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
            theme::with_tooltip(
                button(text("Reload").size(12))
                    .on_press(Message::RefreshRemotes)
                    .style(theme::button_secondary)
                    .padding([4, 8]),
                "Reload the list of connected cloud accounts.",
            ),
        ]
        .align_y(Alignment::Center),
        theme::with_tooltip(
            button(text("Local Home").size(13))
                .on_press(Message::NavigateTo(home))
                .style(theme::button_secondary)
                .width(Length::Fill)
                .padding([6, 10]),
            "Open your local home folder.",
        ),
    ]
    .spacing(8)
    .width(Length::Fixed(210.0));

    if app.remotes_loading {
        sidebar = sidebar.push(
            text("Loading cloud accounts...")
                .size(12)
                .color(theme::TEXT_MUTED),
        );
    } else if app.remotes.is_empty() {
        sidebar = sidebar.push(
            text("No cloud accounts connected yet. Run 'rclone config' in a terminal to add one.")
                .size(12)
                .color(theme::TEXT_MUTED),
        );
    } else {
        for r in &app.remotes {
            let remote_root = format!("{r}:");
            sidebar = sidebar.push(
                theme::with_tooltip(
                    button(
                        row![
                            container(text("Cloud").size(11))
                                .padding([2, 6])
                                .style(theme::badge_style),
                            text(remote_root.clone()).size(13),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    )
                    .on_press(Message::NavigateTo(remote_root))
                    .style(theme::button_secondary)
                    .width(Length::Fill)
                    .padding([6, 10]),
                    "Browse files in this cloud account.",
                ),
            );
        }
    }

    let hidden_label = if app.show_hidden_files {
        "Hide hidden"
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
        text_input(
            "Type a local path (/home/...) or cloud path (gdrive:Folder)",
            &app.browser_path,
        )
        .on_input(Message::BrowserPathChanged)
        .on_submit(Message::NavigateTo(app.browser_path.clone()))
        .padding(7)
        .width(Length::Fill),
        theme::with_tooltip(
            button(text("Open").size(13))
                .on_press(Message::NavigateTo(app.browser_path.clone()))
                .style(theme::button_secondary)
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
            "Show or hide hidden files and folders (names starting with a dot).",
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let is_loading = matches!(app.browser_state, BrowserLoadState::Loading);
    let quick_assign = row![
        theme::with_tooltip(
            button(text("Set as Folder 1").size(12))
                .on_press_maybe(
                    (!is_loading).then(|| Message::UseAsSource(app.browser_loaded_path.clone()))
                )
                .style(theme::button_secondary)
                .padding([5, 10]),
            "Use the currently open folder as Folder 1 on the BiSync tab.",
        ),
        theme::with_tooltip(
            button(text("Set as Folder 2").size(12))
                .on_press_maybe(
                    (!is_loading)
                        .then(|| Message::UseAsDestination(app.browser_loaded_path.clone()))
                )
                .style(theme::button_secondary)
                .padding([5, 10]),
            "Use the currently open folder as Folder 2 on the BiSync tab.",
        ),
    ]
    .spacing(8);

    let list_area: Element<'_, Message> = match &app.browser_state {
        BrowserLoadState::Idle => text("Select a cloud account or local folder.")
            .size(13)
            .color(theme::TEXT_MUTED)
            .into(),
        BrowserLoadState::Loading => text("Loading folder...")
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
                    "This folder only contains hidden files. Click 'Show hidden' to view them."
                };
                container(text(msg).size(13).color(theme::TEXT_MUTED))
                    .padding(16)
                    .into()
            } else {
                let mut items_col = column![].spacing(4);
                for entry in visible {
                    let full_path = browser::join_path(&app.browser_loaded_path, &entry.name);
                    let size_label = if entry.is_dir {
                        "Folder".to_string()
                    } else if entry.size >= 0 {
                        format_bytes(entry.size as u64)
                    } else {
                        "-".to_string()
                    };

                    let name_el: Element<'_, Message> = if entry.is_dir {
                        button(
                            row![
                                container(text("Folder").size(11))
                                    .padding([2, 6])
                                    .style(theme::badge_style),
                                text(&entry.name).size(13),
                            ]
                            .spacing(8)
                            .align_y(Alignment::Center),
                        )
                        .on_press(Message::NavigateTo(full_path))
                        .style(button::text)
                        .width(Length::Fill)
                        .padding([4, 6])
                        .into()
                    } else {
                        text(&entry.name)
                            .size(13)
                            .width(Length::Fill)
                            .into()
                    };

                    let row_item = row![
                        name_el,
                        text(size_label)
                            .size(12)
                            .font(iced::Font::MONOSPACE)
                            .width(Length::Fixed(84.0))
                            .color(theme::TEXT_MUTED),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center);

                    items_col = items_col.push(row_item);
                }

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

    column![
        text("Browse Files").size(20),
        row![sidebar, right_pane]
            .spacing(14)
            .width(Length::Fill)
            .height(Length::Fill),
    ]
    .spacing(12)
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

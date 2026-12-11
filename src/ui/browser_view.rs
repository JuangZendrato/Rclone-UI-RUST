//! Tab: Remote & Local File Browser with Dolphin-inspired tree branches (`>` / `v`),
//! row selection, clickable breadcrumbs, consistent Local/Cloud pills, and aligned columns.

use crate::rclone::browser::{self, LsEntry};
use crate::ui::app::{format_bytes, App, BrowserLoadState, Message};
use crate::ui::theme;
use iced::widget::{button, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Length};
use std::path::Path;

pub fn view(app: &App) -> Element<'_, Message> {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
    let loaded = app.browser_loaded_path.trim_end_matches('/');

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
        text("Local").size(12).color(theme::TEXT_MUTED),
    ]
    .spacing(6)
    .width(Length::Fixed(220.0));

    let local_places = collect_local_places(&home);
    for (label, path) in local_places {
        let is_active = loaded == path.trim_end_matches('/');
        sidebar = sidebar.push(theme::with_tooltip(
            button(
                row![theme::local_pill(), text(label).size(13)]
                    .spacing(8)
                    .align_y(Alignment::Center),
            )
            .on_press(Message::NavigateTo(path))
            .style(theme::sidebar_item(is_active))
            .width(Length::Fill)
            .padding([6, 10]),
            "Open this local folder.",
        ));
    }

    sidebar =
        sidebar.push(container(text("Cloud").size(12).color(theme::TEXT_MUTED)).padding([4, 0]));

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
            let is_active = app.browser_loaded_path == remote_root
                || app.browser_loaded_path.starts_with(&remote_root);
            sidebar = sidebar.push(theme::with_tooltip(
                button(
                    row![theme::cloud_pill(), text(remote_root.clone()).size(13)]
                        .spacing(8)
                        .align_y(Alignment::Center),
                )
                .on_press(Message::NavigateTo(remote_root))
                .style(theme::sidebar_item(is_active))
                .width(Length::Fill)
                .padding([6, 10]),
                "Browse files in this cloud account.",
            ));
        }
    }

    let hidden_label = if app.show_hidden_files {
        "Hide hidden"
    } else {
        "Show hidden"
    };

    let open_target = if app.browser_path != app.browser_loaded_path {
        app.browser_path.clone()
    } else if let Some(selected) = &app.browser_selected_path {
        selected.clone()
    } else {
        app.browser_path.clone()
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
                .on_press(Message::NavigateTo(open_target))
                .style(theme::button_secondary)
                .padding([6, 12]),
            "Open the highlighted folder or typed path.",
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

    let breadcrumb_row: Element<'_, Message> = {
        let segments = browser::breadcrumb_segments(&app.browser_loaded_path);
        let total = segments.len();
        let mut crumbs = row![].spacing(4).align_y(Alignment::Center);
        for (idx, (label, seg_path)) in segments.into_iter().enumerate() {
            if idx > 0 {
                crumbs = crumbs.push(text(">").size(12).color(theme::TEXT_MUTED));
            }
            let is_last = idx + 1 == total;
            crumbs = crumbs.push(
                button(text(label).size(12).color(if is_last {
                    theme::TEXT_PRIMARY
                } else {
                    theme::TEXT_MUTED
                }))
                .on_press(Message::NavigateTo(seg_path))
                .style(button::text)
                .padding([2, 4]),
            );
        }
        container(
            scrollable(crumbs)
                .direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::new().width(0).scroller_width(0),
                ))
                .width(Length::Fill),
        )
        .padding([4, 10])
        .width(Length::Fill)
        .style(theme::subtle_box_style)
        .into()
    };

    let is_loading = matches!(app.browser_state, BrowserLoadState::Loading);
    let assign_target = app
        .browser_selected_path
        .as_deref()
        .unwrap_or(&app.browser_loaded_path);
    let quick_assign = row![
        text("Use in BiSync:").size(12).color(theme::TEXT_MUTED),
        text(assign_target)
            .size(12)
            .font(iced::Font::MONOSPACE)
            .color(theme::TEXT_PRIMARY)
            .width(Length::Fill),
        theme::with_tooltip(
            button(text("Set as Folder 1").size(12))
                .on_press_maybe((!is_loading).then(|| Message::UseAsSource(assign_target.to_string())))
                .style(theme::button_secondary)
                .padding([5, 10]),
            "Use the highlighted (or current) folder as Folder 1 on the BiSync tab.",
        ),
        theme::with_tooltip(
            button(text("Set as Folder 2").size(12))
                .on_press_maybe(
                    (!is_loading).then(|| Message::UseAsDestination(assign_target.to_string()))
                )
                .style(theme::button_secondary)
                .padding([5, 10]),
            "Use the highlighted (or current) folder as Folder 2 on the BiSync tab.",
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let table_header = container(
        row![
            iced::widget::Space::with_width(74),
            text("Name")
                .size(12)
                .width(Length::Fill)
                .color(theme::TEXT_MUTED),
            text("Type")
                .size(12)
                .width(Length::Fixed(116.0))
                .color(theme::TEXT_MUTED),
            text("Size")
                .size(12)
                .width(Length::Fixed(84.0))
                .color(theme::TEXT_MUTED),
            text("Modified")
                .size(12)
                .width(Length::Fixed(128.0))
                .color(theme::TEXT_MUTED),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([6, 12])
    .width(Length::Fill)
    .style(theme::card_style);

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
                let mut items_col = column![].spacing(1);
                let mut row_idx = 0usize;
                push_browser_rows(
                    app,
                    &app.browser_loaded_path,
                    entries,
                    0,
                    &mut row_idx,
                    &mut items_col,
                );

                column![
                    table_header,
                    scrollable(container(items_col).padding([2, 0]))
                        .width(Length::Fill)
                        .height(Length::Fill),
                ]
                .spacing(2)
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
            }
        }
    };

    let right_pane = column![
        nav_bar,
        breadcrumb_row,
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

fn push_browser_rows<'a>(
    app: &'a App,
    parent_path: &str,
    entries: &'a [LsEntry],
    depth: usize,
    row_idx: &mut usize,
    col: &mut iced::widget::Column<'a, Message>,
) {
    let visible = browser::filter_entries(entries, app.show_hidden_files);
    for entry in visible {
        let full_path = browser::join_path(parent_path, &entry.name);
        let type_label = entry_type_label(entry);
        let size_label = if entry.is_dir || entry.size < 0 {
            "-".to_string()
        } else {
            format_bytes(entry.size as u64)
        };
        let mod_label = format_mod_time(&entry.mod_time);
        let indent = iced::widget::Space::with_width((depth * 18) as f32);

        if entry.is_dir {
            let is_expanded = app.browser_expanded_paths.contains(&full_path);
            let is_branch_loading = app.browser_loading_branches.contains(&full_path);
            let is_selected = app.browser_selected_path.as_deref() == Some(full_path.as_str());

            let toggle_btn = theme::tree_toggle_button(
                is_expanded,
                is_branch_loading,
                Message::BrowserToggleBranch(full_path.clone()),
            );

            let select_btn = button(
                row![
                    theme::dir_pill(),
                    text(&entry.name).size(13).width(Length::Fill),
                    text(type_label)
                        .size(12)
                        .width(Length::Fixed(116.0))
                        .color(theme::TEXT_MUTED),
                    text(size_label)
                        .size(12)
                        .font(iced::Font::MONOSPACE)
                        .width(Length::Fixed(84.0))
                        .color(theme::TEXT_MUTED),
                    text(mod_label)
                        .size(12)
                        .font(iced::Font::MONOSPACE)
                        .width(Length::Fixed(128.0))
                        .color(theme::TEXT_MUTED),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .on_press(Message::BrowserSelectPath(full_path.clone()))
            .style(move |t, s| {
                if is_selected {
                    theme::sidebar_item(true)(t, s)
                } else {
                    button::text(t, s)
                }
            })
            .width(Length::Fill)
            .padding([3, 4]);

            let row_item = container(
                row![indent, toggle_btn, select_btn]
                    .spacing(4)
                    .align_y(Alignment::Center),
            )
            .padding([1, 8])
            .width(Length::Fill)
            .style(theme::table_row_style(*row_idx % 2 == 1 && !is_selected));

            *row_idx += 1;
            *col = std::mem::replace(col, column![]).push(row_item);

            if is_expanded {
                if is_branch_loading {
                    *col = std::mem::replace(col, column![]).push(
                        container(
                            row![
                                iced::widget::Space::with_width(((depth + 1) * 18 + 26) as f32),
                                text("Loading...").size(12).color(theme::TEXT_MUTED),
                            ]
                            .align_y(Alignment::Center),
                        )
                        .padding([3, 8]),
                    );
                } else if let Some(children) = app.browser_cache.get(&full_path) {
                    let visible_children = browser::filter_entries(children, app.show_hidden_files);
                    if visible_children.is_empty() {
                        *col = std::mem::replace(col, column![]).push(
                            container(
                                row![
                                    iced::widget::Space::with_width(((depth + 1) * 18 + 26) as f32),
                                    text("(empty)").size(12).color(theme::TEXT_MUTED),
                                ]
                                .align_y(Alignment::Center),
                            )
                            .padding([3, 8]),
                        );
                    } else {
                        push_browser_rows(app, &full_path, children, depth + 1, row_idx, col);
                    }
                }
            }
        } else {
            let row_item = container(
                row![
                    indent,
                    iced::widget::Space::with_width(22),
                    container(
                        row![
                            theme::file_pill(),
                            text(&entry.name).size(13).width(Length::Fill),
                            text(type_label)
                                .size(12)
                                .width(Length::Fixed(116.0))
                                .color(theme::TEXT_MUTED),
                            text(size_label)
                                .size(12)
                                .font(iced::Font::MONOSPACE)
                                .width(Length::Fixed(84.0))
                                .color(theme::TEXT_MUTED),
                            text(mod_label)
                                .size(12)
                                .font(iced::Font::MONOSPACE)
                                .width(Length::Fixed(128.0))
                                .color(theme::TEXT_MUTED),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    )
                    .padding([3, 4])
                    .width(Length::Fill),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            )
            .padding([1, 8])
            .width(Length::Fill)
            .style(theme::table_row_style(*row_idx % 2 == 1));

            *row_idx += 1;
            *col = std::mem::replace(col, column![]).push(row_item);
        }
    }
}

fn collect_local_places(home: &str) -> Vec<(&'static str, String)> {
    let mut places = vec![("Home", home.to_string())];
    for folder in ["Documents", "Downloads", "Desktop"] {
        let path = Path::new(home).join(folder);
        if path.is_dir() {
            places.push((folder, path.to_string_lossy().into_owned()));
        }
    }
    places
}

fn entry_type_label(entry: &LsEntry) -> &'static str {
    if entry.is_dir {
        return "Folder";
    }
    let ext = Path::new(&entry.name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("pdf") => "PDF document",
        Some("doc" | "docx" | "odt") => "Word document",
        Some("xls" | "xlsx" | "ods" | "csv") => "Spreadsheet",
        Some("ppt" | "pptx" | "odp") => "Presentation",
        Some("md") => "Markdown",
        Some("txt" | "log") => "Text file",
        Some("png" | "jpg" | "jpeg" | "webp" | "gif" | "svg") => "Image",
        Some("zip" | "tar" | "gz" | "xz" | "7z" | "rar") => "Archive",
        Some("mp4" | "mkv" | "webm" | "mov") => "Video",
        Some("mp3" | "flac" | "ogg" | "wav") => "Audio",
        _ if entry.size < 0 => "Cloud file",
        _ => "File",
    }
}

pub fn format_mod_time(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "-".to_string();
    }
    if let Some((date, time_part)) = trimmed.split_once('T') {
        let hhmm = time_part.get(..5).unwrap_or(time_part);
        return format!("{date} {hhmm}");
    }
    trimmed.chars().take(16).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_type_label_maps_folders_and_extensions() {
        let dir = LsEntry {
            path: "Docs".into(),
            name: "Docs".into(),
            size: -1,
            mod_time: String::new(),
            is_dir: true,
        };
        assert_eq!(entry_type_label(&dir), "Folder");

        let pdf = LsEntry {
            path: "a.pdf".into(),
            name: "a.pdf".into(),
            size: 1024,
            mod_time: String::new(),
            is_dir: false,
        };
        assert_eq!(entry_type_label(&pdf), "PDF document");

        let docx = LsEntry {
            path: "b.docx".into(),
            name: "b.docx".into(),
            size: -1,
            mod_time: String::new(),
            is_dir: false,
        };
        assert_eq!(entry_type_label(&docx), "Word document");
    }

    #[test]
    fn format_mod_time_formats_iso_timestamps_cleanly() {
        assert_eq!(
            format_mod_time("2026-11-28T23:45:12.123456Z"),
            "2026-11-28 23:45"
        );
        assert_eq!(format_mod_time(""), "-");
    }
}

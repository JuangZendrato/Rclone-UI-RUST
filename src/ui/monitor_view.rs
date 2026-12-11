//! Tab: Logs viewer with scannable category pills, collapsible command preview, and persistent history.

use crate::history::LogEntry;
use crate::ui::app::{App, LogFilter, Message};
use crate::ui::theme;
use iced::widget::{
    button, checkbox, column, container, rich_text, row, scrollable, span, text, text_input,
};
use iced::{Alignment, Color, Element, Length};

pub fn view(app: &App) -> Element<'_, Message> {
    let filter_btn = |label: &'static str, filter: LogFilter, tip: &'static str| {
        let selected = app.log_filter == filter;
        theme::with_tooltip(
            button(text(label).size(12))
                .on_press(Message::SetLogFilter(filter))
                .style(if selected {
                    theme::button_primary
                } else {
                    theme::button_secondary
                })
                .padding([4, 10]),
            tip,
        )
    };

    let visible = filtered_visible_logs(app);
    let visible_total = visible.len();
    let visible_selected_count = visible
        .iter()
        .filter(|e| app.selected_log_ids.contains(&e.id))
        .count();

    let copy_label = if visible_selected_count > 0 {
        format!("Copy Selected ({visible_selected_count})")
    } else {
        format!("Copy All ({visible_total})")
    };

    let top_n_valid = app
        .log_top_count
        .trim()
        .parse::<usize>()
        .is_ok_and(|n| n > 0)
        && visible_total > 0;
    let has_selection = !app.selected_log_ids.is_empty();

    let mut selection_bar = row![
        text("Top").size(12).color(theme::TEXT_MUTED),
        text_input("10", &app.log_top_count)
            .on_input(Message::LogTopCountChanged)
            .on_submit(Message::SelectTopLogs)
            .width(Length::Fixed(52.0))
            .padding([3, 6])
            .size(12),
        theme::with_tooltip(
            button(text("Select").size(12))
                .on_press_maybe(top_n_valid.then_some(Message::SelectTopLogs))
                .style(theme::button_secondary)
                .padding([4, 10]),
            "Select the newest N visible entries (replaces current selection).",
        ),
        theme::with_tooltip(
            button(
                container(text(copy_label).size(12))
                    .width(Length::Fill)
                    .center_x(Length::Fill),
            )
            .on_press_maybe((visible_total > 0).then_some(Message::CopyLogsToClipboard))
            .style(if visible_selected_count > 0 {
                theme::button_primary
            } else {
                theme::button_secondary
            })
            .width(Length::Fixed(126.0))
            .padding([4, 8]),
            if visible_selected_count > 0 {
                "Copy only the checked log entries in chronological order (Ctrl+C)."
            } else {
                "Copy all log entries matching the current filter."
            },
        ),
        theme::with_tooltip(
            button(text("Deselect").size(12))
                .on_press_maybe(has_selection.then_some(Message::ClearLogSelection))
                .style(move |t, s| {
                    if has_selection {
                        theme::sidebar_item(true)(t, s)
                    } else {
                        theme::button_secondary(t, s)
                    }
                })
                .padding([4, 10]),
            "Clear all selected log checkboxes (Esc).",
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    if let Some(feedback) = &app.logs_copy_feedback {
        selection_bar = selection_bar.push(text(feedback).size(12).color(theme::ACCENT_SUCCESS));
    }

    selection_bar = selection_bar
        .push(iced::widget::horizontal_space())
        .push(filter_btn(
            "Activity",
            LogFilter::Activity,
            "Show transfers, status updates, warnings, and errors (hides background cache maintenance).",
        ))
        .push(filter_btn(
            "Attention",
            LogFilter::ErrorsOnly,
            "Show only warnings and errors.",
        ))
        .push(filter_btn(
            "All",
            LogFilter::All,
            "Show all log entries, including background cache maintenance.",
        ));

    let log_content: Element<'_, Message> = if app.logs.is_empty() {
        container(
            text("No activity yet. Start a Test Run or BiSync from the BiSync tab to see live progress and logs here.")
                .size(13)
                .color(theme::TEXT_MUTED),
        )
        .padding(24)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
    } else if visible.is_empty() {
        container(
            text("No matching entries for this filter. Switch to \"All\" to see all saved logs.")
                .size(13)
                .color(theme::TEXT_MUTED),
        )
        .padding(24)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
    } else {
        let mut log_col = column![].spacing(2);
        for (idx, entry) in visible.into_iter().enumerate() {
            let is_selected = app.selected_log_ids.contains(&entry.id);
            log_col = log_col.push(render_log_row(idx, entry, is_selected, false));
        }

        scrollable(container(log_col).padding([6, 10]))
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    };

    let log_box = container(log_content)
        .padding(4)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::subtle_box_style);

    column![selection_bar, log_box]
        .spacing(12)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// Reusable (DRY) 8-row Activity Log widget for the BiSync tab.
pub fn view_bisync_dry_log(app: &App) -> Element<'_, Message> {
    view_compact_activity_log(
        app,
        filtered_bisync_logs(app),
        "BiSync activity & test run logs will appear here.",
    )
}

/// Reusable (DRY) 8-row Activity Log widget for the Mount tab.
pub fn view_mount_activity_log(app: &App) -> Element<'_, Message> {
    view_compact_activity_log(
        app,
        filtered_mount_logs(app),
        "Mount activity logs will appear here.",
    )
}

fn view_compact_activity_log<'a>(
    app: &'a App,
    visible: Vec<&'a LogEntry>,
    empty_hint: &'static str,
) -> Element<'a, Message> {
    let visible_total = visible.len();
    let visible_selected_count = visible
        .iter()
        .filter(|e| app.selected_log_ids.contains(&e.id))
        .count();
    let has_selection = visible_selected_count > 0;
    let top_n_valid = app
        .log_top_count
        .trim()
        .parse::<usize>()
        .is_ok_and(|n| n > 0)
        && visible_total > 0;

    let copy_label = if visible_selected_count > 0 {
        format!("Copy ({visible_selected_count})")
    } else {
        format!("Copy All ({visible_total})")
    };

    let mut header = row![
        text("Activity Log").size(11).color(theme::TEXT_MUTED),
        iced::widget::horizontal_space(),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    if let Some(feedback) = &app.logs_copy_feedback {
        header = header.push(text(feedback).size(11).color(theme::ACCENT_SUCCESS));
    }

    header = header
        .push(
            text_input("10", &app.log_top_count)
                .on_input(Message::LogTopCountChanged)
                .on_submit(Message::SelectTopLogs)
                .width(Length::Fixed(38.0))
                .padding([2, 5])
                .size(11),
        )
        .push(theme::with_tooltip(
            button(text("Select").size(11))
                .on_press_maybe(top_n_valid.then_some(Message::SelectTopLogs))
                .style(theme::button_secondary)
                .padding([2, 8]),
            "Select the newest N visible log entries.",
        ))
        .push(theme::with_tooltip(
            button(
                container(text(copy_label).size(11))
                    .width(Length::Fill)
                    .center_x(Length::Fill),
            )
            .on_press_maybe((visible_total > 0).then_some(Message::CopyLogsToClipboard))
            .style(if visible_selected_count > 0 {
                theme::button_primary
            } else {
                theme::button_secondary
            })
            .width(Length::Fixed(108.0))
            .padding([2, 6]),
            if visible_selected_count > 0 {
                "Copy checked log entries (Ctrl+C)."
            } else {
                "Copy all visible log entries."
            },
        ))
        .push(theme::with_tooltip(
            button(text("Deselect").size(11))
                .on_press_maybe(has_selection.then_some(Message::ClearLogSelection))
                .style(move |t, s| {
                    if has_selection {
                        theme::sidebar_item(true)(t, s)
                    } else {
                        theme::button_secondary(t, s)
                    }
                })
                .padding([2, 8]),
            "Clear all selected log checkboxes (Esc).",
        ));

    let body: Element<'_, Message> = if visible.is_empty() {
        container(text(empty_hint).size(11).color(theme::TEXT_MUTED))
            .padding([6, 8])
            .width(Length::Fill)
            .into()
    } else {
        let mut log_col = column![].spacing(1);
        for (idx, entry) in visible.into_iter().enumerate() {
            let is_selected = app.selected_log_ids.contains(&entry.id);
            log_col = log_col.push(render_log_row(idx, entry, is_selected, true));
        }
        scrollable(container(log_col).padding([2, 4]))
            .width(Length::Fill)
            .height(Length::Fixed(204.0))
            .into()
    };

    let log_box = container(body)
        .padding(2)
        .width(Length::Fill)
        .height(Length::Fixed(208.0))
        .style(theme::subtle_box_style);

    column![header, log_box].spacing(4).into()
}

fn render_log_row<'a>(
    idx: usize,
    entry: &'a LogEntry,
    is_selected: bool,
    compact: bool,
) -> Element<'a, Message> {
    let debug_entry = is_debug_entry(entry);
    let entry_id = entry.id;
    let (badge_label, bg, border, fg, msg_color, clean_msg) = log_visuals(entry, debug_entry);

    let check_size = if compact { 12.0 } else { 14.0 };
    let ts_size = if compact { 11 } else { 12 };
    let ts_width = if compact { 56.0 } else { 64.0 };
    let badge_size = if compact { 10 } else { 11 };
    let badge_width = if compact { 62.0 } else { 72.0 };
    let msg_size = if compact { 11 } else { 13 };
    let row_pad: [u16; 2] = if compact { [2, 6] } else { [5, 10] };

    let check = theme::with_tooltip(
        checkbox("", is_selected)
            .on_toggle(move |_| Message::ToggleLogSelection(entry_id))
            .size(check_size),
        "Select entry (hold Shift + click to select a range).",
    );

    let mut line_row = row![
        check,
        text(&entry.timestamp)
            .size(ts_size)
            .font(iced::Font::MONOSPACE)
            .width(Length::Fixed(ts_width))
            .color(theme::TEXT_MUTED),
        container(
            container(text(badge_label).size(badge_size))
                .width(Length::Fill)
                .center_x(Length::Fill),
        )
        .width(Length::Fixed(badge_width))
        .padding([1, 4])
        .style(theme::colored_badge_style(bg, border, fg)),
    ]
    .spacing(if compact { 6 } else { 8 })
    .align_y(Alignment::Center);

    if entry.dry_run && badge_label != "Test Run" {
        line_row = line_row.push(
            container(text("Test Run").size(10))
                .padding([1, 5])
                .style(theme::colored_badge_style(
                    Color::from_rgb(0.20, 0.17, 0.30),
                    Color::from_rgb(0.55, 0.45, 0.85),
                    Color::from_rgb(0.84, 0.78, 1.0),
                )),
        );
    }

    let message_widget: Element<'a, Message> =
        if let Some((folder_prefix, target_name, action_suffix)) = split_log_path_parts(clean_msg)
        {
            let target_color = Color::from_rgb(0.94, 0.96, 1.0);
            rich_text([
                span(folder_prefix.to_string()).color(theme::TEXT_MUTED),
                span(target_name.to_string()).color(target_color),
                span(action_suffix.to_string()).color(msg_color),
            ])
            .size(msg_size)
            .width(Length::Fill)
            .into()
        } else {
            text(clean_msg)
                .size(msg_size)
                .width(Length::Fill)
                .color(msg_color)
                .into()
        };

    container(line_row.push(message_widget))
        .padding(row_pad)
    .width(Length::Fill)
    .style(move |t| {
        let mut s = theme::table_row_style(idx % 2 == 1)(t);
        if is_selected {
            s.background = Some(iced::Background::Color(Color::from_rgb(0.15, 0.22, 0.32)));
        }
        s
    })
    .into()
}

/// Returns BiSync/transfer-relevant log entries (newest-first), hiding debug/VFS and `[Mount]` noise.
pub fn filtered_bisync_logs(app: &App) -> Vec<&LogEntry> {
    app.logs
        .iter()
        .rev()
        .filter(|entry| !is_debug_entry(entry) && !entry.message.contains("[Mount]"))
        .collect()
}

/// Returns Mount-relevant log entries (newest-first), hiding debug/VFS cache noise.
pub fn filtered_mount_logs(app: &App) -> Vec<&LogEntry> {
    app.logs
        .iter()
        .rev()
        .filter(|entry| !is_debug_entry(entry) && entry.message.contains("[Mount]"))
        .collect()
}

/// Returns currently visible log entries (newest-first) matching `app.log_filter`.
pub fn filtered_visible_logs(app: &App) -> Vec<&LogEntry> {
    app.logs
        .iter()
        .rev()
        .filter(|entry| {
            let debug_entry = is_debug_entry(entry);
            match app.log_filter {
                LogFilter::Activity => !debug_entry,
                LogFilter::ErrorsOnly => matches!(entry.level.as_str(), "error" | "warn" | "warning"),
                LogFilter::All => true,
            }
        })
        .collect()
}

fn is_debug_entry(entry: &LogEntry) -> bool {
    entry.level == "debug" || entry.message.to_ascii_lowercase().contains("vfs cache: cleaned:")
}

fn log_visuals(
    entry: &LogEntry,
    debug_entry: bool,
) -> (&'static str, Color, Color, Color, Color, &str) {
    let clean_msg = strip_source_prefix(&entry.message);
    if entry.level == "error" {
        (
            "Error",
            Color::from_rgb(0.28, 0.12, 0.14),
            theme::ACCENT_DANGER,
            Color::from_rgb(1.0, 0.78, 0.80),
            Color::from_rgb(1.0, 0.72, 0.74),
            clean_msg,
        )
    } else if matches!(entry.level.as_str(), "warn" | "warning") {
        (
            "Warning",
            Color::from_rgb(0.27, 0.18, 0.08),
            theme::ACCENT_WARNING,
            Color::from_rgb(1.0, 0.85, 0.58),
            Color::from_rgb(1.0, 0.82, 0.50),
            clean_msg,
        )
    } else if debug_entry {
        (
            "Debug",
            theme::BG_SURFACE,
            theme::BORDER_SUBTLE,
            theme::TEXT_MUTED,
            theme::TEXT_MUTED,
            clean_msg,
        )
    } else if entry.dry_run {
        (
            "Test Run",
            Color::from_rgb(0.20, 0.17, 0.30),
            Color::from_rgb(0.55, 0.45, 0.85),
            Color::from_rgb(0.84, 0.78, 1.0),
            theme::TEXT_PRIMARY,
            clean_msg,
        )
    } else if entry.message.starts_with("[Mount]") {
        (
            "Mount",
            Color::from_rgb(0.11, 0.24, 0.20),
            theme::ACCENT_SUCCESS,
            Color::from_rgb(0.62, 0.93, 0.74),
            theme::TEXT_PRIMARY,
            clean_msg,
        )
    } else if entry.message.starts_with("[Schedule]") {
        (
            "Schedule",
            Color::from_rgb(0.14, 0.20, 0.32),
            Color::from_rgb(0.36, 0.56, 0.90),
            Color::from_rgb(0.75, 0.86, 1.0),
            theme::TEXT_PRIMARY,
            clean_msg,
        )
    } else if entry.message.starts_with("[BiSync]") {
        (
            "BiSync",
            Color::from_rgb(0.12, 0.22, 0.30),
            theme::ACCENT_PRIMARY,
            Color::from_rgb(0.68, 0.89, 1.0),
            theme::TEXT_PRIMARY,
            clean_msg,
        )
    } else {
        (
            "Info",
            theme::BG_SURFACE,
            theme::BORDER_SUBTLE,
            theme::TEXT_MUTED,
            theme::TEXT_PRIMARY,
            clean_msg,
        )
    }
}

fn strip_source_prefix(msg: &str) -> &str {
    for prefix in ["[Mount] ", "[BiSync] ", "[Schedule] "] {
        if let Some(rest) = msg.strip_prefix(prefix) {
            return rest;
        }
    }
    msg
}

/// Splits `<folder_prefix/><target_name>: <action_suffix>` for 3-part visual hierarchy.
fn split_log_path_parts(msg: &str) -> Option<(&str, &str, &str)> {
    let colon_idx = msg.find(": ")?;
    let path_part = &msg[..colon_idx];
    if path_part.contains("://") {
        return None;
    }
    let slash_idx = path_part.rfind('/')?;
    let target_name = &path_part[slash_idx + 1..];
    if target_name.is_empty() {
        return None;
    }
    Some((&path_part[..=slash_idx], target_name, &msg[colon_idx..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_log_path_parts_into_folder_target_and_action() {
        let sample = "Pendaftaran, Administrasi, Tes/Daftar Advokat/26.09.22 Daftar Advokat DPN: Set directory modification time (using SetModTime)";
        assert_eq!(
            split_log_path_parts(sample),
            Some((
                "Pendaftaran, Administrasi, Tes/Daftar Advokat/",
                "26.09.22 Daftar Advokat DPN",
                ": Set directory modification time (using SetModTime)",
            ))
        );
        assert_eq!(split_log_path_parts("Transfer completed successfully"), None);
        assert_eq!(
            split_log_path_parts("Failed to bisync: prior lock file found"),
            None
        );
    }

    #[test]
    fn legacy_vfs_cache_cleaned_is_treated_as_debug() {
        let legacy = LogEntry::new(
            "00:57:32",
            "info",
            "[Mount] 2026/11/29 00:57:32 INFO  : Google drive root '': vfs cache: cleaned: objects 0",
            false,
        );
        assert!(is_debug_entry(&legacy));
        assert_eq!(log_visuals(&legacy, true).0, "Debug");
    }

    #[test]
    fn strip_source_prefix_keeps_raw_message_intact_and_cleans_display() {
        assert_eq!(
            strip_source_prefix("[Mount] Cloud drive connected"),
            "Cloud drive connected"
        );
        assert_eq!(strip_source_prefix("Plain status"), "Plain status");
    }

    #[test]
    fn filters_mount_logs_excluding_debug_and_bisync() {
        let mount_info = LogEntry::new("10:00:00", "info", "[Mount] Cloud drive connected", false);
        let mount_vfs_debug = LogEntry::new(
            "10:00:01",
            "info",
            "[Mount] 2026/12/03 10:00:01 INFO  : vfs cache: cleaned: objects 0",
            false,
        );
        let bisync_info = LogEntry::new("10:00:02", "info", "Transfer completed successfully", false);
        assert!(!is_debug_entry(&mount_info) && mount_info.message.contains("[Mount]"));
        assert!(is_debug_entry(&mount_vfs_debug));
        assert!(!bisync_info.message.contains("[Mount]"));
    }
}

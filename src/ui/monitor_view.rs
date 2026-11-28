//! Tab: Activity & Logs viewer with collapsible command preview and persistent history.

use crate::ui::app::{format_bytes, format_eta, App, LogFilter, Message};
use crate::ui::theme;
use iced::widget::{button, column, container, progress_bar, row, scrollable, text};
use iced::{Alignment, Color, Element, Length};

pub fn view(app: &App) -> Element<'_, Message> {
    let mut root = column![text("Activity & Logs").size(20)].spacing(12);

    if let Some(active) = &app.active_transfer {
        let s = &active.stats;
        let pct = if s.total_bytes > 0 {
            (s.bytes as f32 / s.total_bytes as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let tag = if active.dry_run { " [Test Run]" } else { "" };

        let mut active_box = column![
            row![
                text(format!("Syncing{tag}")).size(14).color(theme::ACCENT_PRIMARY),
                iced::widget::horizontal_space(),
                theme::with_tooltip(
                    button(text(if app.show_raw_command { "Hide Command" } else { "Show Command" }).size(12))
                        .on_press(Message::ToggleRawCommand)
                        .style(theme::button_secondary)
                        .padding([4, 10]),
                    "Show or hide the exact command being executed.",
                ),
            ]
            .align_y(Alignment::Center),
            progress_bar(0.0..=1.0, pct),
            text(format!(
                "{} / {} ({:.1}%) | Speed: {}/s | Time left: {} | Files: {}/{} | Errors: {}",
                format_bytes(s.bytes),
                format_bytes(s.total_bytes),
                pct * 100.0,
                format_bytes(s.speed as u64),
                format_eta(s.eta),
                s.transfers,
                s.total_transfers,
                s.errors
            ))
            .size(13)
            .font(iced::Font::MONOSPACE),
        ]
        .spacing(6);

        if app.show_raw_command {
            active_box = active_box.push(
                text(&active.command_preview)
                    .size(12)
                    .font(iced::Font::MONOSPACE)
                    .color(theme::TEXT_MUTED),
            );
        }

        if !s.transferring.is_empty() {
            active_box = active_box.push(text("Transferring:").size(12).color(theme::TEXT_MUTED));
            for f in s.transferring.iter().take(6) {
                active_box = active_box.push(
                    text(format!(
                        "  • {} — {}% ({}/s)",
                        f.name,
                        f.percentage,
                        format_bytes(f.speed as u64)
                    ))
                    .size(12)
                    .font(iced::Font::MONOSPACE)
                    .color(theme::TEXT_MUTED),
                );
            }
        }

        active_box = active_box.push(
            theme::with_tooltip(
                button(text("Stop Transfer").size(13))
                    .on_press(Message::StopActiveTransfer)
                    .style(theme::button_danger)
                    .padding([6, 14]),
                "Safely stop the current transfer.",
            ),
        );

        root = root.push(
            container(active_box)
                .padding(12)
                .width(Length::Fill)
                .style(theme::card_style),
        );
    } else {
        root = root.push(
            text("No transfer is currently running.")
                .size(13)
                .color(theme::TEXT_MUTED),
        );
    }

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
                .padding([5, 10]),
            tip,
        )
    };

    let toolbar = row![
        filter_btn("All", LogFilter::All, "Show all log entries."),
        filter_btn(
            "Transfers / Info",
            LogFilter::TransfersOnly,
            "Show only file transfer and status entries.",
        ),
        filter_btn(
            "Errors / Warnings",
            LogFilter::ErrorsOnly,
            "Show only warnings and errors.",
        ),
        iced::widget::horizontal_space(),
        theme::with_tooltip(
            button(text("Copy Logs").size(12))
                .on_press_maybe((!app.logs.is_empty()).then_some(Message::CopyLogsToClipboard))
                .style(theme::button_secondary)
                .padding([5, 10]),
            "Copy all saved logs to the clipboard.",
        ),
        theme::with_tooltip(
            button(text("Clear").size(12))
                .on_press_maybe((!app.logs.is_empty()).then_some(Message::ClearLogs))
                .style(theme::button_secondary)
                .padding([5, 10]),
            "Clear all saved logs from this view and your history.",
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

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
    } else {
        let mut log_col = column![].spacing(4);
        for entry in app.logs.iter().rev() {
            let matches_filter = match app.log_filter {
                LogFilter::All => true,
                LogFilter::TransfersOnly => entry.level == "info",
                LogFilter::ErrorsOnly => matches!(entry.level.as_str(), "error" | "warn" | "warning"),
            };
            if !matches_filter {
                continue;
            }
            let color = match entry.level.as_str() {
                "error" => Color::from_rgb(1.0, 0.62, 0.64),
                "warn" | "warning" => Color::from_rgb(1.0, 0.80, 0.45),
                _ => theme::TEXT_PRIMARY,
            };
            let dry_tag = if entry.dry_run { "[Test Run] " } else { "" };
            log_col = log_col.push(
                text(format!(
                    "[{}] [{}] {dry_tag}{}",
                    entry.timestamp,
                    entry.level.to_uppercase(),
                    entry.message
                ))
                .size(12)
                .font(iced::Font::MONOSPACE)
                .color(color),
            );
        }

        scrollable(container(log_col).padding([8, 16]))
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    };

    let log_box = container(log_content)
        .padding(4)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::subtle_box_style);

    root.push(toolbar)
        .push(log_box)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

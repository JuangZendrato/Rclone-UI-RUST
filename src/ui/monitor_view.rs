//! Tab 3: Transparent Live Monitor & Log Viewer (`MAX_LOG_ENTRIES = 5_000`).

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
        let dry_tag = if active.dry_run { " [DRY-RUN]" } else { "" };

        let mut active_box = column![
            text(format!("Command{dry_tag}: {}", active.command_preview))
                .size(12)
                .font(iced::Font::MONOSPACE),
            progress_bar(0.0..=1.0, pct),
            text(format!(
                "PID {}{dry_tag} | {} / {} ({:.1}%) | Speed: {}/s | ETA: {} | Files: {}/{} | Errors: {}",
                active.pid,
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
            button(text("Stop Transfer").size(13))
                .on_press(Message::StopActiveTransfer)
                .style(theme::button_danger)
                .padding([6, 14]),
        );

        root = root.push(
            container(active_box)
                .padding(12)
                .width(Length::Fill)
                .style(theme::card_style),
        );
    } else {
        root = root.push(
            text("No transfer is currently running. Session logs remain visible below.")
                .size(13)
                .color(theme::TEXT_MUTED),
        );
    }

    let filter_btn = |label: &'static str, filter: LogFilter| {
        let selected = app.log_filter == filter;
        button(text(label).size(12))
            .on_press(Message::SetLogFilter(filter))
            .style(if selected {
                theme::button_primary
            } else {
                theme::button_secondary
            })
            .padding([5, 10])
    };

    let toolbar = row![
        filter_btn("All", LogFilter::All),
        filter_btn("Transfers / Info", LogFilter::TransfersOnly),
        filter_btn("Errors / Warnings", LogFilter::ErrorsOnly),
        iced::widget::horizontal_space(),
        theme::with_tooltip(
            button(text("Copy Logs").size(12))
                .on_press_maybe((!app.logs.is_empty()).then_some(Message::CopyLogsToClipboard))
                .style(theme::button_secondary)
                .padding([5, 10]),
            "Copy all session logs to the clipboard.",
        ),
        theme::with_tooltip(
            button(text("Clear").size(12))
                .on_press_maybe((!app.logs.is_empty()).then_some(Message::ClearLogs))
                .style(theme::button_secondary)
                .padding([5, 10]),
            "Clear all saved session logs from the viewer and history.",
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let log_content: Element<'_, Message> = if app.logs.is_empty() {
        container(
            text("No activity yet. Start a Dry-Run or Transfer from the Transfer tab to see live progress and logs here.")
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
            let dry_tag = if entry.dry_run { "[DRY-RUN] " } else { "" };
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

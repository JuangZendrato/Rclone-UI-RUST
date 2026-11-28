//! Tab 3: Transparent Live Monitor & Log Viewer (`MAX_LOG_ENTRIES = 5_000`).

use crate::ui::app::{format_bytes, format_eta, App, LogFilter, Message};
use iced::widget::{button, column, container, progress_bar, row, scrollable, text};
use iced::{Alignment, Background, Border, Color, Element, Length};

pub fn view(app: &App) -> Element<'_, Message> {
    let mut root = column![text("Monitor Transaksi & Log Real-Time").size(20)].spacing(12);

    if let Some(active) = &app.active_transfer {
        let s = &active.stats;
        let pct = if s.total_bytes > 0 {
            (s.bytes as f32 / s.total_bytes as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let dry_tag = if active.dry_run { " [DRY-RUN]" } else { "" };

        let mut active_box = column![
            text(format!("Command{dry_tag}: {}", active.command_preview)).size(12),
            progress_bar(0.0..=1.0, pct),
            text(format!(
                "PID {}{dry_tag} | {} / {} ({:.1}%) | Kecepatan: {}/s | ETA: {} | File: {}/{} | Error: {}",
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
            .size(13),
        ]
        .spacing(6);

        if !s.transferring.is_empty() {
            active_box = active_box.push(text("Sedang ditransfer:").size(12));
            for f in s.transferring.iter().take(6) {
                active_box = active_box.push(
                    text(format!(
                        "  • {} — {}% ({}/s)",
                        f.name,
                        f.percentage,
                        format_bytes(f.speed as u64)
                    ))
                    .size(12),
                );
            }
        }

        root = root.push(
            container(active_box)
                .padding(12)
                .width(Length::Fill)
                .style(|_| container::Style {
                    background: Some(Background::Color(Color::from_rgb(0.10, 0.16, 0.24))),
                    border: Border {
                        radius: 6.0.into(),
                        width: 1.0,
                        color: Color::from_rgb(0.22, 0.45, 0.72),
                    },
                    ..Default::default()
                }),
        );
    } else {
        root = root.push(
            text("Tidak ada transaksi aktif saat ini. Log riwayat sesi tetap tampil di bawah.")
                .size(13)
                .color(Color::from_rgb(0.68, 0.72, 0.78)),
        );
    }

    let filter_btn = |label: &'static str, filter: LogFilter| {
        let btn = button(text(label).size(12))
            .on_press(Message::SetLogFilter(filter))
            .padding([5, 10]);
        if app.log_filter == filter {
            btn.style(button::primary)
        } else {
            btn.style(button::secondary)
        }
    };

    let controls = row![
        filter_btn("Semua", LogFilter::All),
        filter_btn("Transfer / Info", LogFilter::TransfersOnly),
        filter_btn("Error / Peringatan", LogFilter::ErrorsOnly),
        iced::widget::horizontal_space(),
        button(text("Copy Log").size(12))
            .on_press(Message::CopyLogsToClipboard)
            .style(button::secondary)
            .padding([5, 10]),
        button(text("Clear").size(12))
            .on_press(Message::ClearLogs)
            .style(button::secondary)
            .padding([5, 10]),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mut log_col = column![].spacing(3);
    for entry in app.logs.iter().rev() {
        let lvl = entry.level.to_lowercase();
        let include = match app.log_filter {
            LogFilter::All => true,
            LogFilter::TransfersOnly => lvl == "info" || lvl == "notice",
            LogFilter::ErrorsOnly => lvl == "error" || lvl == "warn" || lvl == "warning",
        };
        if !include {
            continue;
        }
        let color = match lvl.as_str() {
            "error" => Color::from_rgb(1.0, 0.55, 0.55),
            "warn" | "warning" => Color::from_rgb(1.0, 0.82, 0.45),
            _ => Color::from_rgb(0.85, 0.88, 0.92),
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
            .color(color),
        );
    }

    let log_box = container(scrollable(log_col).height(Length::Fill))
        .padding(10)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|_| container::Style {
            background: Some(Background::Color(Color::from_rgb(0.08, 0.09, 0.11))),
            border: Border {
                radius: 6.0.into(),
                width: 1.0,
                color: Color::from_rgb(0.22, 0.25, 0.30),
            },
            ..Default::default()
        });

    root.push(controls).push(log_box).height(Length::Fill).into()
}

//! Tab 1: Simple, transparent Transfer view + explicit destructive confirmation modal.

use crate::rclone::command::{TransferMode, TransferRequest};
use crate::ui::app::{App, ConfirmModal, Message};
use iced::widget::{button, column, container, row, rule, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Length};

pub fn view(app: &App) -> Element<'_, Message> {
    let source_row = row![
        text("Sumber (Source):").width(150).size(14),
        text_input("Contoh: /home/juangz/Dokumen atau goog:Backup", &app.source_input)
            .on_input(Message::SourceChanged)
            .padding(8)
            .width(Length::Fill),
        button(text("Pilih Folder").size(13))
            .on_press(Message::PickSourceFolder)
            .style(button::secondary)
            .padding([8, 12]),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let dest_row = row![
        text("Tujuan (Dest):").width(150).size(14),
        text_input("Contoh: goog:Backup/Dokumen", &app.destination_input)
            .on_input(Message::DestinationChanged)
            .padding(8)
            .width(Length::Fill),
        button(text("Pilih Folder").size(13))
            .on_press(Message::PickDestinationFolder)
            .style(button::secondary)
            .padding([8, 12]),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let mode_btn = |mode: TransferMode| {
        let selected = app.mode == mode;
        let btn = button(text(mode.label()).size(13))
            .on_press(Message::ModeSelected(mode))
            .padding([8, 14]);
        if selected {
            if mode.is_destructive() {
                btn.style(button::danger)
            } else {
                btn.style(button::primary)
            }
        } else {
            btn.style(button::secondary)
        }
    };

    let mode_row = row![
        text("Mode Transfer:").width(150).size(14),
        mode_btn(TransferMode::Copy),
        mode_btn(TransferMode::Move),
        mode_btn(TransferMode::Sync),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let preview_req = TransferRequest {
        source: app.source_input.clone(),
        destination: app.destination_input.clone(),
        mode: app.mode,
        dry_run: false,
    };
    let preview_box = container(
        column![
            text("Preview Perintah Rclone (yang akan dieksekusi nyata):").size(12).color(Color::from_rgb(0.65, 0.72, 0.80)),
            text(preview_req.preview_string()).size(13),
            text("Catatan: Rclone menyalin isi folder Sumber ke dalam folder Tujuan.").size(12).color(Color::from_rgb(0.60, 0.68, 0.75)),
        ]
        .spacing(4),
    )
    .padding(12)
    .width(Length::Fill)
    .style(|_| container::Style {
        background: Some(Background::Color(Color::from_rgb(0.11, 0.13, 0.17))),
        border: Border {
            radius: 6.0.into(),
            width: 1.0,
            color: Color::from_rgb(0.24, 0.28, 0.35),
        },
        ..Default::default()
    });

    let is_busy = app.active_transfer.is_some();
    let dry_run_btn = if is_busy {
        button(text("Test (Dry-Run)").size(14)).padding([10, 18])
    } else {
        button(text("Test (Dry-Run)").size(14))
            .on_press(Message::RequestDryRun)
            .style(button::secondary)
            .padding([10, 18])
    };
    let run_btn = if is_busy {
        button(text("Jalankan Sekarang").size(14)).padding([10, 18])
    } else {
        button(text("Jalankan Sekarang").size(14))
            .on_press(Message::RequestRun)
            .style(if app.mode.is_destructive() {
                button::danger
            } else {
                button::primary
            })
            .padding([10, 18])
    };

    let mut content = column![
        text("Transfer & Sync Sederhana").size(20),
        source_row,
        dest_row,
        mode_row,
        preview_box,
        row![dry_run_btn, run_btn].spacing(12),
    ]
    .spacing(14);

    if let Some(err) = &app.transfer_error {
        content = content.push(
            container(text(err).size(13).color(Color::from_rgb(1.0, 0.75, 0.75)))
                .padding(10)
                .width(Length::Fill)
                .style(|_| container::Style {
                    background: Some(Background::Color(Color::from_rgb(0.32, 0.10, 0.10))),
                    border: Border {
                        radius: 6.0.into(),
                        width: 1.0,
                        color: Color::from_rgb(0.75, 0.25, 0.25),
                    },
                    ..Default::default()
                }),
        );
    }

    content.into()
}

pub fn view_confirm_modal(modal: &ConfirmModal) -> Element<'_, Message> {
    let req = &modal.request;
    let action_desc = match req.mode {
        TransferMode::Sync => {
            "Mode SYNC akan MENYAMAKAN Tujuan dengan Sumber, termasuk MENGHAPUS file di Tujuan yang tidak ada di Sumber!"
        }
        TransferMode::Move => {
            "Mode MOVE akan MEMINDAHKAN file dan MENGHAPUS file asli di Sumber setelah transfer berhasil!"
        }
        TransferMode::Copy => "Mode COPY akan menyalin file ke Tujuan.",
    };

    let mut col = column![
        text("Konfirmasi Aksi Transfer").size(20).color(Color::from_rgb(1.0, 0.75, 0.35)),
        rule::Rule::horizontal(1),
        text(action_desc).size(14),
        text(format!("Sumber: {}", req.source)).size(14),
        text(format!("Tujuan: {}", req.destination)).size(14),
    ]
    .spacing(10);

    if modal.bare_remote_warning {
        col = col.push(
            container(
                text("PERINGATAN KERAS: Tujuan mengarah langsung ke ROOT remote (tanpa subfolder)! Sync ke root remote dapat menghapus seluruh isi cloud storage Anda.")
                    .size(13)
                    .color(Color::from_rgb(1.0, 0.80, 0.80)),
            )
            .padding(10)
            .style(|_| container::Style {
                background: Some(Background::Color(Color::from_rgb(0.40, 0.10, 0.10))),
                border: Border {
                    radius: 6.0.into(),
                    width: 1.0,
                    color: Color::from_rgb(0.85, 0.25, 0.25),
                },
                ..Default::default()
            }),
        );
    }

    col = col.push(
        row![
            button(text("Batal").size(14))
                .on_press(Message::ConfirmModalCancel)
                .style(button::secondary)
                .padding([10, 20]),
            button(text("Ya, Saya Paham — Jalankan").size(14))
                .on_press(Message::ConfirmModalProceed)
                .style(button::danger)
                .padding([10, 20]),
        ]
        .spacing(12),
    );

    container(col)
        .padding(24)
        .max_width(680)
        .style(|_| container::Style {
            background: Some(Background::Color(Color::from_rgb(0.14, 0.15, 0.19))),
            border: Border {
                radius: 8.0.into(),
                width: 1.0,
                color: Color::from_rgb(0.80, 0.45, 0.20),
            },
            ..Default::default()
        })
        .into()
}

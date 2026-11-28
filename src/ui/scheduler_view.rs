//! Tab 4: In-App Scheduler view with Create / Edit / Delete / Toggle / Run Now.

use crate::rclone::command::{TransferMode, TransferRequest};
use crate::ui::app::{App, Message, ScheduleForm};
use chrono::Local;
use iced::widget::{button, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Background, Border, Color, Element, Length};

pub fn view(app: &App) -> Element<'_, Message> {
    let header = row![
        text("Jadwal Otomatis (In-App Scheduler)").size(20),
        iced::widget::horizontal_space(),
        button(text("+ Tambah Jadwal").size(13))
            .on_press(Message::OpenNewScheduleForm)
            .style(button::primary)
            .padding([7, 14]),
    ]
    .align_y(Alignment::Center);

    let mut root = column![
        header,
        text("Catatan: Jadwal tetap berjalan selama aplikasi aktif (termasuk saat ditutup ke System Tray).")
            .size(12)
            .color(Color::from_rgb(0.65, 0.72, 0.78)),
    ]
    .spacing(12);

    if let Some(err) = &app.scheduler_status {
        root = root.push(text(err).size(13).color(Color::from_rgb(1.0, 0.65, 0.65)));
    }

    if let Some(form) = &app.schedule_form {
        root = root.push(view_form(form));
    }

    if app.schedules.is_empty() {
        root = root.push(
            container(text("Belum ada jadwal tersimpan. Klik '+ Tambah Jadwal' untuk membuat.").size(13))
                .padding(16)
                .width(Length::Fill),
        );
    } else {
        let mut list = column![].spacing(8);
        for job in &app.schedules {
            let next_str = job
                .next_run
                .map(|dt| dt.with_timezone(&Local).format("%d/%m %H:%M").to_string())
                .unwrap_or_else(|| "-".to_string());
            let last_str = job.last_status.as_deref().unwrap_or("Belum pernah jalan");

            let card = container(
                row![
                    column![
                        text(format!("{} [{}]", job.name, job.mode.as_str().to_uppercase())).size(15),
                        text(format!("{}  ->  {}", job.source, job.destination)).size(12),
                        text(format!(
                            "{} | Berikutnya: {} | Terakhir: {}",
                            job.schedule.label(),
                            next_str,
                            last_str
                        ))
                        .size(12)
                        .color(Color::from_rgb(0.68, 0.74, 0.80)),
                    ]
                    .spacing(4)
                    .width(Length::Fill),
                    button(text(if job.enabled { "Aktif" } else { "Nonaktif" }).size(12))
                        .on_press(Message::ToggleSchedule(job.id))
                        .style(if job.enabled {
                            button::primary
                        } else {
                            button::secondary
                        })
                        .padding([6, 10]),
                    button(text("Jalankan").size(12))
                        .on_press(Message::RunScheduleNow(job.id))
                        .style(button::secondary)
                        .padding([6, 10]),
                    button(text("Edit").size(12))
                        .on_press(Message::OpenEditScheduleForm(job.id))
                        .style(button::secondary)
                        .padding([6, 10]),
                    button(text("Hapus").size(12))
                        .on_press(Message::DeleteSchedule(job.id))
                        .style(button::danger)
                        .padding([6, 10]),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding(12)
            .width(Length::Fill)
            .style(|_| container::Style {
                background: Some(Background::Color(Color::from_rgb(0.11, 0.13, 0.17))),
                border: Border {
                    radius: 6.0.into(),
                    width: 1.0,
                    color: Color::from_rgb(0.24, 0.28, 0.34),
                },
                ..Default::default()
            });
            list = list.push(card);
        }
        root = root.push(scrollable(list).height(Length::Fill));
    }

    root.height(Length::Fill).into()
}

fn view_form(form: &ScheduleForm) -> Element<'_, Message> {
    let title = if form.editing_id.is_some() {
        "Edit Jadwal"
    } else {
        "Tambah Jadwal Baru"
    };

    let mode_btn = |m: TransferMode, label: &'static str| {
        let btn = button(text(label).size(12))
            .on_press(Message::ScheduleFormMode(m))
            .padding([5, 10]);
        if form.mode == m {
            btn.style(button::primary)
        } else {
            btn.style(button::secondary)
        }
    };

    let cadence_row: Element<'_, Message> = if form.is_daily {
        row![
            text("Jam (0-23):").size(13),
            text_input("22", &form.daily_hour)
                .on_input(Message::ScheduleFormHour)
                .width(60)
                .padding(6),
            text("Menit (0-59):").size(13),
            text_input("00", &form.daily_minute)
                .on_input(Message::ScheduleFormMinute)
                .width(60)
                .padding(6),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    } else {
        row![
            text("Setiap (menit):").size(13),
            text_input("60", &form.interval_minutes)
                .on_input(Message::ScheduleFormInterval)
                .width(80)
                .padding(6),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    };

    let preview_req = TransferRequest {
        source: form.source.clone(),
        destination: form.destination.clone(),
        mode: form.mode,
        dry_run: false,
    };

    let mut col = column![
        text(title).size(16),
        text_input("Nama jadwal (mis. Backup Dokumen)", &form.name)
            .on_input(Message::ScheduleFormName)
            .padding(6),
        text_input("Sumber", &form.source)
            .on_input(Message::ScheduleFormSource)
            .padding(6),
        text_input("Tujuan", &form.destination)
            .on_input(Message::ScheduleFormDestination)
            .padding(6),
        row![
            text("Mode:").size(13),
            mode_btn(TransferMode::Copy, "Copy"),
            mode_btn(TransferMode::Move, "Move"),
            mode_btn(TransferMode::Sync, "Sync"),
            iced::widget::horizontal_space(),
            button(text("Interval").size(12))
                .on_press(Message::ScheduleFormKind(false))
                .style(if !form.is_daily { button::primary } else { button::secondary })
                .padding([5, 10]),
            button(text("Harian").size(12))
                .on_press(Message::ScheduleFormKind(true))
                .style(if form.is_daily { button::primary } else { button::secondary })
                .padding([5, 10]),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        cadence_row,
        container(
            column![
                text("Preview Perintah Rclone:").size(11).color(Color::from_rgb(0.65, 0.72, 0.80)),
                text(preview_req.preview_string()).size(12),
            ]
            .spacing(2),
        )
        .padding(8)
        .width(Length::Fill)
        .style(|_| container::Style {
            background: Some(Background::Color(Color::from_rgb(0.10, 0.12, 0.16))),
            border: Border {
                radius: 4.0.into(),
                width: 1.0,
                color: Color::from_rgb(0.22, 0.26, 0.33),
            },
            ..Default::default()
        }),
    ]
    .spacing(8);

    if let Some(err) = &form.error {
        col = col.push(text(err).size(12).color(Color::from_rgb(1.0, 0.65, 0.65)));
    }

    col = col.push(
        row![
            button(text("Simpan Jadwal").size(13))
                .on_press(Message::SaveScheduleForm)
                .style(button::primary)
                .padding([7, 14]),
            button(text("Batal").size(13))
                .on_press(Message::CloseScheduleForm)
                .style(button::secondary)
                .padding([7, 14]),
        ]
        .spacing(8),
    );

    container(col)
        .padding(14)
        .width(Length::Fill)
        .style(|_| container::Style {
            background: Some(Background::Color(Color::from_rgb(0.13, 0.15, 0.20))),
            border: Border {
                radius: 6.0.into(),
                width: 1.0,
                color: Color::from_rgb(0.28, 0.45, 0.70),
            },
            ..Default::default()
        })
        .into()
}

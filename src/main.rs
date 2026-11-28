//! Entry point for Rclone UI RUST (`iced::daemon`).

mod history;
mod rclone;
mod scheduler;
mod tray;
mod ui;

use ui::app::App;

fn main() -> iced::Result {
    iced::daemon(App::title, App::update, App::view)
        .subscription(App::subscription)
        .theme(App::theme)
        .run_with(App::new)
}

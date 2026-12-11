//! Entry point for Rclone UI RUST (`iced::daemon`).

mod history;
mod rclone;
mod scheduler;
mod tray;
mod ui;

use ui::app::App;

fn main() -> iced::Result {
    // Avoid KWin Wayland titlebar maximize flicker with wgpu Vulkan backend.
    #[cfg(target_os = "linux")]
    if std::env::var_os("WGPU_BACKEND").is_none() {
        let is_wayland = std::env::var("XDG_SESSION_TYPE")
            .is_ok_and(|v| v.eq_ignore_ascii_case("wayland"));
        let is_kde = std::env::var("XDG_CURRENT_DESKTOP")
            .is_ok_and(|v| v.to_ascii_lowercase().contains("kde"));
        if is_wayland && is_kde {
            std::env::set_var("WGPU_BACKEND", "gl");
        }
    }

    iced::daemon(App::title, App::update, App::view)
        .subscription(App::subscription)
        .theme(App::theme)
        .run_with(App::new)
}

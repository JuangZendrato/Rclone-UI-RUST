//! Native Linux KDE Plasma system tray integration using `tray-icon` (`ksni` D-Bus backend).

use iced::futures::SinkExt;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// Actions triggered from the system tray icon or context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ShowWindow,
    Quit,
}

/// Holds the live tray icon handle so it stays registered for the lifetime of the daemon.
pub struct TrayHandle {
    _tray: TrayIcon,
}

/// Creates a 32x32 RGBA tray icon with `Show Window` and `Quit` menu items.
pub fn init_tray() -> Result<(TrayHandle, String, String), String> {
    let show_item = MenuItem::new("Show Window", true, None);
    let quit_item = MenuItem::new("Quit", true, None);
    let show_id = show_item.id().0.clone();
    let quit_id = quit_item.id().0.clone();

    let menu = Menu::new();
    menu.append(&show_item)
        .map_err(|e| format!("Failed to add tray menu item: {e}"))?;
    menu.append(&quit_item)
        .map_err(|e| format!("Failed to add tray menu item: {e}"))?;

    let icon = build_tray_icon()?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("Rclone UI RUST")
        .with_icon(icon)
        .build()
        .map_err(|e| format!("Failed to create system tray (ksni): {e}"))?;

    Ok((TrayHandle { _tray: tray }, show_id, quit_id))
}

/// Streams tray menu & click events into `iced::Subscription`.
pub fn tray_subscription(
    show_id: String,
    quit_id: String,
) -> impl iced::futures::Stream<Item = TrayAction> {
    iced::stream::channel(32, move |mut sender| async move {
        let menu_rx = MenuEvent::receiver();
        let tray_rx = TrayIconEvent::receiver();

        loop {
            while let Ok(event) = menu_rx.try_recv() {
                if event.id.0 == show_id {
                    let _ = sender.send(TrayAction::ShowWindow).await;
                } else if event.id.0 == quit_id {
                    let _ = sender.send(TrayAction::Quit).await;
                }
            }
            while let Ok(event) = tray_rx.try_recv() {
                if matches!(event, TrayIconEvent::Click { .. } | TrayIconEvent::DoubleClick { .. }) {
                    let _ = sender.send(TrayAction::ShowWindow).await;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(120)).await;
        }
    })
}

fn build_tray_icon() -> Result<Icon, String> {
    let rgba = include_bytes!("../assets/icon-64.rgba").to_vec();
    Icon::from_rgba(rgba, 64, 64)
        .map_err(|e| format!("Failed to build tray icon: {e}"))
}

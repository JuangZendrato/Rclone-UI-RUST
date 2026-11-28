//! Calm, minimalist dark theme (`#1e1e2e` / `#262637` / `#3daee9`) for Rclone UI RUST.

use iced::widget::{button, container, text, tooltip};
use iced::{Background, Border, Color, Element, Theme};
use std::sync::LazyLock;

pub const BG_WINDOW: Color = Color::from_rgb(0.118, 0.118, 0.180); // #1e1e2e
pub const BG_SURFACE: Color = Color::from_rgb(0.149, 0.149, 0.216); // #262637
pub const BG_SUBTLE: Color = Color::from_rgb(0.094, 0.094, 0.145); // #181825
pub const BORDER_SUBTLE: Color = Color::from_rgb(0.192, 0.196, 0.267); // #313244
pub const TEXT_PRIMARY: Color = Color::from_rgb(0.804, 0.839, 0.957); // #cdd6f4
pub const TEXT_MUTED: Color = Color::from_rgb(0.651, 0.678, 0.784); // #a6adc8
pub const ACCENT_PRIMARY: Color = Color::from_rgb(0.239, 0.682, 0.914); // #3daee9
pub const ACCENT_SUCCESS: Color = Color::from_rgb(0.153, 0.682, 0.376); // #27ae60
pub const ACCENT_WARNING: Color = Color::from_rgb(0.965, 0.455, 0.0); // #f67400
pub const ACCENT_DANGER: Color = Color::from_rgb(0.855, 0.267, 0.325); // #da4453

static APP_THEME: LazyLock<Theme> = LazyLock::new(|| {
    Theme::custom(
        "Rclone UI Minimal Dark".to_string(),
        iced::theme::Palette {
            background: BG_WINDOW,
            text: TEXT_PRIMARY,
            primary: ACCENT_PRIMARY,
            success: ACCENT_SUCCESS,
            danger: ACCENT_DANGER,
        },
    )
});

/// Returns the cached custom dark theme.
pub fn app_theme() -> Theme {
    APP_THEME.clone()
}

/// Standard surface card with subtle 1px border and 6px radius.
pub fn card_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_SURFACE)),
        border: Border {
            radius: 6.0.into(),
            width: 1.0,
            color: BORDER_SUBTLE,
        },
        text_color: Some(TEXT_PRIMARY),
        ..Default::default()
    }
}

/// Recessed subtle box for summaries, logs, and previews.
pub fn subtle_box_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_SUBTLE)),
        border: Border {
            radius: 6.0.into(),
            width: 1.0,
            color: BORDER_SUBTLE,
        },
        text_color: Some(TEXT_PRIMARY),
        ..Default::default()
    }
}

/// Alert container for errors or destructive warnings.
pub fn error_box_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgb(0.24, 0.11, 0.13))),
        border: Border {
            radius: 6.0.into(),
            width: 1.0,
            color: ACCENT_DANGER,
        },
        text_color: Some(Color::from_rgb(1.0, 0.82, 0.84)),
        ..Default::default()
    }
}

fn solid_button_style(base: Color, text: Color, status: button::Status) -> button::Style {
    let (bg, fg, border_color) = match status {
        button::Status::Active => (base, text, base),
        button::Status::Hovered => (
            Color::from_rgba(base.r, base.g, base.b, 0.88),
            text,
            TEXT_PRIMARY,
        ),
        button::Status::Pressed => (
            Color::from_rgba(base.r, base.g, base.b, 0.75),
            text,
            base,
        ),
        button::Status::Disabled => (
            Color::from_rgb(0.18, 0.19, 0.25),
            Color::from_rgb(0.45, 0.47, 0.56),
            BORDER_SUBTLE,
        ),
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: fg,
        border: Border {
            radius: 6.0.into(),
            width: 1.0,
            color: border_color,
        },
        ..Default::default()
    }
}

pub fn button_primary(_theme: &Theme, status: button::Status) -> button::Style {
    solid_button_style(ACCENT_PRIMARY, BG_SUBTLE, status)
}

pub fn button_danger(_theme: &Theme, status: button::Status) -> button::Style {
    solid_button_style(ACCENT_DANGER, Color::WHITE, status)
}

pub fn button_secondary(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, fg, border_color) = match status {
        button::Status::Active => (BG_SURFACE, TEXT_PRIMARY, BORDER_SUBTLE),
        button::Status::Hovered => (Color::from_rgb(0.20, 0.21, 0.30), TEXT_PRIMARY, ACCENT_PRIMARY),
        button::Status::Pressed => (BG_SUBTLE, TEXT_PRIMARY, ACCENT_PRIMARY),
        button::Status::Disabled => (
            Color::from_rgb(0.14, 0.14, 0.20),
            Color::from_rgb(0.42, 0.44, 0.52),
            BORDER_SUBTLE,
        ),
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: fg,
        border: Border {
            radius: 6.0.into(),
            width: 1.0,
            color: border_color,
        },
        ..Default::default()
    }
}

/// Pill badge container for subtle status/type tags (`Folder`, `Cloud`, `Active`, `Paused`).
pub fn badge_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_SUBTLE)),
        border: Border {
            radius: 4.0.into(),
            width: 1.0,
            color: BORDER_SUBTLE,
        },
        text_color: Some(TEXT_MUTED),
        ..Default::default()
    }
}

/// Dedicated top-bar navigation tab style so tabs never compete visually with primary CTAs.
pub fn tab_button(is_active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        let (bg, fg, border_color) = if is_active {
            (BG_SURFACE, TEXT_PRIMARY, ACCENT_PRIMARY)
        } else {
            match status {
                button::Status::Hovered => (BG_SURFACE, TEXT_PRIMARY, BORDER_SUBTLE),
                button::Status::Pressed => (BG_SUBTLE, TEXT_PRIMARY, ACCENT_PRIMARY),
                _ => (BG_WINDOW, TEXT_MUTED, Color::TRANSPARENT),
            }
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: fg,
            border: Border {
                radius: 6.0.into(),
                width: if is_active { 1.5 } else { 1.0 },
                color: border_color,
            },
            ..Default::default()
        }
    }
}

/// Wraps any widget with a calm dark hover tooltip so everyday users understand every button.
pub fn with_tooltip<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    tip: &'a str,
) -> Element<'a, Message> {
    tooltip(
        content,
        container(text(tip).size(12).color(TEXT_PRIMARY))
            .padding([6, 10])
            .max_width(340)
            .style(card_style),
        tooltip::Position::Bottom,
    )
    .gap(6)
    .into()
}

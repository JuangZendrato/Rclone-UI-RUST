//! Calm, minimalist dark theme (`#1e1e2e` / `#262637` / `#3daee9`) for Rclone UI RUST.

use iced::widget::{button, container, svg, text, tooltip};
use iced::{Background, Border, Color, Element, Length, Theme};
use std::sync::LazyLock;

pub const BG_WINDOW: Color = Color::from_rgb(0.118, 0.118, 0.180); // #1e1e2e
pub const BG_SURFACE: Color = Color::from_rgb(0.149, 0.149, 0.216); // #262637
pub const BG_HOVER: Color = Color::from_rgb(0.20, 0.21, 0.30);
pub const BG_SUBTLE: Color = Color::from_rgb(0.094, 0.094, 0.145); // #181825
pub const BORDER_SUBTLE: Color = Color::from_rgb(0.192, 0.196, 0.267); // #313244
pub const TEXT_PRIMARY: Color = Color::from_rgb(0.804, 0.839, 0.957); // #cdd6f4
pub const TEXT_MUTED: Color = Color::from_rgb(0.651, 0.678, 0.784); // #a6adc8
pub const ACCENT_PRIMARY: Color = Color::from_rgb(0.239, 0.682, 0.914); // #3daee9
pub const ACCENT_SUCCESS: Color = Color::from_rgb(0.153, 0.682, 0.376); // #27ae60
pub const ACCENT_WARNING: Color = Color::from_rgb(0.965, 0.455, 0.0); // #f67400
pub const ACCENT_DANGER: Color = Color::from_rgb(0.855, 0.267, 0.325); // #da4453

pub const FOLDER_SVG: &[u8] = include_bytes!("../../assets/folder.svg");
pub const CLOUD_SVG: &[u8] = include_bytes!("../../assets/cloud.svg");

/// Shared DRY helper for crisp, uniformly sized SVG icons.
pub fn icon_svg<'a>(
    bytes: &'static [u8],
    size: f32,
    dimmed: bool,
) -> svg::Svg<'a, Theme> {
    svg(svg::Handle::from_memory(bytes))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_t, _s| svg::Style {
            color: dimmed.then_some(TEXT_MUTED),
        })
}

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
        background: Some(Background::Color(Color::from_rgb(0.18, 0.19, 0.27))),
        border: Border {
            radius: 4.0.into(),
            width: 1.0,
            color: Color::from_rgb(0.28, 0.30, 0.40),
        },
        text_color: Some(TEXT_MUTED),
        ..Default::default()
    }
}

/// Colored pill badge container for scannable category/status tags.
pub fn colored_badge_style(
    bg: Color,
    border: Color,
    fg: Color,
) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        background: Some(Background::Color(bg)),
        border: Border {
            radius: 4.0.into(),
            width: 1.0,
            color: border,
        },
        text_color: Some(fg),
        ..Default::default()
    }
}

/// Subtle alternating row background for file tables and activity lists.
pub fn table_row_style(striped: bool) -> impl Fn(&Theme) -> container::Style {
    move |_theme: &Theme| container::Style {
        background: if striped {
            Some(Background::Color(Color::from_rgb(0.125, 0.129, 0.192)))
        } else {
            None
        },
        border: Border {
            radius: 4.0.into(),
            width: 0.0,
            color: Color::TRANSPARENT,
        },
        text_color: Some(TEXT_PRIMARY),
        ..Default::default()
    }
}

/// Sidebar location button with clear active highlight (Dolphin-style Places).
pub fn sidebar_item(is_active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        let (bg, fg, border_color) = if is_active {
            (
                Color::from_rgb(0.16, 0.25, 0.36),
                TEXT_PRIMARY,
                ACCENT_PRIMARY,
            )
        } else {
            match status {
                button::Status::Hovered => (
                    Color::from_rgb(0.18, 0.19, 0.27),
                    TEXT_PRIMARY,
                    BORDER_SUBTLE,
                ),
                button::Status::Pressed => (BG_SUBTLE, TEXT_PRIMARY, ACCENT_PRIMARY),
                _ => (BG_SURFACE, TEXT_PRIMARY, BORDER_SUBTLE),
            }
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
}

/// Dedicated top-bar navigation tab style (flat underline aesthetic, never competing with CTAs).
pub fn tab_button(is_active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        let (bg, fg) = if is_active {
            (BG_SURFACE, TEXT_PRIMARY)
        } else {
            match status {
                button::Status::Hovered => (BG_SURFACE, TEXT_PRIMARY),
                button::Status::Pressed => (BG_SUBTLE, TEXT_PRIMARY),
                _ => (Color::TRANSPARENT, TEXT_MUTED),
            }
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: fg,
            border: Border {
                radius: 4.0.into(),
                width: 0.0,
                color: Color::TRANSPARENT,
            },
            ..Default::default()
        }
    }
}

/// Subtle hover-reactive icon/inline-title button style.
pub fn icon_button(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, border_color, fg) = match status {
        button::Status::Hovered => (BG_HOVER, BORDER_SUBTLE, TEXT_PRIMARY),
        button::Status::Pressed => (BG_SUBTLE, ACCENT_PRIMARY, TEXT_PRIMARY),
        button::Status::Disabled => (Color::TRANSPARENT, Color::TRANSPARENT, TEXT_MUTED),
        _ => (Color::TRANSPARENT, Color::TRANSPARENT, TEXT_PRIMARY),
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: fg,
        border: Border {
            radius: 5.0.into(),
            width: 1.0,
            color: border_color,
        },
        ..Default::default()
    }
}

/// Circular 32x32 icon button (used for Swap Folders).
pub fn circle_icon_button(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, border_color, fg) = match status {
        button::Status::Hovered => (BG_HOVER, TEXT_MUTED, TEXT_PRIMARY),
        button::Status::Pressed => (BG_SUBTLE, ACCENT_PRIMARY, TEXT_PRIMARY),
        button::Status::Disabled => (BG_SUBTLE, BORDER_SUBTLE, TEXT_MUTED),
        _ => (Color::from_rgb(0.20, 0.21, 0.28), BORDER_SUBTLE, TEXT_PRIMARY),
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: fg,
        border: Border {
            radius: 16.0.into(),
            width: 1.0,
            color: border_color,
        },
        ..Default::default()
    }
}

/// Calm non-CTA accented button: dark `BG_SURFACE` at rest with soft colored text,
/// and vivid accent fill on hover/press.
pub fn button_accent_subtle(
    rest_fg: Color,
    hover_bg: Color,
    hover_fg: Color,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        let (bg, fg, border_color) = match status {
            button::Status::Hovered => (hover_bg, hover_fg, hover_bg),
            button::Status::Pressed => (
                Color::from_rgba(hover_bg.r * 0.85, hover_bg.g * 0.85, hover_bg.b * 0.85, 1.0),
                hover_fg,
                hover_bg,
            ),
            button::Status::Disabled => (BG_SUBTLE, TEXT_MUTED, BORDER_SUBTLE),
            _ => (BG_SURFACE, rest_fg, BORDER_SUBTLE),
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
}

/// Calm non-CTA destructive button: muted red text at rest, full danger fill on hover.
pub fn button_danger_subtle(theme: &Theme, status: button::Status) -> button::Style {
    button_accent_subtle(
        Color::from_rgb(0.86, 0.48, 0.52),
        ACCENT_DANGER,
        Color::WHITE,
    )(theme, status)
}

/// Floating dropdown popover card with subtle border and shadow.
pub fn dropdown_card_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_SURFACE)),
        border: Border {
            radius: 8.0.into(),
            width: 1.0,
            color: Color::from_rgb(0.26, 0.27, 0.36),
        },
        text_color: Some(TEXT_PRIMARY),
        shadow: iced::Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.45),
            offset: iced::Vector::new(0.0, 6.0),
            blur_radius: 16.0,
        },
    }
}

/// Elevated subtle trigger style for dropdowns so they read as interactive without competing with CTAs.
pub fn dropdown_trigger(is_open: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme: &Theme, status: button::Status| {
        if is_open {
            return button_primary(_theme, status);
        }
        let (bg, fg, border_color) = match status {
            button::Status::Disabled => (BG_SUBTLE, TEXT_MUTED, BORDER_SUBTLE),
            button::Status::Hovered => (
                Color::from_rgb(0.22, 0.23, 0.33),
                TEXT_PRIMARY,
                Color::from_rgb(0.34, 0.36, 0.48),
            ),
            button::Status::Pressed => (BG_SUBTLE, TEXT_PRIMARY, ACCENT_PRIMARY),
            _ => (
                Color::from_rgb(0.18, 0.19, 0.27),
                TEXT_PRIMARY,
                Color::from_rgb(0.28, 0.30, 0.40),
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
}

/// Thin chip wrapper around folder/cloud path pairs on Saved BiSync Schedule cards.
pub fn path_chip_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_SUBTLE)),
        border: Border {
            radius: 5.0.into(),
            width: 1.0,
            color: BORDER_SUBTLE,
        },
        text_color: Some(TEXT_PRIMARY),
        ..Default::default()
    }
}

/// Small 8x8 colored status dot (`●`) for schedule health indicators.
pub fn status_dot<'a, Message: 'a>(color: Color) -> Element<'a, Message> {
    container(iced::widget::Space::new(8, 8))
        .width(Length::Fixed(8.0))
        .height(Length::Fixed(8.0))
        .style(move |_| container::Style {
            background: Some(Background::Color(color)),
            border: Border {
                radius: 4.0.into(),
                width: 0.0,
                color: Color::TRANSPARENT,
            },
            ..Default::default()
        })
        .into()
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

/// Shared `[Cloud]` pill badge for remote locations in Browse and Cloud Folder Picker.
pub fn cloud_pill<'a, Message: 'a>() -> Element<'a, Message> {
    container(text("Cloud").size(11))
        .padding([2, 6])
        .style(colored_badge_style(
            Color::from_rgb(0.12, 0.20, 0.32),
            ACCENT_PRIMARY,
            Color::from_rgb(0.72, 0.90, 1.0),
        ))
        .into()
}

/// Shared `[Local]` pill badge for local locations in Browse.
pub fn local_pill<'a, Message: 'a>() -> Element<'a, Message> {
    container(text("Local").size(11))
        .padding([2, 6])
        .style(colored_badge_style(
            Color::from_rgb(0.11, 0.22, 0.24),
            Color::from_rgb(0.22, 0.56, 0.62),
            Color::from_rgb(0.68, 0.90, 0.94),
        ))
        .into()
}

/// Shared `[DIR]` fixed-width pill badge for folder rows in Browse and Cloud Folder Picker.
pub fn dir_pill<'a, Message: 'a>() -> Element<'a, Message> {
    container(
        container(text("DIR").size(10))
            .width(Length::Fill)
            .center_x(Length::Fill),
    )
    .width(Length::Fixed(40.0))
    .padding([2, 4])
    .style(colored_badge_style(
        Color::from_rgb(0.13, 0.22, 0.34),
        ACCENT_PRIMARY,
        Color::from_rgb(0.68, 0.89, 1.0),
    ))
    .into()
}

/// Shared `[FILE]` fixed-width pill badge for file rows in Browse.
pub fn file_pill<'a, Message: 'a>() -> Element<'a, Message> {
    container(
        container(text("FILE").size(10))
            .width(Length::Fill)
            .center_x(Length::Fill),
    )
    .width(Length::Fixed(40.0))
    .padding([2, 4])
    .style(badge_style)
    .into()
}

/// Shared `>` / `v` / `...` tree branch toggle button for Browse and Cloud Folder Picker.
pub fn tree_toggle_button<'a, Message: Clone + 'a>(
    is_expanded: bool,
    is_loading: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let label = if is_loading {
        "..."
    } else if is_expanded {
        "v"
    } else {
        ">"
    };
    button(
        container(text(label).size(11).color(TEXT_MUTED))
            .width(Length::Fill)
            .center_x(Length::Fill),
    )
    .on_press(on_press)
    .style(button::text)
    .width(Length::Fixed(22.0))
    .padding([2, 0])
    .into()
}

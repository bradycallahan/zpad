//! Zpad Design System color tokens and theme builders.
//!
//! All colors here mirror `docs/DESIGN_SYSTEM.md` (*Zpad Slate* and *Zpad Paper*).

use iced::border::Radius;
use iced::theme::Palette as IcedPalette;
use iced::widget::{button, container, text_input};
use iced::{Background, Border, Color, Shadow, Theme, Vector, color};
use zpad_session::ThemeMode;

/// Spacing and layout constants (4 px base grid) from `docs/DESIGN_SYSTEM.md`.
pub mod metrics {
    pub const TITLE_BAR_HEIGHT: f32 = 34.0;
    pub const TAB_BAR_HEIGHT: f32 = 32.0;
    pub const STATUS_BAR_HEIGHT: f32 = 24.0;
    pub const SEARCH_RESULTS_HEIGHT: f32 = 186.0;
    pub const DEFAULT_EDITOR_FONT_SIZE: f32 = 14.0;
    pub const UI_FONT_SIZE: f32 = 12.5;
    pub const CAPTION_FONT_SIZE: f32 = 11.5;
}

/// Complete semantic color palette for a Zpad theme.
#[derive(Debug, Clone, Copy)]
pub struct ZpadPalette {
    pub bg_canvas: Color,
    pub bg_chrome: Color,
    pub bg_elevated: Color,
    pub bg_hover: Color,
    pub bg_gutter: Color,
    pub bg_active_line: Color,
    pub bg_selection: Color,
    pub bg_match: Color,
    pub bg_match_active: Color,
    pub diff_added_bg: Color,
    pub diff_removed_bg: Color,
    pub border_subtle: Color,
    pub border_focus: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub accent_primary: Color,
    pub accent_hover: Color,
    pub status_dirty: Color,
    pub status_success: Color,
    pub status_warning: Color,
    pub status_error: Color,
}

impl ZpadPalette {
    /// *Zpad Slate* (Dark theme, default).
    pub const SLATE_DARK: Self = Self {
        bg_canvas: color!(0x111520),
        bg_chrome: color!(0x161B26),
        bg_elevated: color!(0x1E2636),
        bg_hover: color!(0x252F44),
        bg_gutter: color!(0x131824),
        bg_active_line: color!(0x1B2233),
        bg_selection: Color::from_rgba(0.149, 0.310, 0.471, 0.55),
        bg_match: Color::from_rgba(0.976, 0.451, 0.086, 0.24),
        bg_match_active: Color::from_rgba(0.976, 0.451, 0.086, 0.52),
        diff_added_bg: Color::from_rgba(0.133, 0.773, 0.369, 0.14),
        diff_removed_bg: Color::from_rgba(0.937, 0.267, 0.267, 0.15),
        border_subtle: color!(0x263044),
        border_focus: color!(0xF97316),
        text_primary: color!(0xE6ECF5),
        text_secondary: color!(0x94A3B8),
        text_muted: color!(0x55647D),
        accent_primary: color!(0xF97316),
        accent_hover: color!(0xFB923C),
        status_dirty: color!(0xFB923C),
        status_success: color!(0x22C55E),
        status_warning: color!(0xEAB308),
        status_error: color!(0xEF4444),
    };

    /// *Zpad Paper* (Light theme).
    pub const PAPER_LIGHT: Self = Self {
        bg_canvas: color!(0xFAFBFD),
        bg_chrome: color!(0xEFF2F7),
        bg_elevated: color!(0xFFFFFF),
        bg_hover: color!(0xE2E8F0),
        bg_gutter: color!(0xF4F6FA),
        bg_active_line: color!(0xF1F5FB),
        bg_selection: Color::from_rgba(0.749, 0.859, 0.996, 0.75),
        bg_match: Color::from_rgba(0.992, 0.729, 0.455, 0.45),
        bg_match_active: Color::from_rgba(0.976, 0.451, 0.086, 0.42),
        diff_added_bg: Color::from_rgba(0.086, 0.639, 0.290, 0.13),
        diff_removed_bg: Color::from_rgba(0.863, 0.149, 0.149, 0.12),
        border_subtle: color!(0xCBD5E1),
        border_focus: color!(0xEA580C),
        text_primary: color!(0x0F172A),
        text_secondary: color!(0x475569),
        text_muted: color!(0x94A3B8),
        accent_primary: color!(0xEA580C),
        accent_hover: color!(0xF97316),
        status_dirty: color!(0xEA580C),
        status_success: color!(0x16A34A),
        status_warning: color!(0xCA8A04),
        status_error: color!(0xDC2626),
    };

    pub const fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::SlateDark => Self::SLATE_DARK,
            ThemeMode::PaperLight => Self::PAPER_LIGHT,
        }
    }

    pub fn iced_theme(self, mode: ThemeMode) -> Theme {
        let name = match mode {
            ThemeMode::SlateDark => "Zpad Slate",
            ThemeMode::PaperLight => "Zpad Paper",
        };
        Theme::custom(
            name,
            IcedPalette {
                background: self.bg_canvas,
                text: self.text_primary,
                primary: self.accent_primary,
                success: self.status_success,
                warning: self.status_warning,
                danger: self.status_error,
            },
        )
    }
}

pub fn window_frame_style(p: ZpadPalette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.bg_canvas)),
        border: Border {
            color: p.border_subtle,
            width: 1.0,
            radius: Radius::default(),
        },
        text_color: Some(p.text_primary),
        ..Default::default()
    }
}

pub fn chrome_bar_style(p: ZpadPalette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.bg_chrome)),
        text_color: Some(p.text_primary),
        ..Default::default()
    }
}

pub fn canvas_surface_style(p: ZpadPalette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.bg_canvas)),
        text_color: Some(p.text_primary),
        ..Default::default()
    }
}

pub fn menu_popup_style(p: ZpadPalette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.bg_elevated)),
        border: Border {
            color: p.border_subtle,
            width: 1.0,
            radius: Radius::from(6.0),
        },
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.38),
            offset: Vector::new(0.0, 8.0),
            blur_radius: 20.0,
        },
        text_color: Some(p.text_primary),
        ..Default::default()
    }
}

pub fn diff_row_style(bg: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(bg)),
        ..Default::default()
    }
}

pub fn divider_style(p: ZpadPalette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.border_subtle)),
        ..Default::default()
    }
}

pub fn accent_rule_style(p: ZpadPalette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.accent_primary)),
        ..Default::default()
    }
}

pub fn menu_trigger_style(
    p: ZpadPalette,
    open: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let bg = if open {
            Some(Background::Color(p.bg_elevated))
        } else {
            match status {
                button::Status::Hovered | button::Status::Pressed => {
                    Some(Background::Color(p.bg_hover))
                }
                _ => None,
            }
        };
        button::Style {
            background: bg,
            text_color: if open {
                p.text_primary
            } else {
                p.text_secondary
            },
            border: Border {
                radius: Radius::from(4.0),
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

pub fn menu_item_style(p: ZpadPalette) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let bg = match status {
            button::Status::Hovered | button::Status::Pressed => {
                Some(Background::Color(p.bg_hover))
            }
            _ => None,
        };
        button::Style {
            background: bg,
            text_color: p.text_primary,
            border: Border {
                radius: Radius::from(4.0),
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

pub fn palette_row_style(
    p: ZpadPalette,
    selected: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let bg = if selected {
            Some(Background::Color(p.bg_hover))
        } else {
            match status {
                button::Status::Hovered | button::Status::Pressed => {
                    Some(Background::Color(p.bg_active_line))
                }
                _ => None,
            }
        };
        button::Style {
            background: bg,
            text_color: p.text_primary,
            border: Border {
                radius: Radius::from(4.0),
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

pub fn window_control_style(
    p: ZpadPalette,
    is_close: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let (bg, fg) = match status {
            button::Status::Hovered | button::Status::Pressed if is_close => {
                (Some(Background::Color(color!(0xC42B1C))), Color::WHITE)
            }
            button::Status::Hovered | button::Status::Pressed => {
                (Some(Background::Color(p.bg_hover)), p.text_primary)
            }
            _ => (None, p.text_secondary),
        };
        button::Style {
            background: bg,
            text_color: fg,
            ..Default::default()
        }
    }
}

pub fn tab_button_style(
    p: ZpadPalette,
    active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let bg = if active {
            p.bg_canvas
        } else {
            match status {
                button::Status::Hovered | button::Status::Pressed => p.bg_hover,
                _ => p.bg_chrome,
            }
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active {
                p.text_primary
            } else {
                p.text_secondary
            },
            border: Border::default(),
            ..Default::default()
        }
    }
}

pub fn subtle_button_style(
    p: ZpadPalette,
    active: bool,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let bg = if active {
            match status {
                button::Status::Hovered | button::Status::Pressed => p.accent_hover,
                _ => p.accent_primary,
            }
        } else {
            match status {
                button::Status::Hovered | button::Status::Pressed => p.bg_hover,
                _ => p.bg_elevated,
            }
        };
        let fg = if active { Color::WHITE } else { p.text_primary };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: fg,
            border: Border {
                color: if active {
                    p.accent_primary
                } else {
                    p.border_subtle
                },
                width: 1.0,
                radius: Radius::from(4.0),
            },
            ..Default::default()
        }
    }
}

pub fn ghost_button_style(p: ZpadPalette) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let bg = match status {
            button::Status::Hovered | button::Status::Pressed => {
                Some(Background::Color(p.bg_hover))
            }
            _ => None,
        };
        button::Style {
            background: bg,
            text_color: p.text_secondary,
            border: Border {
                radius: Radius::from(4.0),
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

pub fn input_style(p: ZpadPalette) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_, status| {
        let border_color = match status {
            text_input::Status::Focused { .. } => p.border_focus,
            text_input::Status::Hovered => p.text_muted,
            _ => p.border_subtle,
        };
        text_input::Style {
            background: Background::Color(p.bg_canvas),
            border: Border {
                color: border_color,
                width: 1.0,
                radius: Radius::from(4.0),
            },
            icon: p.text_secondary,
            placeholder: p.text_muted,
            value: p.text_primary,
            selection: p.bg_selection,
        }
    }
}

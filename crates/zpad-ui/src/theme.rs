//! Zpad Design System color tokens, extensible theme registry, and widget styles.
//!
//! Built-in themes mirror `docs/DESIGN_SYSTEM.md` and can be extended without code changes
//! by placing JSON theme specs in `<session_parent>/themes/*.json`.

use iced::border::Radius;
use iced::theme::Palette as IcedPalette;
use iced::widget::{button, container, text_input};
use iced::{Background, Border, Color, Shadow, Theme, Vector, color};
use serde::{Deserialize, Serialize};
use std::path::Path;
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

/// Polarity of a theme (used for contrast defaults and highlight fallback).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeAppearance {
    #[default]
    Dark,
    Light,
}

impl ThemeAppearance {
    pub const fn to_session_mode(self) -> ThemeMode {
        match self {
            Self::Dark => ThemeMode::SlateDark,
            Self::Light => ThemeMode::PaperLight,
        }
    }
}

/// Complete semantic color palette for a Zpad theme.
#[derive(Debug, Clone, Copy)]
pub struct ZpadPalette {
    pub is_dark: bool,
    pub bg_canvas: Color,
    pub bg_chrome: Color,
    pub bg_elevated: Color,
    pub bg_hover: Color,
    pub bg_gutter: Color,
    pub bg_active_line: Color,
    pub bg_selection: Color,
    pub bg_match: Color,
    pub bg_match_active: Color,
    pub bg_brace_match: Color,
    pub bg_eol_pill: Color,
    pub diff_added_bg: Color,
    pub diff_removed_bg: Color,
    pub border_subtle: Color,
    pub border_focus: Color,
    pub shadow_color: Color,
    pub scrollbar_thumb: Color,
    pub scrollbar_thumb_hover: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub accent_primary: Color,
    pub accent_hover: Color,
    pub accent_fg: Color,
    pub window_close_bg: Color,
    pub window_close_fg: Color,
    pub status_dirty: Color,
    pub status_success: Color,
    pub status_warning: Color,
    pub status_error: Color,
}

impl ZpadPalette {
    /// *Zpad Slate* (Dark theme, default).
    pub const SLATE_DARK: Self = Self {
        is_dark: true,
        bg_canvas: color!(0x111520),
        bg_chrome: color!(0x161B26),
        bg_elevated: color!(0x1E2636),
        bg_hover: color!(0x252F44),
        bg_gutter: color!(0x131824),
        bg_active_line: color!(0x1B2233),
        bg_selection: Color::from_rgba(0.149, 0.310, 0.471, 0.55),
        bg_match: Color::from_rgba(0.976, 0.451, 0.086, 0.24),
        bg_match_active: Color::from_rgba(0.976, 0.451, 0.086, 0.52),
        bg_brace_match: Color::from_rgba(0.976, 0.451, 0.086, 0.22),
        bg_eol_pill: Color::from_rgba(0.333, 0.392, 0.490, 0.16),
        diff_added_bg: Color::from_rgba(0.133, 0.773, 0.369, 0.14),
        diff_removed_bg: Color::from_rgba(0.937, 0.267, 0.267, 0.15),
        border_subtle: color!(0x263044),
        border_focus: color!(0xF97316),
        shadow_color: Color::from_rgba(0.0, 0.0, 0.0, 0.40),
        scrollbar_thumb: Color::from_rgba(0.333, 0.392, 0.490, 0.45),
        scrollbar_thumb_hover: Color::from_rgba(0.580, 0.639, 0.722, 0.72),
        text_primary: color!(0xE6ECF5),
        text_secondary: color!(0x94A3B8),
        text_muted: color!(0x55647D),
        accent_primary: color!(0xF97316),
        accent_hover: color!(0xFB923C),
        accent_fg: color!(0xFFFFFF),
        window_close_bg: color!(0xC42B1C),
        window_close_fg: color!(0xFFFFFF),
        status_dirty: color!(0xFB923C),
        status_success: color!(0x22C55E),
        status_warning: color!(0xEAB308),
        status_error: color!(0xEF4444),
    };

    /// *Zpad Paper* (Light theme).
    pub const PAPER_LIGHT: Self = Self {
        is_dark: false,
        bg_canvas: color!(0xFAFBFD),
        bg_chrome: color!(0xEFF2F7),
        bg_elevated: color!(0xFFFFFF),
        bg_hover: color!(0xE2E8F0),
        bg_gutter: color!(0xF4F6FA),
        bg_active_line: color!(0xF1F5FB),
        bg_selection: Color::from_rgba(0.749, 0.859, 0.996, 0.75),
        bg_match: Color::from_rgba(0.992, 0.729, 0.455, 0.45),
        bg_match_active: Color::from_rgba(0.976, 0.451, 0.086, 0.42),
        bg_brace_match: Color::from_rgba(0.918, 0.345, 0.047, 0.16),
        bg_eol_pill: Color::from_rgba(0.580, 0.639, 0.722, 0.16),
        diff_added_bg: Color::from_rgba(0.086, 0.639, 0.290, 0.13),
        diff_removed_bg: Color::from_rgba(0.863, 0.149, 0.149, 0.12),
        border_subtle: color!(0xCBD5E1),
        border_focus: color!(0xEA580C),
        shadow_color: Color::from_rgba(0.059, 0.090, 0.165, 0.16),
        scrollbar_thumb: Color::from_rgba(0.580, 0.639, 0.722, 0.42),
        scrollbar_thumb_hover: Color::from_rgba(0.278, 0.333, 0.412, 0.65),
        text_primary: color!(0x0F172A),
        text_secondary: color!(0x475569),
        text_muted: color!(0x94A3B8),
        accent_primary: color!(0xEA580C),
        accent_hover: color!(0xF97316),
        accent_fg: color!(0xFFFFFF),
        window_close_bg: color!(0xC42B1C),
        window_close_fg: color!(0xFFFFFF),
        status_dirty: color!(0xEA580C),
        status_success: color!(0x16A34A),
        status_warning: color!(0xCA8A04),
        status_error: color!(0xDC2626),
    };

    /// *Solarized Dark* theme.
    pub const SOLARIZED_DARK: Self = Self {
        bg_canvas: color!(0x002B36),
        bg_chrome: color!(0x073642),
        bg_elevated: color!(0x0B3E4B),
        bg_hover: color!(0x134B59),
        bg_gutter: color!(0x03303B),
        bg_active_line: color!(0x073642),
        bg_selection: Color::from_rgba(0.149, 0.545, 0.824, 0.34),
        bg_match: Color::from_rgba(0.710, 0.537, 0.0, 0.30),
        bg_match_active: Color::from_rgba(0.796, 0.294, 0.086, 0.50),
        bg_brace_match: Color::from_rgba(0.165, 0.631, 0.596, 0.28),
        border_subtle: color!(0x154E5C),
        border_focus: color!(0x2AA198),
        text_primary: color!(0xEEE8D5),
        text_secondary: color!(0x93A1A1),
        text_muted: color!(0x586E75),
        accent_primary: color!(0x2AA198),
        accent_hover: color!(0x38B7AD),
        accent_fg: color!(0x002B36),
        status_dirty: color!(0xCB4B16),
        status_success: color!(0x859900),
        status_warning: color!(0xB58900),
        status_error: color!(0xDC322F),
        ..Self::SLATE_DARK
    };

    /// *Solarized Light* theme.
    pub const SOLARIZED_LIGHT: Self = Self {
        bg_canvas: color!(0xFDF6E3),
        bg_chrome: color!(0xEEE8D5),
        bg_elevated: color!(0xFFFDF6),
        bg_hover: color!(0xE3DCC8),
        bg_gutter: color!(0xF5EEDB),
        bg_active_line: color!(0xF3ECDA),
        bg_selection: Color::from_rgba(0.149, 0.545, 0.824, 0.24),
        bg_match: Color::from_rgba(0.710, 0.537, 0.0, 0.26),
        bg_match_active: Color::from_rgba(0.796, 0.294, 0.086, 0.42),
        bg_brace_match: Color::from_rgba(0.165, 0.631, 0.596, 0.24),
        border_subtle: color!(0xD8D0BA),
        border_focus: color!(0x268BD2),
        text_primary: color!(0x073642),
        text_secondary: color!(0x586E75),
        text_muted: color!(0x93A1A1),
        accent_primary: color!(0x268BD2),
        accent_hover: color!(0x3AA0E8),
        accent_fg: color!(0xFFFFFF),
        status_dirty: color!(0xCB4B16),
        status_success: color!(0x859900),
        status_warning: color!(0xB58900),
        status_error: color!(0xDC322F),
        ..Self::PAPER_LIGHT
    };

    /// *Zpad Mocha* (Warm espresso dark theme).
    pub const MOCHA_NIGHT: Self = Self {
        bg_canvas: color!(0x19161D),
        bg_chrome: color!(0x211D26),
        bg_elevated: color!(0x2A2531),
        bg_hover: color!(0x363040),
        bg_gutter: color!(0x1D1A22),
        bg_active_line: color!(0x25212C),
        bg_selection: Color::from_rgba(0.545, 0.361, 0.965, 0.34),
        bg_match: Color::from_rgba(0.961, 0.620, 0.043, 0.28),
        bg_match_active: Color::from_rgba(0.961, 0.620, 0.043, 0.52),
        bg_brace_match: Color::from_rgba(0.961, 0.620, 0.043, 0.24),
        border_subtle: color!(0x373041),
        border_focus: color!(0xF59E0B),
        text_primary: color!(0xF3EEF8),
        text_secondary: color!(0xB5A8C7),
        text_muted: color!(0x726785),
        accent_primary: color!(0xF59E0B),
        accent_hover: color!(0xFBBF24),
        accent_fg: color!(0x19161D),
        status_dirty: color!(0xFBBF24),
        ..Self::SLATE_DARK
    };

    /// *Nord Frost* (Cool arctic slate dark theme with high-contrast frost cyan).
    pub const NORD_FROST: Self = Self {
        bg_canvas: color!(0x2E3440),
        bg_chrome: color!(0x272C36),
        bg_elevated: color!(0x3B4252),
        bg_hover: color!(0x434C5E),
        bg_gutter: color!(0x2A303B),
        bg_active_line: color!(0x353C4A),
        bg_selection: Color::from_rgba(0.533, 0.753, 0.816, 0.30),
        bg_match: Color::from_rgba(0.922, 0.796, 0.545, 0.28),
        bg_match_active: Color::from_rgba(0.922, 0.796, 0.545, 0.52),
        bg_brace_match: Color::from_rgba(0.533, 0.753, 0.816, 0.25),
        border_subtle: color!(0x434C5E),
        border_focus: color!(0x88C0D0),
        text_primary: color!(0xECEFF4),
        text_secondary: color!(0xD8DEE9),
        text_muted: color!(0x7B88A1),
        accent_primary: color!(0x88C0D0),
        accent_hover: color!(0x8FBCBB),
        accent_fg: color!(0x242933),
        status_dirty: color!(0xEBCB8B),
        status_success: color!(0xA3BE8C),
        status_warning: color!(0xEBCB8B),
        status_error: color!(0xBF616A),
        ..Self::SLATE_DARK
    };

    pub fn iced_theme(self, name: &str) -> Theme {
        Theme::custom(
            name.to_owned(),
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

/// Complete resolved theme entry (UI palette + syntax highlighting scheme).
#[derive(Debug, Clone)]
pub struct ZpadTheme {
    pub id: String,
    pub name: String,
    pub appearance: ThemeAppearance,
    pub syntax_theme: String,
    pub palette: ZpadPalette,
    pub is_custom: bool,
}

/// Serializable JSON theme schema for user-defined `themes/*.json` overrides.
///
/// Any omitted color inherits from `ZpadPalette::SLATE_DARK` or `ZpadPalette::PAPER_LIGHT`
/// according to `appearance`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ZpadThemeFile {
    pub id: Option<String>,
    pub name: Option<String>,
    pub appearance: Option<ThemeAppearance>,
    pub syntax_theme: Option<String>,
    pub bg_canvas: Option<String>,
    pub bg_chrome: Option<String>,
    pub bg_elevated: Option<String>,
    pub bg_hover: Option<String>,
    pub bg_gutter: Option<String>,
    pub bg_active_line: Option<String>,
    pub bg_selection: Option<String>,
    pub bg_match: Option<String>,
    pub bg_match_active: Option<String>,
    pub bg_brace_match: Option<String>,
    pub bg_eol_pill: Option<String>,
    pub diff_added_bg: Option<String>,
    pub diff_removed_bg: Option<String>,
    pub border_subtle: Option<String>,
    pub border_focus: Option<String>,
    pub shadow_color: Option<String>,
    pub scrollbar_thumb: Option<String>,
    pub scrollbar_thumb_hover: Option<String>,
    pub text_primary: Option<String>,
    pub text_secondary: Option<String>,
    pub text_muted: Option<String>,
    pub accent_primary: Option<String>,
    pub accent_hover: Option<String>,
    pub accent_fg: Option<String>,
    pub window_close_bg: Option<String>,
    pub window_close_fg: Option<String>,
    pub status_dirty: Option<String>,
    pub status_success: Option<String>,
    pub status_warning: Option<String>,
    pub status_error: Option<String>,
}

/// Registry holding built-in presets and optional custom JSON themes loaded from disk.
#[derive(Debug, Clone)]
pub struct ThemeRegistry {
    themes: Vec<ZpadTheme>,
}

impl ThemeRegistry {
    /// Load built-in themes and append any valid `*.json` themes in `custom_dir`.
    pub fn load(custom_dir: Option<&Path>) -> Self {
        let mut themes = vec![
            ZpadTheme {
                id: "slate-dark".to_owned(),
                name: "Zpad Slate".to_owned(),
                appearance: ThemeAppearance::Dark,
                syntax_theme: "base16-ocean.dark".to_owned(),
                palette: ZpadPalette::SLATE_DARK,
                is_custom: false,
            },
            ZpadTheme {
                id: "paper-light".to_owned(),
                name: "Zpad Paper".to_owned(),
                appearance: ThemeAppearance::Light,
                syntax_theme: "InspiredGitHub".to_owned(),
                palette: ZpadPalette::PAPER_LIGHT,
                is_custom: false,
            },
            ZpadTheme {
                id: "solarized-dark".to_owned(),
                name: "Solarized Dark".to_owned(),
                appearance: ThemeAppearance::Dark,
                syntax_theme: "Solarized (dark)".to_owned(),
                palette: ZpadPalette::SOLARIZED_DARK,
                is_custom: false,
            },
            ZpadTheme {
                id: "solarized-light".to_owned(),
                name: "Solarized Light".to_owned(),
                appearance: ThemeAppearance::Light,
                syntax_theme: "Solarized (light)".to_owned(),
                palette: ZpadPalette::SOLARIZED_LIGHT,
                is_custom: false,
            },
            ZpadTheme {
                id: "mocha-night".to_owned(),
                name: "Zpad Mocha".to_owned(),
                appearance: ThemeAppearance::Dark,
                syntax_theme: "base16-mocha.dark".to_owned(),
                palette: ZpadPalette::MOCHA_NIGHT,
                is_custom: false,
            },
            ZpadTheme {
                id: "nord-frost".to_owned(),
                name: "Nord Frost".to_owned(),
                appearance: ThemeAppearance::Dark,
                syntax_theme: "base16-ocean.dark".to_owned(),
                palette: ZpadPalette::NORD_FROST,
                is_custom: false,
            },
        ];

        if let Some(dir) = custom_dir
            && let Ok(entries) = std::fs::read_dir(dir)
        {
            let mut paths: Vec<_> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|ext| ext == "json"))
                .collect();
            paths.sort();

            for path in paths {
                if let Ok(raw) = std::fs::read_to_string(&path)
                    && let Ok(spec) = serde_json::from_str::<ZpadThemeFile>(&raw)
                    && let Some(theme) = resolve_custom_theme(&path, spec)
                {
                    if let Some(existing) = themes.iter_mut().find(|t| t.id == theme.id) {
                        *existing = theme;
                    } else {
                        themes.push(theme);
                    }
                }
            }
        }

        Self { themes }
    }

    pub fn all(&self) -> &[ZpadTheme] {
        &self.themes
    }

    pub fn get(&self, id: &str) -> &ZpadTheme {
        self.themes
            .iter()
            .find(|t| t.id == id)
            .unwrap_or(&self.themes[0])
    }

    pub fn resolve_initial(&self, theme_id: Option<&str>, fallback: ThemeMode) -> &ZpadTheme {
        if let Some(id) = theme_id
            && let Some(found) = self.themes.iter().find(|t| t.id == id)
        {
            return found;
        }
        let legacy_id = match fallback {
            ThemeMode::SlateDark => "slate-dark",
            ThemeMode::PaperLight => "paper-light",
        };
        self.get(legacy_id)
    }

    pub fn next_theme_id(&self, current_id: &str) -> String {
        let pos = self
            .themes
            .iter()
            .position(|t| t.id == current_id)
            .unwrap_or(0);
        self.themes[(pos + 1) % self.themes.len()].id.clone()
    }
}

fn resolve_custom_theme(path: &Path, spec: ZpadThemeFile) -> Option<ZpadTheme> {
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    let id = spec
        .id
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| stem.clone());
    let name = spec.name.filter(|s| !s.trim().is_empty()).unwrap_or(stem);
    let appearance = spec.appearance.unwrap_or(ThemeAppearance::Dark);
    let mut p = match appearance {
        ThemeAppearance::Dark => ZpadPalette::SLATE_DARK,
        ThemeAppearance::Light => ZpadPalette::PAPER_LIGHT,
    };
    p.is_dark = appearance == ThemeAppearance::Dark;

    apply_hex(&spec.bg_canvas, &mut p.bg_canvas);
    apply_hex(&spec.bg_chrome, &mut p.bg_chrome);
    apply_hex(&spec.bg_elevated, &mut p.bg_elevated);
    apply_hex(&spec.bg_hover, &mut p.bg_hover);
    apply_hex(&spec.bg_gutter, &mut p.bg_gutter);
    apply_hex(&spec.bg_active_line, &mut p.bg_active_line);
    apply_hex(&spec.bg_selection, &mut p.bg_selection);
    apply_hex(&spec.bg_match, &mut p.bg_match);
    apply_hex(&spec.bg_match_active, &mut p.bg_match_active);
    apply_hex(&spec.bg_brace_match, &mut p.bg_brace_match);
    apply_hex(&spec.bg_eol_pill, &mut p.bg_eol_pill);
    apply_hex(&spec.diff_added_bg, &mut p.diff_added_bg);
    apply_hex(&spec.diff_removed_bg, &mut p.diff_removed_bg);
    apply_hex(&spec.border_subtle, &mut p.border_subtle);
    apply_hex(&spec.border_focus, &mut p.border_focus);
    apply_hex(&spec.shadow_color, &mut p.shadow_color);
    apply_hex(&spec.scrollbar_thumb, &mut p.scrollbar_thumb);
    apply_hex(&spec.scrollbar_thumb_hover, &mut p.scrollbar_thumb_hover);
    apply_hex(&spec.text_primary, &mut p.text_primary);
    apply_hex(&spec.text_secondary, &mut p.text_secondary);
    apply_hex(&spec.text_muted, &mut p.text_muted);
    apply_hex(&spec.accent_primary, &mut p.accent_primary);
    apply_hex(&spec.accent_hover, &mut p.accent_hover);
    apply_hex(&spec.accent_fg, &mut p.accent_fg);
    apply_hex(&spec.window_close_bg, &mut p.window_close_bg);
    apply_hex(&spec.window_close_fg, &mut p.window_close_fg);
    apply_hex(&spec.status_dirty, &mut p.status_dirty);
    apply_hex(&spec.status_success, &mut p.status_success);
    apply_hex(&spec.status_warning, &mut p.status_warning);
    apply_hex(&spec.status_error, &mut p.status_error);

    let syntax_theme = spec.syntax_theme.unwrap_or_else(|| {
        if p.is_dark {
            "base16-ocean.dark".to_owned()
        } else {
            "InspiredGitHub".to_owned()
        }
    });

    Some(ZpadTheme {
        id,
        name,
        appearance,
        syntax_theme,
        palette: p,
        is_custom: true,
    })
}

fn apply_hex(src: &Option<String>, dst: &mut Color) {
    if let Some(hex) = src
        && let Some(parsed) = parse_hex_color(hex)
    {
        *dst = parsed;
    }
}

/// Parse `#RRGGBB` or `#RRGGBBAA` (with or without leading `#`) into an `iced::Color`.
pub fn parse_hex_color(raw: &str) -> Option<Color> {
    let s = raw.trim().strip_prefix('#').unwrap_or(raw.trim());
    match s.len() {
        6 => {
            let r = u8::from_str_radix(&s[0..2], 16).ok()?;
            let g = u8::from_str_radix(&s[2..4], 16).ok()?;
            let b = u8::from_str_radix(&s[4..6], 16).ok()?;
            Some(Color::from_rgb8(r, g, b))
        }
        8 => {
            let r = u8::from_str_radix(&s[0..2], 16).ok()?;
            let g = u8::from_str_radix(&s[2..4], 16).ok()?;
            let b = u8::from_str_radix(&s[4..6], 16).ok()?;
            let a = u8::from_str_radix(&s[6..8], 16).ok()?;
            Some(Color::from_rgba8(r, g, b, a as f32 / 255.0))
        }
        _ => None,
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
            color: p.shadow_color,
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

pub fn muted_rule_style(p: ZpadPalette) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(p.text_muted)),
        ..Default::default()
    }
}

pub fn swatch_style(fill: Color, border_color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(fill)),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: Radius::from(3.0),
        },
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
            button::Status::Hovered | button::Status::Pressed if is_close => (
                Some(Background::Color(p.window_close_bg)),
                p.window_close_fg,
            ),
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
        let fg = if active { p.accent_fg } else { p.text_primary };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_and_loads_custom_theme_with_inheritance() {
        let c = parse_hex_color("#F97316").expect("valid hex");
        assert!((c.r - (0xF9 as f32 / 255.0)).abs() < 0.002);
        let c_alpha = parse_hex_color("11223380").expect("valid rgba hex");
        assert!((c_alpha.a - (0x80 as f32 / 255.0)).abs() < 0.002);

        let dir = tempfile::tempdir().expect("temp dir");
        let custom_json = r##"{
            "id": "crimson-ink",
            "name": "Crimson Ink",
            "appearance": "dark",
            "accent_primary": "#EF4444",
            "accent_fg": "#FFFFFF"
        }"##;
        std::fs::write(dir.path().join("crimson-ink.json"), custom_json).unwrap();

        let reg = ThemeRegistry::load(Some(dir.path()));
        assert!(reg.all().len() >= 7);
        let custom = reg.get("crimson-ink");
        assert_eq!(custom.name, "Crimson Ink");
        assert!(custom.is_custom);
        assert_eq!(
            (custom.palette.accent_primary.r * 255.0).round() as u8,
            0xEF
        );
    }
}

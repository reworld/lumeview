use gpui::{Rgba, rgb, rgba};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeMode {
    #[default]
    Dark,
    Oled,
    Light,
}

impl ThemeMode {
    pub fn next(self) -> Self {
        match self {
            Self::Dark => Self::Oled,
            Self::Oled => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "深色",
            Self::Oled => "纯黑",
            Self::Light => "浅色",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CheckerMode {
    #[default]
    Dark,
    Light,
    None,
}

impl CheckerMode {
    pub fn next(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::None,
            Self::None => Self::Dark,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "暗棋盘",
            Self::Light => "亮棋盘",
            Self::None => "纯色底",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub canvas_bg: Rgba,
    pub chrome_bg: Rgba,
    pub chrome_bg_glass: Rgba,
    pub panel_bg: Rgba,
    pub surface: Rgba,
    pub surface_hover: Rgba,
    pub surface_active: Rgba,
    pub border: Rgba,
    pub text: Rgba,
    pub text_muted: Rgba,
    pub text_dim: Rgba,
    pub accent: Rgba,
    pub accent_bg: Rgba,
    pub danger_hover: Rgba,
    pub checker_a: Rgba,
    pub checker_b: Rgba,
}

impl Palette {
    pub fn for_theme(theme: ThemeMode, checker: CheckerMode) -> Self {
        let (checker_a, checker_b) = match checker {
            CheckerMode::Dark => (rgb(0x232329), rgb(0x1a1a1f)),
            CheckerMode::Light => (rgb(0xffffff), rgb(0xd9dde3)),
            CheckerMode::None => match theme {
                ThemeMode::Dark => (rgb(0x101014), rgb(0x101014)),
                ThemeMode::Oled => (rgb(0x000000), rgb(0x000000)),
                ThemeMode::Light => (rgb(0xf2f4f7), rgb(0xf2f4f7)),
            },
        };

        match theme {
            ThemeMode::Dark => Self {
                canvas_bg: rgb(0x101014),
                chrome_bg: rgb(0x17171c),
                chrome_bg_glass: rgba(0x17171ce6),
                panel_bg: rgba(0x16161bf2),
                surface: rgb(0x202027),
                surface_hover: rgb(0x2b2b34),
                surface_active: rgba(0x38bdf82e),
                border: rgba(0xffffff14),
                text: rgb(0xf1f5f9),
                text_muted: rgb(0xa1a8b5),
                text_dim: rgb(0x6e7685),
                accent: rgb(0x38bdf8),
                accent_bg: rgba(0x38bdf824),
                danger_hover: rgb(0xe11d48),
                checker_a,
                checker_b,
            },
            ThemeMode::Oled => Self {
                canvas_bg: rgb(0x000000),
                chrome_bg: rgb(0x09090b),
                chrome_bg_glass: rgba(0x09090beb),
                panel_bg: rgba(0x09090bf2),
                surface: rgb(0x151518),
                surface_hover: rgb(0x222228),
                surface_active: rgba(0x38bdf833),
                border: rgba(0xffffff16),
                text: rgb(0xf8fafc),
                text_muted: rgb(0x9ca3af),
                text_dim: rgb(0x6b7280),
                accent: rgb(0x38bdf8),
                accent_bg: rgba(0x38bdf828),
                danger_hover: rgb(0xe11d48),
                checker_a,
                checker_b,
            },
            ThemeMode::Light => Self {
                canvas_bg: rgb(0xeef1f5),
                chrome_bg: rgb(0xf8fafc),
                chrome_bg_glass: rgba(0xf8fafce8),
                panel_bg: rgba(0xfafcfef5),
                surface: rgb(0xe7ebf0),
                surface_hover: rgb(0xdbe1e8),
                surface_active: rgba(0x0284c724),
                border: rgba(0x0f172a18),
                text: rgb(0x0f172a),
                text_muted: rgb(0x475569),
                text_dim: rgb(0x64748b),
                accent: rgb(0x0284c7),
                accent_bg: rgba(0x0284c71a),
                danger_hover: rgb(0xe11d48),
                checker_a,
                checker_b,
            },
        }
    }
}

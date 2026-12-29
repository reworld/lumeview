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
            Self::None => "纯背景",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub canvas_bg: Rgba,
    pub chrome_bg: Rgba,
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

    // Flat chrome semantic surfaces (named glass_* for UI helper compatibility).
    pub glass_bar: Rgba,
    pub glass_panel: Rgba,
    pub glass_control: Rgba,
    pub glass_control_hover: Rgba,
    pub glass_border_outer: Rgba,

    // Status & media semantic tokens.
    pub accent_text: Rgba,
    pub badge_video: Rgba,
    pub badge_compare: Rgba,
    pub success: Rgba,
    pub warning: Rgba,
}

impl Palette {
    /// Builds the opaque high-contrast flat chrome palette for the given theme and checker.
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
                panel_bg: rgb(0x17181e),
                surface: rgb(0x252730),
                surface_hover: rgb(0x313440),
                surface_active: rgb(0x1d4055),
                border: rgb(0x323542),
                text: rgb(0xf1f5f9),
                text_muted: rgb(0xa8b1c0),
                text_dim: rgb(0x94a0b2),
                accent: rgb(0x38bdf8),
                accent_bg: rgba(0x38bdf824),
                danger_hover: rgb(0xe11d48),
                checker_a,
                checker_b,
                glass_bar: rgb(0x1c1d24),
                glass_panel: rgb(0x17181e),
                glass_control: rgb(0x252730),
                glass_control_hover: rgb(0x313440),
                glass_border_outer: rgb(0x323542),
                accent_text: rgb(0x082f49),
                badge_video: rgb(0xa78bfa),
                badge_compare: rgb(0x2dd4bf),
                success: rgb(0x34d399),
                warning: rgb(0xfbbf24),
            },
            ThemeMode::Oled => Self {
                canvas_bg: rgb(0x000000),
                chrome_bg: rgb(0x09090b),
                panel_bg: rgb(0x0b0b0e),
                surface: rgb(0x18191e),
                surface_hover: rgb(0x24262e),
                surface_active: rgb(0x113245),
                border: rgb(0x2d303b),
                text: rgb(0xf8fafc),
                text_muted: rgb(0xa1a8b5),
                text_dim: rgb(0x8f99aa),
                accent: rgb(0x38bdf8),
                accent_bg: rgba(0x38bdf828),
                danger_hover: rgb(0xe11d48),
                checker_a,
                checker_b,
                glass_bar: rgb(0x0e0f12),
                glass_panel: rgb(0x0b0b0e),
                glass_control: rgb(0x18191e),
                glass_control_hover: rgb(0x24262e),
                glass_border_outer: rgb(0x2d303b),
                accent_text: rgb(0x041e2e),
                badge_video: rgb(0xc084fc),
                badge_compare: rgb(0x2dd4bf),
                success: rgb(0x4ade80),
                warning: rgb(0xfacc15),
            },
            ThemeMode::Light => Self {
                canvas_bg: rgb(0xeef1f5),
                chrome_bg: rgb(0xf8fafc),
                panel_bg: rgb(0xffffff),
                surface: rgb(0xe2e8f0),
                surface_hover: rgb(0xcbd5e1),
                surface_active: rgb(0xdbeafe),
                border: rgb(0x94a3b8),
                text: rgb(0x0f172a),
                text_muted: rgb(0x475569),
                text_dim: rgb(0x526074),
                accent: rgb(0x0369a1),
                accent_bg: rgba(0x0369a11a),
                danger_hover: rgb(0xe11d48),
                checker_a,
                checker_b,
                glass_bar: rgb(0xf1f5f9),
                glass_panel: rgb(0xffffff),
                glass_control: rgb(0xe2e8f0),
                glass_control_hover: rgb(0xcbd5e1),
                glass_border_outer: rgb(0x94a3b8),
                accent_text: rgb(0xffffff),
                badge_video: rgb(0x6d28d9),
                badge_compare: rgb(0x0f766e),
                success: rgb(0x166534),
                warning: rgb(0x92400e),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel_linear(c: f32) -> f32 {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn luminance(c: Rgba) -> f32 {
        0.2126 * channel_linear(c.r)
            + 0.7152 * channel_linear(c.g)
            + 0.0722 * channel_linear(c.b)
    }

    fn contrast_ratio(a: Rgba, b: Rgba) -> f32 {
        let la = luminance(a);
        let lb = luminance(b);
        let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn all_themes_use_opaque_chrome_and_meet_wcag_aa_contrast() {
        for theme in [ThemeMode::Dark, ThemeMode::Oled, ThemeMode::Light] {
            let p = Palette::for_theme(theme, CheckerMode::Dark);
            assert_eq!(p.chrome_bg.a, 1.0);
            assert_eq!(p.glass_bar.a, 1.0);
            assert_eq!(p.glass_panel.a, 1.0);
            assert_eq!(p.glass_control.a, 1.0);
            assert_eq!(p.glass_control_hover.a, 1.0);
            assert_eq!(p.glass_border_outer.a, 1.0);

            for (surface_name, bg) in [
                ("chrome", p.chrome_bg),
                ("bar", p.glass_bar),
                ("panel", p.glass_panel),
            ] {
                assert!(
                    contrast_ratio(p.text, bg) >= 4.5,
                    "{theme:?} text/{surface_name} contrast too low"
                );
                assert!(
                    contrast_ratio(p.text_muted, bg) >= 4.5,
                    "{theme:?} text_muted/{surface_name} contrast too low"
                );
                assert!(
                    contrast_ratio(p.text_dim, bg) >= 4.5,
                    "{theme:?} text_dim/{surface_name} contrast too low"
                );
                assert!(
                    contrast_ratio(p.accent, bg) >= 4.5,
                    "{theme:?} accent/{surface_name} contrast too low"
                );
            }
            assert!(contrast_ratio(p.accent_text, p.accent) >= 4.5);
            for (name, color) in [
                ("badge_video", p.badge_video),
                ("badge_compare", p.badge_compare),
                ("success", p.success),
                ("warning", p.warning),
            ] {
                assert!(
                    contrast_ratio(color, p.glass_panel) >= 4.5,
                    "{theme:?} {name}/panel contrast too low"
                );
            }
        }
    }
}

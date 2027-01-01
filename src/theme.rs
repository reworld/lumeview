use gpui::{BoxShadow, Rgba, point, px, rgb, rgba};
use serde::{Deserialize, Serialize};

/// Unified corner-radius design tokens across LumeView UI surfaces.
#[allow(dead_code)]
pub const RADIUS_XS: f32 = 4.0;
#[allow(dead_code)]
pub const RADIUS_SM: f32 = 6.0;
pub const RADIUS_MD: f32 = 10.0;
pub const RADIUS_LG: f32 = 14.0;
#[allow(dead_code)]
pub const RADIUS_PILL: f32 = 999.0;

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
            Self::Dark => crate::i18n::tr("深色", "Dark"),
            Self::Oled => crate::i18n::tr("纯黑", "OLED"),
            Self::Light => crate::i18n::tr("浅色", "Light"),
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
            Self::Dark => crate::i18n::tr("暗棋盘", "Dark Grid"),
            Self::Light => crate::i18n::tr("亮棋盘", "Light Grid"),
            Self::None => crate::i18n::tr("纯背景", "Solid"),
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
    pub surface_well: Rgba,
    pub surface_pressed: Rgba,
    pub border: Rgba,
    pub border_subtle: Rgba,
    pub border_strong: Rgba,
    pub top_highlight: Rgba,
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
    fn is_light(&self) -> bool {
        self.canvas_bg.r > 0.5 && self.canvas_bg.g > 0.5
    }

    /// 1px inset top specular rim highlight for machined button and card surfaces (zero CPU cost).
    pub fn top_rim_shadow(&self) -> Vec<BoxShadow> {
        vec![BoxShadow {
            color: self.top_highlight.into(),
            offset: point(px(0.0), px(1.0)),
            blur_radius: px(0.0),
            spread_radius: px(0.0),
            inset: true,
        }]
    }

    /// Subtle inner top shadow for recessed segmented wells and pressed button states.
    pub fn recessed_shadow(&self) -> Vec<BoxShadow> {
        let col = if self.is_light() {
            rgba(0x00000018)
        } else {
            rgba(0x00000048)
        };
        vec![BoxShadow {
            color: col.into(),
            offset: point(px(0.0), px(1.0)),
            blur_radius: px(2.0),
            spread_radius: px(0.0),
            inset: true,
        }]
    }

    /// Tactile primary CTA shadow: crisp 1px top highlight combined with a soft grounding drop shadow.
    pub fn primary_btn_shadow(&self) -> Vec<BoxShadow> {
        let drop = if self.is_light() {
            rgba(0x00000022)
        } else {
            rgba(0x00000044)
        };
        vec![
            BoxShadow {
                color: rgba(0xffffff42).into(),
                offset: point(px(0.0), px(1.0)),
                blur_radius: px(0.0),
                spread_radius: px(0.0),
                inset: true,
            },
            BoxShadow {
                color: drop.into(),
                offset: point(px(0.0), px(2.0)),
                blur_radius: px(6.0),
                spread_radius: px(0.0),
                inset: false,
            },
        ]
    }

    /// Subtle multi-layer elevation shadow for floating bars, menus, toasts, and modal dialogs.
    pub fn elevation_shadow(&self, strong: bool) -> Vec<BoxShadow> {
        let is_light = self.is_light();
        let (a1, a2) = match (is_light, strong) {
            (true, true) => (0x24u32, 0x12u32),
            (true, false) => (0x18u32, 0x0cu32),
            (false, true) => (0x66u32, 0x33u32),
            (false, false) => (0x48u32, 0x24u32),
        };
        let (y1, blur1, y2, blur2) = if strong {
            (10.0, 28.0, 2.0, 8.0)
        } else {
            (4.0, 14.0, 1.0, 4.0)
        };
        vec![
            BoxShadow {
                color: rgba(a1).into(),
                offset: point(px(0.0), px(y1)),
                blur_radius: px(blur1),
                spread_radius: px(0.0),
                inset: false,
            },
            BoxShadow {
                color: rgba(a2).into(),
                offset: point(px(0.0), px(y2)),
                blur_radius: px(blur2),
                spread_radius: px(0.0),
                inset: false,
            },
        ]
    }

    /// Combined drop elevation + 1px inset top specular highlight for floating bars and panels.
    pub fn surface_shadow(&self, strong: bool) -> Vec<BoxShadow> {
        let mut shadows = self.elevation_shadow(strong);
        shadows.push(BoxShadow {
            color: self.top_highlight.into(),
            offset: point(px(0.0), px(1.0)),
            blur_radius: px(0.0),
            spread_radius: px(0.0),
            inset: true,
        });
        shadows
    }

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
                canvas_bg: rgb(0x0e0f13),
                chrome_bg: rgb(0x16171d),
                panel_bg: rgb(0x191b22),
                surface: rgb(0x252834),
                surface_hover: rgb(0x303444),
                surface_active: rgb(0x1c3e54),
                surface_well: rgb(0x101117),
                surface_pressed: rgb(0x1d202b),
                border: rgb(0x303444),
                border_subtle: rgba(0xffffff12),
                border_strong: rgba(0xffffff22),
                top_highlight: rgba(0xffffff16),
                text: rgb(0xf1f5f9),
                text_muted: rgb(0xa8b1c0),
                text_dim: rgb(0x94a0b2),
                accent: rgb(0x38bdf8),
                accent_bg: rgba(0x38bdf826),
                danger_hover: rgb(0xe11d48),
                checker_a,
                checker_b,
                glass_bar: rgb(0x1c1e26),
                glass_panel: rgb(0x191b22),
                glass_control: rgb(0x252834),
                glass_control_hover: rgb(0x303444),
                glass_border_outer: rgb(0x303444),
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
                surface_well: rgb(0x040406),
                surface_pressed: rgb(0x111217),
                border: rgb(0x2d303b),
                border_subtle: rgba(0xffffff16),
                border_strong: rgba(0xffffff26),
                top_highlight: rgba(0xffffff1c),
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
                surface_well: rgb(0xe8edf3),
                surface_pressed: rgb(0xc4d0de),
                border: rgb(0x94a3b8),
                border_subtle: rgba(0x00000014),
                border_strong: rgba(0x00000024),
                top_highlight: rgba(0xffffffcc),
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
        0.2126 * channel_linear(c.r) + 0.7152 * channel_linear(c.g) + 0.0722 * channel_linear(c.b)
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

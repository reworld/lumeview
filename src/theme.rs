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
    // Base surfaces & legacy fields (kept for full backward compatibility).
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

    // Liquid glass hierarchy surfaces.
    pub glass_shell: Rgba,
    pub glass_bar: Rgba,
    pub glass_panel: Rgba,
    pub glass_control: Rgba,
    pub glass_control_hover: Rgba,
    pub glass_control_active: Rgba,

    // Optical specular highlights, hairlines & depth.
    pub glass_highlight: Rgba,
    pub glass_border_outer: Rgba,
    pub glass_border_strong: Rgba,
    pub glass_inner_sheen: Rgba,
    pub glass_shadow: Rgba,

    // Status & media semantic tokens.
    pub accent_glow: Rgba,
    pub accent_text: Rgba,
    pub badge_video: Rgba,
    pub badge_compare: Rgba,
    pub success: Rgba,
    pub warning: Rgba,
}

impl Palette {
    /// Builds the palette for the given theme and transparency checker with
    /// liquid glass tokens enabled by default.
    pub fn for_theme(theme: ThemeMode, checker: CheckerMode) -> Self {
        Self::for_theme_with_glass(theme, checker, true)
    }

    /// Builds the palette for the given theme and transparency checker.
    ///
    /// When `liquid_glass` is `false`, translucent glass surfaces degrade to
    /// opaque high-contrast solid surfaces with zero sheen or drop shadow.
    pub fn for_theme_with_glass(
        theme: ThemeMode,
        checker: CheckerMode,
        liquid_glass: bool,
    ) -> Self {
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
            ThemeMode::Dark => {
                let (
                    glass_shell,
                    glass_bar,
                    glass_panel,
                    glass_control,
                    glass_control_hover,
                    glass_control_active,
                    glass_highlight,
                    glass_border_outer,
                    glass_border_strong,
                    glass_inner_sheen,
                    glass_shadow,
                    accent_glow,
                    border,
                    surface,
                    surface_hover,
                    surface_active,
                ) = if liquid_glass {
                    (
                        rgba(0x14161de2),
                        rgba(0x191c24e8),
                        rgba(0x171a22eb),
                        rgba(0xffffff12),
                        rgba(0xffffff20),
                        rgba(0x38bdf834),
                        rgba(0xffffff38),
                        rgba(0xffffff1c),
                        rgba(0x38bdf8b8),
                        rgba(0xffffff14),
                        rgba(0x00000066),
                        rgba(0x38bdf840),
                        rgba(0xffffff1c),
                        rgb(0x202027),
                        rgb(0x2b2b34),
                        rgba(0x38bdf82e),
                    )
                } else {
                    (
                        rgb(0x17171c),
                        rgb(0x1c1d24),
                        rgb(0x17181e),
                        rgb(0x252730),
                        rgb(0x313440),
                        rgb(0x1d4055),
                        rgb(0x2e313c),
                        rgb(0x323542),
                        rgb(0x38bdf8),
                        rgba(0x00000000),
                        rgba(0x00000000),
                        rgba(0x38bdf828),
                        rgb(0x323542),
                        rgb(0x252730),
                        rgb(0x313440),
                        rgb(0x1d4055),
                    )
                };

                Self {
                    canvas_bg: rgb(0x101014),
                    chrome_bg: rgb(0x17171c),
                    chrome_bg_glass: glass_bar,
                    panel_bg: glass_panel,
                    surface,
                    surface_hover,
                    surface_active,
                    border,
                    text: rgb(0xf1f5f9),
                    text_muted: rgb(0xa8b1c0),
                    text_dim: rgb(0x94a0b2),
                    accent: rgb(0x38bdf8),
                    accent_bg: rgba(0x38bdf824),
                    danger_hover: rgb(0xe11d48),
                    checker_a,
                    checker_b,
                    glass_shell,
                    glass_bar,
                    glass_panel,
                    glass_control,
                    glass_control_hover,
                    glass_control_active,
                    glass_highlight,
                    glass_border_outer,
                    glass_border_strong,
                    glass_inner_sheen,
                    glass_shadow,
                    accent_glow,
                    accent_text: rgb(0x082f49),
                    badge_video: rgb(0xa78bfa),
                    badge_compare: rgb(0x2dd4bf),
                    success: rgb(0x34d399),
                    warning: rgb(0xfbbf24),
                }
            }
            ThemeMode::Oled => {
                let (
                    glass_shell,
                    glass_bar,
                    glass_panel,
                    glass_control,
                    glass_control_hover,
                    glass_control_active,
                    glass_highlight,
                    glass_border_outer,
                    glass_border_strong,
                    glass_inner_sheen,
                    glass_shadow,
                    accent_glow,
                    border,
                    surface,
                    surface_hover,
                    surface_active,
                ) = if liquid_glass {
                    (
                        rgba(0x07080be2),
                        rgba(0x0c0e13e8),
                        rgba(0x0a0c10eb),
                        rgba(0xffffff11),
                        rgba(0xffffff1f),
                        rgba(0x38bdf838),
                        rgba(0xffffff3d),
                        rgba(0xffffff1f),
                        rgba(0x38bdf8cc),
                        rgba(0xffffff16),
                        rgba(0x00000088),
                        rgba(0x38bdf848),
                        rgba(0xffffff1f),
                        rgb(0x151518),
                        rgb(0x222228),
                        rgba(0x38bdf833),
                    )
                } else {
                    (
                        rgb(0x09090b),
                        rgb(0x0e0f12),
                        rgb(0x0b0b0e),
                        rgb(0x18191e),
                        rgb(0x24262e),
                        rgb(0x113245),
                        rgb(0x272933),
                        rgb(0x2d303b),
                        rgb(0x38bdf8),
                        rgba(0x00000000),
                        rgba(0x00000000),
                        rgba(0x38bdf82e),
                        rgb(0x2d303b),
                        rgb(0x18191e),
                        rgb(0x24262e),
                        rgb(0x113245),
                    )
                };

                Self {
                    canvas_bg: rgb(0x000000),
                    chrome_bg: rgb(0x09090b),
                    chrome_bg_glass: glass_bar,
                    panel_bg: glass_panel,
                    surface,
                    surface_hover,
                    surface_active,
                    border,
                    text: rgb(0xf8fafc),
                    text_muted: rgb(0xa1a8b5),
                    text_dim: rgb(0x8f99aa),
                    accent: rgb(0x38bdf8),
                    accent_bg: rgba(0x38bdf828),
                    danger_hover: rgb(0xe11d48),
                    checker_a,
                    checker_b,
                    glass_shell,
                    glass_bar,
                    glass_panel,
                    glass_control,
                    glass_control_hover,
                    glass_control_active,
                    glass_highlight,
                    glass_border_outer,
                    glass_border_strong,
                    glass_inner_sheen,
                    glass_shadow,
                    accent_glow,
                    accent_text: rgb(0x041e2e),
                    badge_video: rgb(0xc084fc),
                    badge_compare: rgb(0x2dd4bf),
                    success: rgb(0x4ade80),
                    warning: rgb(0xfacc15),
                }
            }
            ThemeMode::Light => {
                let (
                    glass_shell,
                    glass_bar,
                    glass_panel,
                    glass_control,
                    glass_control_hover,
                    glass_control_active,
                    glass_highlight,
                    glass_border_outer,
                    glass_border_strong,
                    glass_inner_sheen,
                    glass_shadow,
                    accent_glow,
                    border,
                    surface,
                    surface_hover,
                    surface_active,
                ) = if liquid_glass {
                    (
                        rgba(0xf4f7fbea),
                        rgba(0xffffffed),
                        rgba(0xfcfdffef),
                        rgba(0x0f172a0d),
                        rgba(0x0f172a18),
                        rgba(0x0369a122),
                        rgba(0xffffffe6),
                        rgba(0x0f172a1e),
                        rgba(0x0369a1a8),
                        rgba(0xffffff66),
                        rgba(0x0f172a24),
                        rgba(0x0369a12e),
                        rgba(0x0f172a1e),
                        rgb(0xe7ebf0),
                        rgb(0xdbe1e8),
                        rgba(0x0369a124),
                    )
                } else {
                    (
                        rgb(0xf8fafc),
                        rgb(0xf1f5f9),
                        rgb(0xffffff),
                        rgb(0xe2e8f0),
                        rgb(0xcbd5e1),
                        rgb(0xdbeafe),
                        rgb(0xcbd5e1),
                        rgb(0x94a3b8),
                        rgb(0x0369a1),
                        rgba(0x00000000),
                        rgba(0x00000000),
                        rgba(0x0369a124),
                        rgb(0x94a3b8),
                        rgb(0xe2e8f0),
                        rgb(0xcbd5e1),
                        rgb(0xdbeafe),
                    )
                };

                Self {
                    canvas_bg: rgb(0xeef1f5),
                    chrome_bg: rgb(0xf8fafc),
                    chrome_bg_glass: glass_bar,
                    panel_bg: glass_panel,
                    surface,
                    surface_hover,
                    surface_active,
                    border,
                    text: rgb(0x0f172a),
                    text_muted: rgb(0x475569),
                    text_dim: rgb(0x526074),
                    accent: rgb(0x0369a1),
                    accent_bg: rgba(0x0369a11a),
                    danger_hover: rgb(0xe11d48),
                    checker_a,
                    checker_b,
                    glass_shell,
                    glass_bar,
                    glass_panel,
                    glass_control,
                    glass_control_hover,
                    glass_control_active,
                    glass_highlight,
                    glass_border_outer,
                    glass_border_strong,
                    glass_inner_sheen,
                    glass_shadow,
                    accent_glow,
                    accent_text: rgb(0xffffff),
                    badge_video: rgb(0x6d28d9),
                    badge_compare: rgb(0x0f766e),
                    success: rgb(0x166534),
                    warning: rgb(0x92400e),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn composite_over(fg: Rgba, bg: Rgba) -> Rgba {
        let a = fg.a;
        Rgba {
            r: fg.r * a + bg.r * (1.0 - a),
            g: fg.g * a + bg.g * (1.0 - a),
            b: fg.b * a + bg.b * (1.0 - a),
            a: 1.0,
        }
    }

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
    fn for_theme_defaults_to_liquid_glass() {
        for theme in [ThemeMode::Dark, ThemeMode::Oled, ThemeMode::Light] {
            for checker in [CheckerMode::Dark, CheckerMode::Light, CheckerMode::None] {
                let default_p = Palette::for_theme(theme, checker);
                let glass_p = Palette::for_theme_with_glass(theme, checker, true);
                assert_eq!(default_p.glass_shell, glass_p.glass_shell);
                assert_eq!(default_p.glass_bar, glass_p.glass_bar);
                assert_eq!(default_p.glass_panel, glass_p.glass_panel);
                assert_eq!(default_p.glass_highlight, glass_p.glass_highlight);
                assert_eq!(default_p.glass_shadow, glass_p.glass_shadow);
                assert_eq!(default_p.checker_a, glass_p.checker_a);
                assert_eq!(default_p.checker_b, glass_p.checker_b);
            }
        }
    }

    #[test]
    fn liquid_glass_toggle_switches_translucency_and_optics() {
        for theme in [ThemeMode::Dark, ThemeMode::Oled, ThemeMode::Light] {
            let glass = Palette::for_theme_with_glass(theme, CheckerMode::Dark, true);
            let solid = Palette::for_theme_with_glass(theme, CheckerMode::Dark, false);

            // Glass mode uses translucent layered surfaces and optical sheen/shadow.
            assert!(glass.glass_shell.a > 0.0 && glass.glass_shell.a < 1.0);
            assert!(glass.glass_bar.a > 0.0 && glass.glass_bar.a < 1.0);
            assert!(glass.glass_panel.a > 0.0 && glass.glass_panel.a < 1.0);
            assert!(glass.glass_highlight.a > 0.0);
            assert!(glass.glass_inner_sheen.a > 0.0);
            assert!(glass.glass_shadow.a > 0.0);

            // Non-glass fallback uses opaque high-contrast surfaces without sheen or shadow.
            assert_eq!(solid.glass_shell.a, 1.0);
            assert_eq!(solid.glass_bar.a, 1.0);
            assert_eq!(solid.glass_panel.a, 1.0);
            assert_eq!(solid.glass_control.a, 1.0);
            assert_eq!(solid.glass_control_hover.a, 1.0);
            assert_eq!(solid.glass_control_active.a, 1.0);
            assert_eq!(solid.glass_border_outer.a, 1.0);
            assert_eq!(solid.glass_border_strong.a, 1.0);
            assert_eq!(solid.glass_inner_sheen.a, 0.0);
            assert_eq!(solid.glass_shadow.a, 0.0);
            assert!(solid.glass_border_outer.a > glass.glass_border_outer.a);
        }
    }

    #[test]
    fn all_themes_meet_text_and_semantic_contrast() {
        for theme in [ThemeMode::Dark, ThemeMode::Oled, ThemeMode::Light] {
            for liquid_glass in [true, false] {
                let p = Palette::for_theme_with_glass(theme, CheckerMode::Dark, liquid_glass);
                let shell = composite_over(p.glass_shell, p.canvas_bg);
                let bar = composite_over(p.glass_bar, p.canvas_bg);
                let panel = composite_over(p.glass_panel, p.canvas_bg);

                assert!(
                    contrast_ratio(p.text, shell) >= 4.5,
                    "{theme:?} glass={liquid_glass} text/shell contrast too low"
                );
                assert!(
                    contrast_ratio(p.text, bar) >= 4.5,
                    "{theme:?} glass={liquid_glass} text/bar contrast too low"
                );
                assert!(
                    contrast_ratio(p.text, panel) >= 4.5,
                    "{theme:?} glass={liquid_glass} text/panel contrast too low"
                );
                assert!(
                    contrast_ratio(p.text_muted, bar) >= 4.5,
                    "{theme:?} glass={liquid_glass} text_muted/bar contrast too low"
                );
                assert!(
                    contrast_ratio(p.text_dim, panel) >= 4.5,
                    "{theme:?} glass={liquid_glass} text_dim/panel contrast too low"
                );
                assert!(
                    contrast_ratio(p.accent_text, p.accent) >= 4.5,
                    "{theme:?} glass={liquid_glass} accent_text/accent contrast too low"
                );
                assert!(
                    contrast_ratio(p.accent, panel) >= 4.5,
                    "{theme:?} glass={liquid_glass} accent/panel contrast too low"
                );

                for (name, color) in [
                    ("badge_video", p.badge_video),
                    ("badge_compare", p.badge_compare),
                    ("success", p.success),
                    ("warning", p.warning),
                ] {
                    assert!(
                        contrast_ratio(color, panel) >= 4.5,
                        "{theme:?} glass={liquid_glass} {name}/panel contrast too low"
                    );
                }

                // Worst-case inverse photo/video backdrop directly behind floating glass chrome.
                let worst_bg = match theme {
                    ThemeMode::Dark | ThemeMode::Oled => rgb(0xffffff),
                    ThemeMode::Light => rgb(0x000000),
                };
                let worst_shell = composite_over(p.glass_shell, worst_bg);
                let worst_bar = composite_over(p.glass_bar, worst_bg);
                let worst_panel = composite_over(p.glass_panel, worst_bg);

                for (surface_name, surface_bg) in [
                    ("shell", worst_shell),
                    ("bar", worst_bar),
                    ("panel", worst_panel),
                ] {
                    assert!(
                        contrast_ratio(p.text, surface_bg) >= 4.5,
                        "{theme:?} glass={liquid_glass} text/{surface_name} worst-bg={:.2}",
                        contrast_ratio(p.text, surface_bg)
                    );
                    assert!(
                        contrast_ratio(p.text_muted, surface_bg) >= 4.5,
                        "{theme:?} glass={liquid_glass} text_muted/{surface_name} worst-bg={:.2}",
                        contrast_ratio(p.text_muted, surface_bg)
                    );
                    assert!(
                        contrast_ratio(p.text_dim, surface_bg) >= 4.5,
                        "{theme:?} glass={liquid_glass} text_dim/{surface_name} worst-bg={:.2}",
                        contrast_ratio(p.text_dim, surface_bg)
                    );
                    assert!(
                        contrast_ratio(p.accent, surface_bg) >= 4.5,
                        "{theme:?} glass={liquid_glass} accent/{surface_name} worst-bg={:.2}",
                        contrast_ratio(p.accent, surface_bg)
                    );
                }
                for (name, color) in [
                    ("badge_video", p.badge_video),
                    ("badge_compare", p.badge_compare),
                    ("success", p.success),
                    ("warning", p.warning),
                ] {
                    assert!(
                        contrast_ratio(color, worst_panel) >= 4.5,
                        "{theme:?} glass={liquid_glass} {name}/panel worst-bg={:.2}",
                        contrast_ratio(color, worst_panel)
                    );
                }
            }
        }
    }
}

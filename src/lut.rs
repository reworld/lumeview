//! Pure-Rust zero-dependency 3D LUT engine supporting Adobe `.cube` files, Hald CLUT PNG images,
//! and built-in procedural look presets, with tetrahedral interpolation for smooth sky & skin-tone
//! transitions.

use crate::i18n::{is_en, tr};
use anyhow::{Context, Result, anyhow, bail};
use gpui::RenderImage;
use image::{Frame, RgbaImage};
use rayon::prelude::*;
use smallvec::smallvec;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};

/// Maximum supported 3D LUT grid dimension (`129^3` ≈ 2.1M entries ≈ 25 MiB).
const MAX_LUT_SIZE: usize = 129;
/// Maximum `.cube` file size accepted on disk (64 MiB).
const MAX_CUBE_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// Maximum retained temporary `.cube` cache files under `%TEMP%/lumeview_luts/`.
const MAX_TEMP_CUBE_FILES: usize = 32;

static TEMP_CUBE_SEQ: AtomicU64 = AtomicU64::new(0);

/// Precomputed `u8 -> [0.0, 1.0]` lookup table for hot pixel loops.
static BYTE_TO_F32: LazyLock<[f32; 256]> = LazyLock::new(|| {
    let mut t = [0.0f32; 256];
    for (i, slot) in t.iter_mut().enumerate() {
        *slot = i as f32 / 255.0;
    }
    t
});

/// Brand / style categories for built-in procedural 3D LUT presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LutCategory {
    #[default]
    Sony,
    Fuji,
    Nikon,
    Canon,
    Film,
}

impl LutCategory {
    pub const ALL: [Self; 5] = [Self::Sony, Self::Fuji, Self::Nikon, Self::Canon, Self::Film];

    pub fn label(self) -> &'static str {
        match self {
            Self::Sony => tr("索尼", "Sony"),
            Self::Fuji => tr("富士", "Fuji"),
            Self::Nikon => tr("尼康", "Nikon"),
            Self::Canon => tr("佳能", "Canon"),
            Self::Film => tr("电影", "Film"),
        }
    }

    pub fn presets(self) -> &'static [LutPreset] {
        match self {
            Self::Sony => &LutPreset::SONY_ALL,
            Self::Fuji => &LutPreset::FUJI_ALL,
            Self::Nikon => &LutPreset::NIKON_ALL,
            Self::Canon => &LutPreset::CANON_ALL,
            Self::Film => &LutPreset::FILM_ALL,
        }
    }
}

/// Built-in lightweight procedural 3D LUT presets (generated on demand, zero binary bloat).
/// Organized by camera brand / color science (Sony, Fujifilm, Nikon, Canon) and classic film/cinema looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LutPreset {
    // Sony Creative Look + S-Log3
    SonyFl,
    SonyFl2,
    SonyFl3,
    SonyIn,
    SonyVv,
    SonyPt,
    SonySh,
    SonySLog3To709,
    // Fujifilm Film Simulations
    FujiClassicChrome,
    FujiClassicNeg,
    FujiVelvia,
    FujiProvia,
    FujiEterna,
    FujiAcros,
    // Nikon Creative Picture Control + N-Log
    NikonDream,
    NikonMorning,
    NikonSunday,
    NikonCarbon,
    NikonNLogTo709,
    // Canon Picture Styles + C-Log3
    CanonPortrait,
    CanonLandscape,
    CanonFineDetail,
    CanonCLog3To709,
    // Cinema & Classic Film
    Kodak2383,
    FilmWarm,
    TealOrange,
    ClassicBw,
}

impl LutPreset {
    pub const SONY_ALL: [Self; 8] = [
        Self::SonyFl,
        Self::SonyFl2,
        Self::SonyFl3,
        Self::SonyIn,
        Self::SonyVv,
        Self::SonyPt,
        Self::SonySh,
        Self::SonySLog3To709,
    ];

    pub const FUJI_ALL: [Self; 6] = [
        Self::FujiClassicChrome,
        Self::FujiClassicNeg,
        Self::FujiVelvia,
        Self::FujiProvia,
        Self::FujiEterna,
        Self::FujiAcros,
    ];

    pub const NIKON_ALL: [Self; 5] = [
        Self::NikonDream,
        Self::NikonMorning,
        Self::NikonSunday,
        Self::NikonCarbon,
        Self::NikonNLogTo709,
    ];

    pub const CANON_ALL: [Self; 4] = [
        Self::CanonPortrait,
        Self::CanonLandscape,
        Self::CanonFineDetail,
        Self::CanonCLog3To709,
    ];

    pub const FILM_ALL: [Self; 4] = [
        Self::Kodak2383,
        Self::FilmWarm,
        Self::TealOrange,
        Self::ClassicBw,
    ];

    pub fn category(self) -> LutCategory {
        match self {
            Self::SonyFl
            | Self::SonyFl2
            | Self::SonyFl3
            | Self::SonyIn
            | Self::SonyVv
            | Self::SonyPt
            | Self::SonySh
            | Self::SonySLog3To709 => LutCategory::Sony,
            Self::FujiClassicChrome
            | Self::FujiClassicNeg
            | Self::FujiVelvia
            | Self::FujiProvia
            | Self::FujiEterna
            | Self::FujiAcros => LutCategory::Fuji,
            Self::NikonDream
            | Self::NikonMorning
            | Self::NikonSunday
            | Self::NikonCarbon
            | Self::NikonNLogTo709 => LutCategory::Nikon,
            Self::CanonPortrait
            | Self::CanonLandscape
            | Self::CanonFineDetail
            | Self::CanonCLog3To709 => LutCategory::Canon,
            Self::Kodak2383 | Self::FilmWarm | Self::TealOrange | Self::ClassicBw => {
                LutCategory::Film
            }
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::SonyFl => tr("FL 胶片", "Sony FL"),
            Self::SonyFl2 => tr("FL2 暖胶片", "Sony FL2"),
            Self::SonyFl3 => tr("FL3 清冷", "Sony FL3"),
            Self::SonyIn => tr("IN 即时", "Sony IN"),
            Self::SonyVv => tr("VV 鲜明", "Sony VV"),
            Self::SonyPt => tr("PT 人像", "Sony PT"),
            Self::SonySh => tr("SH 柔亮", "Sony SH"),
            Self::SonySLog3To709 => tr("S-Log3→709", "S-Log3→709"),
            Self::FujiClassicChrome => tr("经典正片", "Classic Chrome"),
            Self::FujiClassicNeg => tr("经典负片", "Classic Neg."),
            Self::FujiVelvia => tr("鲜艳 Velvia", "Velvia"),
            Self::FujiProvia => tr("标准 Provia", "Provia"),
            Self::FujiEterna => tr("电影 Eterna", "Eterna"),
            Self::FujiAcros => tr("Acros 黑白", "Acros"),
            Self::NikonDream => tr("梦幻 Dream", "Dream"),
            Self::NikonMorning => tr("清晨 Morning", "Morning"),
            Self::NikonSunday => tr("星期日 Sunday", "Sunday"),
            Self::NikonCarbon => tr("炭黑 Carbon", "Carbon"),
            Self::NikonNLogTo709 => tr("N-Log→709", "N-Log→709"),
            Self::CanonPortrait => tr("佳能人像", "Portrait"),
            Self::CanonLandscape => tr("佳能风光", "Landscape"),
            Self::CanonFineDetail => tr("精致细节", "Fine Detail"),
            Self::CanonCLog3To709 => tr("C-Log3→709", "C-Log3→709"),
            Self::Kodak2383 => tr("柯达 2383", "Kodak 2383"),
            Self::FilmWarm => tr("暖调胶片", "Film Warm"),
            Self::TealOrange => tr("青橙电影", "Teal & Orange"),
            Self::ClassicBw => tr("经典黑白", "Classic B&W"),
        }
    }

    pub fn tooltip(self) -> &'static str {
        match self {
            Self::SonyFl => tr(
                "Sony Creative Look FL：沉稳反差、柔和青绿与胶片暗部",
                "Sony Creative Look FL: moody contrast, muted greens, filmic blacks",
            ),
            Self::SonyFl2 => tr(
                "Sony Creative Look FL2：柔和复古暖调胶片，奶油高光与松弛怀旧感",
                "Sony Creative Look FL2: nostalgic warm matte film, creamy highlights & mellow greens",
            ),
            Self::SonyFl3 => tr(
                "Sony Creative Look FL3：清透冷峻胶片反差，明快天空蓝与利落暗部",
                "Sony Creative Look FL3: crisp cool-toned film contrast, vivid skies & deep blacks",
            ),
            Self::SonyIn => tr(
                "Sony Creative Look IN：低饱和哑光黑位与复古拍立得质感",
                "Sony Creative Look IN: matte lifted blacks & soft instant-film tone",
            ),
            Self::SonyVv => tr(
                "Sony Creative Look VV：通透鲜明色彩与明快反差",
                "Sony Creative Look VV: punchy contrast & lively saturation",
            ),
            Self::SonyPt => tr(
                "Sony Creative Look PT：柔和高光滚降与自然暖润肤色",
                "Sony Creative Look PT: gentle highlight roll-off & warm skin tones",
            ),
            Self::SonySh => tr(
                "Sony Creative Look SH：明亮日系低反差、通透柔亮高光",
                "Sony Creative Look SH: airy high-key lift & pastel soft highlights",
            ),
            Self::SonySLog3To709 => tr(
                "Sony S-Log3 / S-Gamut3.Cine 还原 Rec.709（适合灰片视频与 S-Log3 素材）",
                "Sony S-Log3 / S-Gamut3.Cine to Rec.709 technical conversion (for Log footage)",
            ),
            Self::FujiClassicChrome => tr(
                "富士 Classic Chrome 风格：克制饱和度、偏青天空与扎实暗部层次",
                "Fujifilm Classic Chrome style: restrained saturation, cyan skies & crisp shadows",
            ),
            Self::FujiClassicNeg => tr(
                "富士 Classic Neg. 风格：街头负片高反差、青绿暗部与浓郁砖红暖调",
                "Fujifilm Classic Neg. style: street negative contrast, teal shadows & rich earthy reds",
            ),
            Self::FujiVelvia => tr(
                "富士 Velvia 反转片风格：浓郁通透风光色彩、饱满蓝绿与明快反差",
                "Fujifilm Velvia style: vivid landscape reversal film with rich greens, blues & punch",
            ),
            Self::FujiProvia => tr(
                "富士 Provia 标准风格：均衡通透色彩与细腻中间调层次",
                "Fujifilm Provia style: balanced faithful transparency color with clean micro-contrast",
            ),
            Self::FujiEterna => tr(
                "富士 Eterna 电影风格：低饱和柔和反差与宽容高光暗部滚降",
                "Fujifilm Eterna style: cinematic low saturation with soft highlight & shadow roll-off",
            ),
            Self::FujiAcros => tr(
                "富士 Acros 黑白风格：细腻银盐影调、扎实黑位与顺滑高光过渡",
                "Fujifilm Acros style: rich tonal monochrome with deep blacks & smooth midtones",
            ),
            Self::NikonDream => tr(
                "尼康创意优化校准 Dream：柔和梦幻暖粉高光与轻柔反差",
                "Nikon Creative Picture Control Dream: soft pastel warmth & gentle airy highlights",
            ),
            Self::NikonMorning => tr(
                "尼康创意优化校准 Morning：清透晨光微冷高调与干净蓝绿",
                "Nikon Creative Picture Control Morning: bright crisp cool morning light & fresh tones",
            ),
            Self::NikonSunday => tr(
                "尼康创意优化校准 Sunday：慵懒琥珀暖阳与微提暗部氛围",
                "Nikon Creative Picture Control Sunday: warm golden afternoon glow & lifted shadows",
            ),
            Self::NikonCarbon => tr(
                "尼康创意优化校准 Carbon：深沉炭黑低调黑白与硬朗轮廓反差",
                "Nikon Creative Picture Control Carbon: deep low-key graphite monochrome contrast",
            ),
            Self::NikonNLogTo709 => tr(
                "Nikon N-Log (Rec.2020) 还原 Rec.709（适合尼康 Log 视频素材）",
                "Nikon N-Log (Rec.2020) to Rec.709 conversion (for Nikon Log footage)",
            ),
            Self::CanonPortrait => tr(
                "佳能人像风格：标志性红润白皙肤色与柔和顺滑高光",
                "Canon Portrait style: signature rosy-warm flattering skin tones & smooth highlights",
            ),
            Self::CanonLandscape => tr(
                "佳能风光风格：清透湛蓝天空、翠绿植被与利落反差",
                "Canon Landscape style: vibrant blue skies, lush greens & crisp clarity",
            ),
            Self::CanonFineDetail => tr(
                "佳能精致细节风格：中性精准还原与清晰层次分离（适合静物建筑）",
                "Canon Fine Detail style: clean neutral color accuracy & crisp tonal separation",
            ),
            Self::CanonCLog3To709 => tr(
                "Canon Log 3 (Cinema Gamut) 还原 Rec.709（适合佳能 C-Log3 素材）",
                "Canon Log 3 (Cinema Gamut) to Rec.709 conversion (for C-Log3 footage)",
            ),
            Self::Kodak2383 => tr(
                "经典柯达 2383 电影印片风格：厚重青黑暗部、浓郁红黄与电影质感高光",
                "Kodak 2383 cinema print film style: dense teal-blacks, rich reds & filmic highlights",
            ),
            Self::FilmWarm => tr(
                "暖调胶片：柔和 S 曲线与温暖金色高光",
                "Film Warm: gentle S-curve with warm golden highlights",
            ),
            Self::TealOrange => tr(
                "电影青橙：暗部偏青蓝、高光与肤色偏暖橙",
                "Teal & Orange: cinematic teal shadows and warm orange highlights",
            ),
            Self::ClassicBw => tr(
                "经典胶片黑白：银盐灰阶权重与微反差曲线",
                "Classic B&W: film-weighted monochrome with subtle contrast curve",
            ),
        }
    }

    pub fn filename_slug(self) -> &'static str {
        match self {
            Self::SonyFl => "sony_fl",
            Self::SonyFl2 => "sony_fl2",
            Self::SonyFl3 => "sony_fl3",
            Self::SonyIn => "sony_in",
            Self::SonyVv => "sony_vv",
            Self::SonyPt => "sony_pt",
            Self::SonySh => "sony_sh",
            Self::SonySLog3To709 => "sony_slog3_rec709",
            Self::FujiClassicChrome => "fuji_classic_chrome",
            Self::FujiClassicNeg => "fuji_classic_neg",
            Self::FujiVelvia => "fuji_velvia",
            Self::FujiProvia => "fuji_provia",
            Self::FujiEterna => "fuji_eterna",
            Self::FujiAcros => "fuji_acros",
            Self::NikonDream => "nikon_dream",
            Self::NikonMorning => "nikon_morning",
            Self::NikonSunday => "nikon_sunday",
            Self::NikonCarbon => "nikon_carbon",
            Self::NikonNLogTo709 => "nikon_nlog_rec709",
            Self::CanonPortrait => "canon_portrait",
            Self::CanonLandscape => "canon_landscape",
            Self::CanonFineDetail => "canon_fine_detail",
            Self::CanonCLog3To709 => "canon_clog3_rec709",
            Self::Kodak2383 => "kodak_2383",
            Self::FilmWarm => "film_warm",
            Self::TealOrange => "teal_orange",
            Self::ClassicBw => "classic_bw",
        }
    }

    /// Generates a smooth `17^3` 3D LUT table procedurally.
    pub fn build(self) -> Lut3D {
        const N: usize = 17;
        let denom = (N - 1) as f32;
        let mut table = Vec::with_capacity(N * N * N);
        let smooth_s = |x: f32, amount: f32| -> f32 {
            let c = x * x * (3.0 - 2.0 * x);
            (x * (1.0 - amount) + c * amount).clamp(0.0, 1.0)
        };
        let sat_adjust = |r: f32, g: f32, b: f32, factor: f32| -> [f32; 3] {
            let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            [
                (y + (r - y) * factor).clamp(0.0, 1.0),
                (y + (g - y) * factor).clamp(0.0, 1.0),
                (y + (b - y) * factor).clamp(0.0, 1.0),
            ]
        };
        let tonemap_709 = |x: f32| -> f32 {
            let mapped = (x * (1.0 + x * 0.18)) / (1.0 + x * 0.95);
            let c = mapped.clamp(0.0, 1.0);
            if c < 0.018 {
                4.5 * c
            } else {
                1.099 * c.powf(0.45) - 0.099
            }
            .clamp(0.0, 1.0)
        };

        for b_idx in 0..N {
            let b = b_idx as f32 / denom;
            for g_idx in 0..N {
                let g = g_idx as f32 / denom;
                for r_idx in 0..N {
                    let r = r_idx as f32 / denom;
                    let out = match self {
                        // ===== Sony =====
                        Self::SonyFl => {
                            let [sr, sg, sb] = sat_adjust(r, g, b, 0.88);
                            let cr = smooth_s(sr, 0.42);
                            let cg = smooth_s(sg, 0.44);
                            let cb = smooth_s(sb, 0.40);
                            let y = 0.2126 * cr + 0.7152 * cg + 0.0722 * cb;
                            let sh = (1.0 - y).powf(2.0);
                            let hi = y.powf(1.5);
                            [
                                (cr * 0.99 + hi * 0.025 - sh * 0.020).clamp(0.0, 1.0),
                                (cg * 0.97 + sh * 0.008).clamp(0.0, 1.0),
                                (cb * 0.96 + sh * 0.032 - hi * 0.015).clamp(0.0, 1.0),
                            ]
                        }
                        Self::SonyFl2 => {
                            // Sony FL2: nostalgic warm matte film, creamy golden highlights, mellow foliage
                            let [sr, sg, sb] = sat_adjust(r, g, b, 0.82);
                            let lift = |x: f32| (0.042 + smooth_s(x, 0.22) * 0.92).clamp(0.0, 1.0);
                            let cr = lift(sr);
                            let cg = lift(sg);
                            let cb = lift(sb);
                            let y = 0.2126 * cr + 0.7152 * cg + 0.0722 * cb;
                            let hi = y.powf(1.3);
                            let sh = (1.0 - y).powf(1.8);
                            [
                                (cr * 1.015 + hi * 0.032 + sh * 0.008).clamp(0.0, 1.0),
                                (cg * 0.995 + hi * 0.016 - sh * 0.004).clamp(0.0, 1.0),
                                (cb * 0.935 - hi * 0.024 + sh * 0.018).clamp(0.0, 1.0),
                            ]
                        }
                        Self::SonyFl3 => {
                            // Sony FL3: crisp cool film contrast, punchy cyan-blue skies, deep clean shadows
                            let cr = smooth_s(r, 0.48);
                            let cg = smooth_s(g, 0.46);
                            let cb = smooth_s(b, 0.44);
                            let [sr, sg, sb] = sat_adjust(cr, cg, cb, 1.06);
                            let y = 0.2126 * sr + 0.7152 * sg + 0.0722 * sb;
                            let sh = (1.0 - y).powf(2.0);
                            let blue_dom = (sb - sr).max(0.0);
                            [
                                (sr * 0.965 - sh * 0.022).clamp(0.0, 1.0),
                                (sg * 0.99 + blue_dom * 0.05).clamp(0.0, 1.0),
                                (sb * 1.035 + sh * 0.026).clamp(0.0, 1.0),
                            ]
                        }
                        Self::SonyIn => {
                            let [sr, sg, sb] = sat_adjust(r, g, b, 0.76);
                            let lift = |x: f32| (0.055 + x * 0.89).clamp(0.0, 1.0);
                            let lr = lift(sr);
                            let lg = lift(sg);
                            let lb = lift(sb);
                            let y = 0.2126 * lr + 0.7152 * lg + 0.0722 * lb;
                            [
                                (lr + y * 0.022 - (1.0 - y) * 0.012).clamp(0.0, 1.0),
                                (lg + 0.006).clamp(0.0, 1.0),
                                (lb + (1.0 - y) * 0.028 - y * 0.018).clamp(0.0, 1.0),
                            ]
                        }
                        Self::SonyVv => {
                            let cr = smooth_s(r, 0.34);
                            let cg = smooth_s(g, 0.34);
                            let cb = smooth_s(b, 0.34);
                            let [vr, vg, vb] = sat_adjust(cr, cg, cb, 1.24);
                            [
                                (vr * 1.01).clamp(0.0, 1.0),
                                (vg * 1.005).clamp(0.0, 1.0),
                                (vb * 1.02).clamp(0.0, 1.0),
                            ]
                        }
                        Self::SonyPt => {
                            let cr = (r.powf(0.95) * 0.96 + 0.02).clamp(0.0, 1.0);
                            let cg = (g.powf(0.97) * 0.96 + 0.015).clamp(0.0, 1.0);
                            let cb = (b.powf(1.01) * 0.94 + 0.015).clamp(0.0, 1.0);
                            let [sr, sg, sb] = sat_adjust(cr, cg, cb, 0.95);
                            [
                                (sr + 0.018 * (1.0 - (sr - 0.6).abs())).clamp(0.0, 1.0),
                                (sg + 0.005).clamp(0.0, 1.0),
                                (sb * 0.985).clamp(0.0, 1.0),
                            ]
                        }
                        Self::SonySh => {
                            let hi_lift = |x: f32| (x.powf(0.80) * 0.92 + 0.06).clamp(0.0, 1.0);
                            let hr = hi_lift(r);
                            let hg = hi_lift(g);
                            let hb = hi_lift(b);
                            let [sr, sg, sb] = sat_adjust(hr, hg, hb, 0.86);
                            [
                                (sr + 0.01).clamp(0.0, 1.0),
                                (sg + 0.012).clamp(0.0, 1.0),
                                (sb + 0.018).clamp(0.0, 1.0),
                            ]
                        }
                        Self::SonySLog3To709 => {
                            let slog3_to_lin = |v: f32| -> f32 {
                                let code = v * 1023.0;
                                if code >= 171.210_3 {
                                    10.0f32.powf((code - 420.0) / 261.5) * (0.18 + 0.01) - 0.01
                                } else {
                                    (code - 95.0) * 0.011_250 / (171.210_3 - 95.0)
                                }
                                .max(0.0)
                            };
                            let lr = slog3_to_lin(r);
                            let lg = slog3_to_lin(g);
                            let lb = slog3_to_lin(b);
                            let r709 = (1.846_779 * lr - 0.525_986 * lg - 0.210_545 * lb).max(0.0);
                            let g709 = (-0.444_153 * lr + 1.259_443 * lg + 0.149_400 * lb).max(0.0);
                            let b709 = (0.040_855 * lr + 0.015_641 * lg + 0.868_207 * lb).max(0.0);
                            [tonemap_709(r709), tonemap_709(g709), tonemap_709(b709)]
                        }

                        // ===== Fujifilm =====
                        Self::FujiClassicChrome => {
                            let [sr, sg, sb] = sat_adjust(r, g, b, 0.84);
                            let cr = smooth_s(sr, 0.36);
                            let cg = smooth_s(sg, 0.34);
                            let cb = smooth_s(sb, 0.32);
                            let blue_dom = (cb - cr).max(0.0);
                            [
                                (cr * 0.985 + 0.008).clamp(0.0, 1.0),
                                (cg + blue_dom * 0.08).clamp(0.0, 1.0),
                                (cb * 0.97 + 0.015 * (1.0 - cb)).clamp(0.0, 1.0),
                            ]
                        }
                        Self::FujiClassicNeg => {
                            // Classic Neg. (Superia): strong shadow contrast, teal-green shadows, warm terracotta reds
                            let cr = smooth_s(r, 0.52);
                            let cg = smooth_s(g, 0.48);
                            let cb = smooth_s(b, 0.46);
                            let [sr, sg, sb] = sat_adjust(cr, cg, cb, 0.92);
                            let y = 0.2126 * sr + 0.7152 * sg + 0.0722 * sb;
                            let sh = (1.0 - y).powf(1.9);
                            let red_dom = (sr - sg).max(0.0);
                            [
                                (sr * 1.03 + red_dom * 0.06 - sh * 0.032).clamp(0.0, 1.0),
                                (sg * 0.975 + sh * 0.022).clamp(0.0, 1.0),
                                (sb * 0.94 + sh * 0.038 - red_dom * 0.04).clamp(0.0, 1.0),
                            ]
                        }
                        Self::FujiVelvia => {
                            // Velvia: vivid landscape reversal film, saturated greens/blues/reds, deep blacks
                            let cr = smooth_s(r, 0.44);
                            let cg = smooth_s(g, 0.44);
                            let cb = smooth_s(b, 0.44);
                            let [vr, vg, vb] = sat_adjust(cr, cg, cb, 1.32);
                            let green_dom = (vg - vr).max(0.0);
                            [
                                (vr * 1.02).clamp(0.0, 1.0),
                                (vg * 1.025 + green_dom * 0.03).clamp(0.0, 1.0),
                                (vb * 1.03).clamp(0.0, 1.0),
                            ]
                        }
                        Self::FujiProvia => {
                            // Provia: clean balanced standard transparency with subtle crispness
                            let cr = smooth_s(r, 0.20);
                            let cg = smooth_s(g, 0.20);
                            let cb = smooth_s(b, 0.20);
                            let [vr, vg, vb] = sat_adjust(cr, cg, cb, 1.06);
                            [
                                (vr * 1.005).clamp(0.0, 1.0),
                                (vg * 1.005).clamp(0.0, 1.0),
                                (vb * 1.01).clamp(0.0, 1.0),
                            ]
                        }
                        Self::FujiEterna => {
                            // Eterna: cinema stock, soft rolled highlights, lifted shadows, restrained color
                            let [sr, sg, sb] = sat_adjust(r, g, b, 0.72);
                            let soft = |x: f32| (0.048 + x.powf(0.95) * 0.885).clamp(0.0, 1.0);
                            let er = soft(sr);
                            let eg = soft(sg);
                            let eb = soft(sb);
                            let y = 0.2126 * er + 0.7152 * eg + 0.0722 * eb;
                            [
                                (er * 0.99 + y * 0.008).clamp(0.0, 1.0),
                                (eg * 1.002).clamp(0.0, 1.0),
                                (eb * 1.008 + (1.0 - y) * 0.012).clamp(0.0, 1.0),
                            ]
                        }
                        Self::FujiAcros => {
                            // Acros: rich silver-halide monochrome with deep blacks & luminous skin highlights
                            let y = (0.34 * r + 0.54 * g + 0.12 * b).clamp(0.0, 1.0);
                            let v = smooth_s(y.powf(1.04), 0.56);
                            [v, v, v]
                        }

                        // ===== Nikon =====
                        Self::NikonDream => {
                            // Nikon Dream: soft pastel warmth, glowing lifted midtones & gentle rose-peach highlights
                            let lift = |x: f32| (0.05 + x.powf(0.84) * 0.91).clamp(0.0, 1.0);
                            let [sr, sg, sb] = sat_adjust(lift(r), lift(g), lift(b), 0.86);
                            let y = 0.2126 * sr + 0.7152 * sg + 0.0722 * sb;
                            [
                                (sr + y * 0.028).clamp(0.0, 1.0),
                                (sg + y * 0.012).clamp(0.0, 1.0),
                                (sb + (1.0 - y) * 0.018).clamp(0.0, 1.0),
                            ]
                        }
                        Self::NikonMorning => {
                            // Nikon Morning: bright airy cool-fresh high-key light
                            let lift = |x: f32| (0.04 + x.powf(0.82) * 0.94).clamp(0.0, 1.0);
                            let [sr, sg, sb] = sat_adjust(lift(r), lift(g), lift(b), 0.94);
                            [
                                (sr * 0.985).clamp(0.0, 1.0),
                                (sg * 1.008 + 0.006).clamp(0.0, 1.0),
                                (sb * 1.028 + 0.012).clamp(0.0, 1.0),
                            ]
                        }
                        Self::NikonSunday => {
                            // Nikon Sunday: warm golden afternoon glow, relaxed lifted blacks
                            let lift = |x: f32| (0.045 + smooth_s(x, 0.18) * 0.91).clamp(0.0, 1.0);
                            let [sr, sg, sb] = sat_adjust(lift(r), lift(g), lift(b), 0.92);
                            let y = 0.2126 * sr + 0.7152 * sg + 0.0722 * sb;
                            [
                                (sr * 1.04 + y * 0.02).clamp(0.0, 1.0),
                                (sg * 1.015 + y * 0.01).clamp(0.0, 1.0),
                                (sb * 0.91 + (1.0 - y) * 0.015).clamp(0.0, 1.0),
                            ]
                        }
                        Self::NikonCarbon => {
                            // Nikon Carbon: deep low-key moody graphite monochrome
                            let y = (0.28 * r + 0.60 * g + 0.12 * b).clamp(0.0, 1.0);
                            let v = smooth_s(y.powf(1.18), 0.62);
                            [(v * 0.97).clamp(0.0, 1.0), (v * 0.98).clamp(0.0, 1.0), v]
                        }
                        Self::NikonNLogTo709 => {
                            // Nikon N-Log inverse transfer -> linear Rec.2020 -> Rec.709 matrix -> filmic Rec.709 OETF
                            let nlog_to_lin = |v: f32| -> f32 {
                                let code = v * 1023.0;
                                if code < 452.0 {
                                    let x = ((code / 650.0).max(0.0)).powf(3.0) - 0.0075;
                                    x.max(0.0)
                                } else {
                                    ((code - 619.0) / 150.0).exp().max(0.0)
                                }
                            };
                            let lr = nlog_to_lin(r);
                            let lg = nlog_to_lin(g);
                            let lb = nlog_to_lin(b);
                            // Rec.2020 -> Rec.709 linear matrix
                            let r709 = (1.660_491 * lr - 0.587_641 * lg - 0.072_850 * lb).max(0.0);
                            let g709 = (-0.124_550 * lr + 1.132_9 * lg - 0.008_349 * lb).max(0.0);
                            let b709 = (-0.018_151 * lr - 0.100_579 * lg + 1.118_73 * lb).max(0.0);
                            [tonemap_709(r709), tonemap_709(g709), tonemap_709(b709)]
                        }

                        // ===== Canon =====
                        Self::CanonPortrait => {
                            // Canon Portrait: signature rosy-warm flattering skin tones & smooth highlights
                            let cr = (r.powf(0.94) * 0.975 + 0.015).clamp(0.0, 1.0);
                            let cg = (g.powf(0.97) * 0.965 + 0.012).clamp(0.0, 1.0);
                            let cb = (b.powf(0.99) * 0.96 + 0.014).clamp(0.0, 1.0);
                            let skin = (cr - cb).max(0.0) * (1.0 - (cr - 0.65).abs()).max(0.0);
                            [
                                (cr + skin * 0.045).clamp(0.0, 1.0),
                                (cg + skin * 0.008).clamp(0.0, 1.0),
                                (cb + skin * 0.018).clamp(0.0, 1.0),
                            ]
                        }
                        Self::CanonLandscape => {
                            // Canon Landscape: crisp contrast, vivid blue skies & emerald greens
                            let cr = smooth_s(r, 0.36);
                            let cg = smooth_s(g, 0.36);
                            let cb = smooth_s(b, 0.36);
                            let [vr, vg, vb] = sat_adjust(cr, cg, cb, 1.22);
                            let blue_dom = (vb - vr).max(0.0);
                            let green_dom = (vg - vr).max(0.0);
                            [
                                (vr * 0.995).clamp(0.0, 1.0),
                                (vg + green_dom * 0.045).clamp(0.0, 1.0),
                                (vb + blue_dom * 0.055).clamp(0.0, 1.0),
                            ]
                        }
                        Self::CanonFineDetail => {
                            // Canon Fine Detail: clean neutral micro-contrast separation
                            let cr = smooth_s(r, 0.28);
                            let cg = smooth_s(g, 0.28);
                            let cb = smooth_s(b, 0.28);
                            sat_adjust(cr, cg, cb, 1.04)
                        }
                        Self::CanonCLog3To709 => {
                            // Canon Log 3 inverse transfer -> linear Cinema Gamut -> Rec.709 -> filmic Rec.709 OETF
                            let clog3_to_lin = |v: f32| -> f32 {
                                if v >= 0.125_122 {
                                    (10.0f32.powf((v - 0.073_059) / 0.367_268) - 1.0) / 14.983_25
                                } else {
                                    (v - 0.073_059) / 2.306_98
                                }
                                .max(0.0)
                            };
                            let lr = clog3_to_lin(r);
                            let lg = clog3_to_lin(g);
                            let lb = clog3_to_lin(b);
                            // Canon Cinema Gamut -> Rec.709 linear matrix
                            let r709 = (1.489_814 * lr - 0.260_897 * lg - 0.142_444 * lb).max(0.0);
                            let g709 = (-0.458_168 * lr + 1.261_625 * lg + 0.159_621 * lb).max(0.0);
                            let b709 = (-0.070_346 * lr + 0.022_157 * lg + 0.996_115 * lb).max(0.0);
                            [tonemap_709(r709), tonemap_709(g709), tonemap_709(b709)]
                        }

                        // ===== Cinema & Classic Film =====
                        Self::Kodak2383 => {
                            // Kodak 2383 print film: rich contrast, deep teal shadows, dense reds, warm highlights
                            let cr = smooth_s(r, 0.50);
                            let cg = smooth_s(g, 0.48);
                            let cb = smooth_s(b, 0.52);
                            let [sr, sg, sb] = sat_adjust(cr, cg, cb, 1.08);
                            let y = 0.2126 * sr + 0.7152 * sg + 0.0722 * sb;
                            let sh = (1.0 - y).powf(2.2);
                            let hi = y.powf(1.4);
                            [
                                (sr * 1.02 + hi * 0.032 - sh * 0.028).clamp(0.0, 1.0),
                                (sg * 0.985 + hi * 0.010 + sh * 0.010).clamp(0.0, 1.0),
                                (sb * 0.955 - hi * 0.030 + sh * 0.038).clamp(0.0, 1.0),
                            ]
                        }
                        Self::FilmWarm => {
                            let rr = (smooth_s(r, 0.28) * 1.04 + 0.015).min(1.0);
                            let gg = (smooth_s(g, 0.28) * 1.01 + 0.008).min(1.0);
                            let bb = (smooth_s(b, 0.28) * 0.91 + 0.025 * (1.0 - b)).clamp(0.0, 1.0);
                            [rr, gg, bb]
                        }
                        Self::TealOrange => {
                            let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                            let shadow = (1.0 - luma).powf(1.6);
                            let hi = luma.powf(1.2);
                            let rr = (r + hi * 0.085 - shadow * 0.055).clamp(0.0, 1.0);
                            let gg = (g + hi * 0.015 + shadow * 0.025).clamp(0.0, 1.0);
                            let bb = (b - hi * 0.075 + shadow * 0.085).clamp(0.0, 1.0);
                            [rr, gg, bb]
                        }
                        Self::ClassicBw => {
                            let y = (0.299 * r + 0.587 * g + 0.114 * b).clamp(0.0, 1.0);
                            let v = smooth_s(y, 0.45);
                            [v, v, v]
                        }
                    };
                    table.push(out);
                }
            }
        }
        Lut3D::new_internal(
            self.label().to_string(),
            None,
            false,
            Some(self),
            N,
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
            table,
        )
    }
}

/// Loaded 3D Lookup Table (`size^3` RGB lattice in Adobe `.cube` order: R fastest, then G, then B).
#[derive(Debug, Clone)]
pub struct Lut3D {
    pub title: String,
    pub source_path: Option<PathBuf>,
    pub is_cube_file: bool,
    pub preset: Option<LutPreset>,
    pub size: usize,
    pub domain_min: [f32; 3],
    pub domain_max: [f32; 3],
    /// Precomputed `(size - 1) / (domain_max[c] - domain_min[c])` eliminating 3 divisions/pixel.
    inv_domain_scale: [f32; 3],
    table: Vec<[f32; 3]>,
}

impl Lut3D {
    #[allow(clippy::too_many_arguments)]
    fn new_internal(
        title: String,
        source_path: Option<PathBuf>,
        is_cube_file: bool,
        preset: Option<LutPreset>,
        size: usize,
        domain_min: [f32; 3],
        domain_max: [f32; 3],
        table: Vec<[f32; 3]>,
    ) -> Self {
        let max_idx = size.saturating_sub(1) as f32;
        let inv_domain_scale = [
            max_idx / (domain_max[0] - domain_min[0]),
            max_idx / (domain_max[1] - domain_min[1]),
            max_idx / (domain_max[2] - domain_min[2]),
        ];
        Self {
            title,
            source_path,
            is_cube_file,
            preset,
            size,
            domain_min,
            domain_max,
            inv_domain_scale,
            table,
        }
    }

    /// Stable 64-bit FNV-1a fingerprint over LUT geometry, domain, and table entries.
    fn content_hash64(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let feed = |h: &mut u64, bytes: &[u8]| {
            for &b in bytes {
                *h ^= b as u64;
                *h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        feed(&mut h, &(self.size as u64).to_le_bytes());
        for v in self.domain_min.iter().chain(self.domain_max.iter()) {
            feed(&mut h, &v.to_bits().to_le_bytes());
        }
        // Sample full table for <= 33^3, stride cleanly for huge Hald CLUTs while covering corners/body.
        let stride = (self.table.len() / 65_536).max(1);
        for rgb in self.table.iter().step_by(stride) {
            feed(&mut h, &rgb[0].to_bits().to_le_bytes());
            feed(&mut h, &rgb[1].to_bits().to_le_bytes());
            feed(&mut h, &rgb[2].to_bits().to_le_bytes());
        }
        feed(&mut h, &(self.table.len() as u64).to_le_bytes());
        h
    }

    /// Display name respecting current UI language for built-in presets.
    pub fn display_name(&self) -> String {
        if let Some(p) = self.preset {
            p.label().to_string()
        } else {
            self.title.clone()
        }
    }

    /// Serializes this 3D LUT atomically to an Adobe `.cube` file (used to feed built-in presets
    /// or Hald CLUTs directly into `libmpv --image-lut` for live GPU video grading).
    pub fn write_cube_file(&self, path: &Path) -> Result<()> {
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let _ = std::fs::create_dir_all(parent);
        let mut out = String::with_capacity(self.table.len() * 28 + 128);
        out.push_str(&format!("TITLE \"{}\"\n", self.export_slug()));
        out.push_str(&format!("LUT_3D_SIZE {}\n", self.size));
        out.push_str(&format!(
            "DOMAIN_MIN {:.6} {:.6} {:.6}\n",
            self.domain_min[0], self.domain_min[1], self.domain_min[2]
        ));
        out.push_str(&format!(
            "DOMAIN_MAX {:.6} {:.6} {:.6}\n",
            self.domain_max[0], self.domain_max[1], self.domain_max[2]
        ));
        for [r, g, b] in &self.table {
            out.push_str(&format!("{r:.6} {g:.6} {b:.6}\n"));
        }
        let seq = TEMP_CUBE_SEQ.fetch_add(1, Ordering::Relaxed);
        let fname = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("lut.cube");
        let tmp = parent.join(format!(".{fname}.{}.{seq}.tmp", std::process::id()));
        if let Err(err) = std::fs::write(&tmp, out) {
            let _ = std::fs::remove_file(&tmp);
            return Err(err).with_context(|| {
                if is_en() {
                    format!("Failed to write temporary .cube file: {}", path.display())
                } else {
                    format!("无法写入临时 .cube 文件: {}", path.display())
                }
            });
        }
        if let Err(err) = std::fs::rename(&tmp, path) {
            let _ = std::fs::remove_file(&tmp);
            return Err(err).with_context(|| {
                if is_en() {
                    format!("Failed to commit temporary .cube file: {}", path.display())
                } else {
                    format!("无法提交临时 .cube 文件: {}", path.display())
                }
            });
        }
        Ok(())
    }

    /// Returns a `.cube` file path usable by `libmpv --image-lut`, materializing a content-hashed
    /// temp `.cube` under `%TEMP%/lumeview_luts/` for built-in presets or Hald CLUT PNGs.
    pub fn ensure_cube_path_for_video(&self) -> Option<PathBuf> {
        if self.is_cube_file
            && let Some(p) = &self.source_path
        {
            return Some(p.clone());
        }
        let dir = std::env::temp_dir().join("lumeview_luts");
        let hash = self.content_hash64();
        let file = dir.join(format!(
            "{}_{}_{hash:016x}.cube",
            self.export_slug(),
            self.size
        ));
        if file.is_file() {
            return Some(file);
        }
        if self.write_cube_file(&file).is_ok() {
            prune_temp_cube_dir(&dir);
            Some(file)
        } else {
            None
        }
    }

    /// Safe filename slug for exported copies (e.g. `photo_lut_kodak2383.png`).
    pub fn export_slug(&self) -> String {
        if let Some(p) = self.preset {
            return p.filename_slug().to_string();
        }
        let raw = self
            .source_path
            .as_deref()
            .and_then(Path::file_stem)
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.title.clone());
        let cleaned: String = raw
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let trimmed = cleaned.trim_matches('_');
        if trimmed.is_empty() {
            "lut".to_string()
        } else {
            trimmed.chars().take(32).collect()
        }
    }

    /// Loads either an Adobe `.cube` 3D LUT or a Hald CLUT PNG/TIFF image from disk.
    pub fn load_from_path(path: &Path) -> Result<Self> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        let fallback_title = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "LUT".to_string());

        let mut lut = match ext.as_str() {
            "cube" => {
                let meta = std::fs::metadata(path).with_context(|| {
                    if is_en() {
                        format!("Failed to stat .cube file: {}", path.display())
                    } else {
                        format!("无法读取 .cube 文件信息: {}", path.display())
                    }
                })?;
                if meta.len() > MAX_CUBE_FILE_BYTES {
                    bail!(
                        "{}",
                        tr(
                            ".cube 文件过大（超过 64 MiB 安全上限）",
                            ".cube file exceeds 64 MiB safety limit",
                        )
                    );
                }
                let text = std::fs::read_to_string(path).with_context(|| {
                    if is_en() {
                        format!("Failed to read .cube file: {}", path.display())
                    } else {
                        format!("无法读取 .cube 文件: {}", path.display())
                    }
                })?;
                let mut l = Self::from_cube_str(&text, &fallback_title)?;
                l.is_cube_file = true;
                l
            }
            "png" | "tif" | "tiff" => Self::from_hald_image_path(path, &fallback_title)?,
            _ => {
                bail!(
                    "{}",
                    tr(
                        "仅支持 Adobe .cube 或 Hald CLUT PNG/TIFF 滤镜文件",
                        "Only Adobe .cube or Hald CLUT PNG/TIFF LUT files are supported",
                    )
                );
            }
        };
        lut.source_path = Some(path.to_path_buf());
        Ok(lut)
    }

    /// Parses an Adobe `.cube` 3D LUT from text.
    pub fn from_cube_str(text: &str, fallback_title: &str) -> Result<Self> {
        let mut title: Option<String> = None;
        let mut size: Option<usize> = None;
        let mut domain_min = [0.0f32, 0.0, 0.0];
        let mut domain_max = [1.0f32, 1.0, 1.0];
        let mut table: Vec<[f32; 3]> = Vec::new();

        for raw_line in text.lines() {
            let line = raw_line.trim_start_matches('\u{feff}').trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            // Strip inline `#` comments if present
            let code = line.split('#').next().unwrap_or("").trim();
            if code.is_empty() {
                continue;
            }

            if let Some(rest) = strip_keyword(code, "TITLE") {
                let cleaned = rest.trim().trim_matches('"').trim();
                if !cleaned.is_empty() {
                    title = Some(cleaned.to_string());
                }
                continue;
            }
            if strip_keyword(code, "LUT_1D_SIZE").is_some() {
                bail!(
                    "{}",
                    tr(
                        "暂不支持 1D .cube LUT，请加载 3D LUT（LUT_3D_SIZE）",
                        "1D .cube LUTs are not supported yet; please load a 3D LUT (LUT_3D_SIZE)",
                    )
                );
            }
            if let Some(rest) = strip_keyword(code, "LUT_3D_SIZE") {
                let n: usize = rest.trim().parse().map_err(|_| {
                    anyhow!(
                        "{}",
                        tr("无效的 LUT_3D_SIZE 数值", "Invalid LUT_3D_SIZE value")
                    )
                })?;
                if !(2..=MAX_LUT_SIZE).contains(&n) {
                    bail!(
                        "{}",
                        if is_en() {
                            format!("LUT_3D_SIZE {n} out of supported range (2..={MAX_LUT_SIZE})")
                        } else {
                            format!("LUT_3D_SIZE {n} 超出支持范围（2..={MAX_LUT_SIZE}）")
                        }
                    );
                }
                size = Some(n);
                table.reserve(n * n * n);
                continue;
            }
            if let Some(rest) = strip_keyword(code, "DOMAIN_MIN") {
                domain_min = parse_rgb_triplet(rest)?;
                continue;
            }
            if let Some(rest) = strip_keyword(code, "DOMAIN_MAX") {
                domain_max = parse_rgb_triplet(rest)?;
                continue;
            }
            // Skip other optional metadata keywords (e.g. LUT_3D_INPUT_RANGE)
            if code.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
                continue;
            }

            let max_entries =
                size.map_or(MAX_LUT_SIZE * MAX_LUT_SIZE * MAX_LUT_SIZE, |n| n * n * n);
            if table.len() >= max_entries {
                bail!(
                    "{}",
                    tr(
                        ".cube 数据行数超出声明尺寸上限",
                        ".cube entry count exceeds declared LUT size",
                    )
                );
            }
            table.push(parse_rgb_triplet(code)?);
        }

        let size = size.ok_or_else(|| {
            anyhow!(
                "{}",
                tr(
                    ".cube 文件缺少 LUT_3D_SIZE 声明",
                    ".cube file is missing LUT_3D_SIZE declaration",
                )
            )
        })?;
        let expected = size * size * size;
        if table.len() != expected {
            bail!(
                "{}",
                if is_en() {
                    format!(
                        ".cube entry count mismatch: expected {expected} ({size}^3), got {}",
                        table.len()
                    )
                } else {
                    format!(
                        ".cube 数据行数不匹配：期望 {expected}（{size}³），实际 {}",
                        table.len()
                    )
                }
            );
        }
        for c in 0..3 {
            let span = domain_max[c] - domain_min[c];
            if !span.is_finite() || span < 1e-6 {
                bail!(
                    "{}",
                    tr(
                        ".cube 文件的 DOMAIN_MIN 与 DOMAIN_MAX 范围无效",
                        "Invalid DOMAIN_MIN / DOMAIN_MAX range in .cube file",
                    )
                );
            }
        }

        Ok(Self::new_internal(
            title.unwrap_or_else(|| fallback_title.to_string()),
            None,
            true,
            None,
            size,
            domain_min,
            domain_max,
            table,
        ))
    }

    /// Loads a Hald CLUT PNG/TIFF image from disk, validating square `L^3 x L^3` header
    /// dimensions before allocating pixel buffers.
    pub fn from_hald_image_path(path: &Path, fallback_title: &str) -> Result<Self> {
        let reader = image::ImageReader::open(path)
            .with_context(|| {
                if is_en() {
                    format!("Failed to open Hald CLUT image: {}", path.display())
                } else {
                    format!("无法打开 Hald CLUT 图片: {}", path.display())
                }
            })?
            .with_guessed_format()
            .with_context(|| {
                if is_en() {
                    format!(
                        "Failed to detect Hald CLUT image format: {}",
                        path.display()
                    )
                } else {
                    format!("无法识别 Hald CLUT 图片格式: {}", path.display())
                }
            })?;
        let (w, h) = reader.into_dimensions().with_context(|| {
            if is_en() {
                format!("Failed to read Hald CLUT dimensions: {}", path.display())
            } else {
                format!("无法读取 Hald CLUT 图片尺寸: {}", path.display())
            }
        })?;
        validate_hald_dimensions(w, h)?;
        let dyn_img = image::open(path).with_context(|| {
            if is_en() {
                format!("Failed to decode Hald CLUT image: {}", path.display())
            } else {
                format!("无法解码 Hald CLUT 图片: {}", path.display())
            }
        })?;
        let rgba = dyn_img.to_rgba8();
        Self::from_hald_rgba(rgba.width(), rgba.height(), rgba.as_raw(), fallback_title)
    }

    /// Builds a `Lut3D` from an RGBA8 Hald CLUT image buffer.
    ///
    /// A Hald CLUT of level `L` has dimensions `L^3 × L^3` and represents an `N^3` 3D LUT where
    /// `N = L^2` (e.g., Hald 8 is `512 × 512` → `64^3`). Its row-major pixel order matches Adobe
    /// `.cube` (R fastest, then G, then B).
    pub fn from_hald_rgba(width: u32, height: u32, rgba: &[u8], title: &str) -> Result<Self> {
        let n = validate_hald_dimensions(width, height)?;
        let expected_pixels = n * n * n;
        if rgba.len() < expected_pixels * 4 {
            bail!(
                "{}",
                tr(
                    "Hald CLUT 像素数据不完整",
                    "Incomplete Hald CLUT pixel buffer"
                )
            );
        }

        let b2f = &*BYTE_TO_F32;
        let mut table = Vec::with_capacity(expected_pixels);
        for px in rgba[..expected_pixels * 4].as_chunks::<4>().0 {
            table.push([
                b2f[px[0] as usize],
                b2f[px[1] as usize],
                b2f[px[2] as usize],
            ]);
        }

        Ok(Self::new_internal(
            title.to_string(),
            None,
            false,
            None,
            n,
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
            table,
        ))
    }

    #[inline(always)]
    fn at(&self, r: usize, g: usize, b: usize) -> [f32; 3] {
        let n = self.size;
        self.table[(b * n + g) * n + r]
    }

    /// Evaluates the 3D LUT at `(r, g, b)` using exact 6-tetrahedra tetrahedral interpolation.
    #[inline]
    pub fn sample_tetrahedral(&self, r: f32, g: f32, b: f32) -> [f32; 3] {
        let last = self.size - 1;
        let max_idx = last as f32;
        let sr = ((r - self.domain_min[0]) * self.inv_domain_scale[0]).clamp(0.0, max_idx);
        let sg = ((g - self.domain_min[1]) * self.inv_domain_scale[1]).clamp(0.0, max_idx);
        let sb = ((b - self.domain_min[2]) * self.inv_domain_scale[2]).clamp(0.0, max_idx);

        // `sr/sg/sb` are clamped to `[0.0, max_idx]`, so `as usize` is exact truncation without CRT `floorf`.
        let r0 = (sr as usize).min(last);
        let g0 = (sg as usize).min(last);
        let b0 = (sb as usize).min(last);
        let r1 = (r0 + 1).min(last);
        let g1 = (g0 + 1).min(last);
        let b1 = (b0 + 1).min(last);

        let fr = sr - r0 as f32;
        let fg = sg - g0 as f32;
        let fb = sb - b0 as f32;

        let c000 = self.at(r0, g0, b0);
        let c111 = self.at(r1, g1, b1);

        let (c_a, c_b, wa, wb, wc) = if fr >= fg {
            if fg >= fb {
                // T1: fr >= fg >= fb
                (
                    self.at(r1, g0, b0),
                    self.at(r1, g1, b0),
                    fr - fg,
                    fg - fb,
                    fb,
                )
            } else if fr >= fb {
                // T2: fr >= fb > fg
                (
                    self.at(r1, g0, b0),
                    self.at(r1, g0, b1),
                    fr - fb,
                    fb - fg,
                    fg,
                )
            } else {
                // T3: fb > fr >= fg
                (
                    self.at(r0, g0, b1),
                    self.at(r1, g0, b1),
                    fb - fr,
                    fr - fg,
                    fg,
                )
            }
        } else if fb > fg {
            // T4: fb > fg > fr
            (
                self.at(r0, g0, b1),
                self.at(r0, g1, b1),
                fb - fg,
                fg - fr,
                fr,
            )
        } else if fb > fr {
            // T5: fg >= fb > fr
            (
                self.at(r0, g1, b0),
                self.at(r0, g1, b1),
                fg - fb,
                fb - fr,
                fr,
            )
        } else {
            // T6: fg > fr >= fb
            (
                self.at(r0, g1, b0),
                self.at(r1, g1, b0),
                fg - fr,
                fr - fb,
                fb,
            )
        };

        let w0 = 1.0 - (wa + wb + wc);
        [
            (c000[0] * w0 + c_a[0] * wa + c_b[0] * wb + c111[0] * wc).clamp(0.0, 1.0),
            (c000[1] * w0 + c_a[1] * wa + c_b[1] * wb + c111[1] * wc).clamp(0.0, 1.0),
            (c000[2] * w0 + c_a[2] * wa + c_b[2] * wb + c111[2] * wc).clamp(0.0, 1.0),
        ]
    }
}

fn validate_hald_dimensions(width: u32, height: u32) -> Result<usize> {
    if width != height || width == 0 {
        bail!(
            "{}",
            tr(
                "Hald CLUT 图片必须为正方形（如 512×512 或 64×64）",
                "Hald CLUT image must be square (e.g. 512×512 or 64×64)",
            )
        );
    }
    let mut level: Option<usize> = None;
    for l in 2usize..=11 {
        if l * l * l == width as usize {
            level = Some(l);
            break;
        }
    }
    let l = level.ok_or_else(|| {
        anyhow!(
            "{}",
            if is_en() {
                format!(
                    "Unsupported Hald CLUT dimensions {width}×{height} (expected L³×L³, e.g. 64, 125, 216, 343, 512)"
                )
            } else {
                format!(
                    "不支持的 Hald CLUT 尺寸 {width}×{height}（需为 L³×L³，如 64、125、216、343、512）"
                )
            }
        )
    })?;
    let n = l * l;
    if n > MAX_LUT_SIZE {
        bail!(
            "{}",
            if is_en() {
                format!("Hald CLUT level {l} ({n}^3) exceeds maximum supported size")
            } else {
                format!("Hald CLUT 级别 {l}（{n}³）超出最大支持尺寸")
            }
        );
    }
    Ok(n)
}

fn prune_temp_cube_dir(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, std::time::SystemTime)> = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("cube"))
        {
            let ts = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .unwrap_or(std::time::UNIX_EPOCH);
            files.push((p, ts));
        }
    }
    if files.len() <= MAX_TEMP_CUBE_FILES {
        return;
    }
    files.sort_unstable_by_key(|(_, ts)| *ts);
    let drop_n = files.len().saturating_sub(MAX_TEMP_CUBE_FILES / 2);
    for (p, _) in files.into_iter().take(drop_n) {
        let _ = std::fs::remove_file(p);
    }
}

fn strip_keyword<'a>(line: &'a str, kw: &str) -> Option<&'a str> {
    if line.len() < kw.len() || !line.is_char_boundary(kw.len()) {
        return None;
    }
    let (head, tail) = line.split_at(kw.len());
    if head.eq_ignore_ascii_case(kw) && tail.chars().next().is_some_and(char::is_whitespace) {
        Some(tail)
    } else {
        None
    }
}

fn parse_rgb_triplet(s: &str) -> Result<[f32; 3]> {
    let mut it = s.split_whitespace();
    let r: f32 = it
        .next()
        .ok_or_else(|| anyhow!("{}", tr("缺少 R 分量", "Missing R component")))?
        .parse()
        .map_err(|_| anyhow!("{}", tr("无效的浮点数值", "Invalid floating-point value")))?;
    let g: f32 = it
        .next()
        .ok_or_else(|| anyhow!("{}", tr("缺少 G 分量", "Missing G component")))?
        .parse()
        .map_err(|_| anyhow!("{}", tr("无效的浮点数值", "Invalid floating-point value")))?;
    let b: f32 = it
        .next()
        .ok_or_else(|| anyhow!("{}", tr("缺少 B 分量", "Missing B component")))?
        .parse()
        .map_err(|_| anyhow!("{}", tr("无效的浮点数值", "Invalid floating-point value")))?;
    if !r.is_finite() || !g.is_finite() || !b.is_finite() {
        bail!("{}", tr("LUT 中包含非有限数值", "Non-finite value in LUT"));
    }
    Ok([r, g, b])
}

/// Applies `lut` in-place to a BGRA8 pixel buffer (`[B, G, R, A]`) with blend `strength` (`0.0..=1.0`).
#[cfg(test)]
pub fn apply_lut_to_bgra_in_place(bgra: &mut [u8], lut: &Lut3D, strength: f32) {
    let s = strength.clamp(0.0, 1.0);
    if s <= 1e-4 {
        return;
    }
    let inv = 1.0 - s;
    let b2f = &*BYTE_TO_F32;
    for px in bgra.as_chunks_mut::<4>().0 {
        let b = b2f[px[0] as usize];
        let g = b2f[px[1] as usize];
        let r = b2f[px[2] as usize];
        let mapped = lut.sample_tetrahedral(r, g, b);
        let nr = r * inv + mapped[0] * s;
        let ng = g * inv + mapped[1] * s;
        let nb = b * inv + mapped[2] * s;
        px[0] = (nb * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        px[1] = (ng * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        px[2] = (nr * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
    }
}

/// Applies `lut` to a BGRA8 buffer and returns a new `Vec<u8>`.
/// When `split_before_ratio` is `Some(ratio)` (e.g. `0.5`), pixels to the left of `ratio * w`
/// remain untouched (Before), pixels to the right receive the LUT (After), and a crisp 2px vertical
/// divider marks the boundary.
#[cfg(test)]
pub fn apply_lut_to_bgra_copy(
    src_bgra: &[u8],
    w: u32,
    h: u32,
    lut: &Lut3D,
    strength: f32,
    split_before_ratio: Option<f32>,
) -> Option<Vec<u8>> {
    let wu = w as usize;
    let hu = h as usize;
    let expected = wu.checked_mul(hu)?.checked_mul(4)?;
    if expected == 0 || src_bgra.len() < expected {
        return None;
    }

    let mut out = src_bgra[..expected].to_vec();
    let s = strength.clamp(0.0, 1.0);
    if s <= 1e-4 {
        return Some(out);
    }

    match split_before_ratio {
        None => {
            apply_lut_to_bgra_in_place(&mut out, lut, s);
        }
        Some(ratio) => {
            let split_x = ((wu as f32) * ratio.clamp(0.0, 1.0)).round() as usize;
            let split_x = split_x.min(wu);
            let stride = wu * 4;
            for y in 0..hu {
                let row_start = y * stride;
                if split_x < wu {
                    let after_slice = &mut out[row_start + split_x * 4..row_start + stride];
                    apply_lut_to_bgra_in_place(after_slice, lut, s);
                }
                // Crisp 2px semi-bright vertical split line
                for dx in 0..2usize {
                    if let Some(x) = split_x.checked_sub(1).map(|v| v + dx)
                        && x < wu
                    {
                        let idx = row_start + x * 4;
                        out[idx] = ((out[idx] as u16 + 255 * 2) / 3) as u8;
                        out[idx + 1] = ((out[idx + 1] as u16 + 255 * 2) / 3) as u8;
                        out[idx + 2] = ((out[idx + 2] as u16 + 255 * 2) / 3) as u8;
                        out[idx + 3] = 255;
                    }
                }
            }
        }
    }

    Some(out)
}

/// Built-in 5-point tone curve presets (`[blacks, shadows, midtones, highlights, whites]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurvePreset {
    Linear,
    SoftS,
    HardS,
    MatteFade,
    HighKey,
}

impl CurvePreset {
    pub const ALL: [Self; 5] = [
        Self::Linear,
        Self::SoftS,
        Self::HardS,
        Self::MatteFade,
        Self::HighKey,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Linear => tr("线性", "Linear"),
            Self::SoftS => tr("柔和 S", "Soft S"),
            Self::HardS => tr("高反差", "Hard S"),
            Self::MatteFade => tr("胶片褪色", "Matte"),
            Self::HighKey => tr("通透提亮", "High Key"),
        }
    }

    pub fn points(self) -> [i32; 5] {
        match self {
            Self::Linear => [0, 0, 0, 0, 0],
            Self::SoftS => [0, -6, 0, 6, 0],
            Self::HardS => [-6, -14, 0, 14, 6],
            Self::MatteFade => [12, -3, 0, 4, -4],
            Self::HighKey => [4, 10, 10, 6, 0],
        }
    }
}

/// Quantifiable, reversible basic visual adjustments + 5-point monotone tone curve + sharpness.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ColorGrading {
    /// Exposure compensation in EV (`-2.0 ..= +2.0`).
    pub exposure: f32,
    /// Contrast (`-50 ..= +50`).
    pub contrast: i32,
    /// Highlights recovery / boost (`-50 ..= +50`).
    pub highlights: i32,
    /// Shadows lift / deepen (`-50 ..= +50`).
    pub shadows: i32,
    /// White-balance temperature: negative = cool, positive = warm (`-50 ..= +50`).
    pub temperature: i32,
    /// White-balance tint: negative = green, positive = magenta (`-50 ..= +50`).
    pub tint: i32,
    /// Vibrance: boosts muted colors while protecting skin/already-saturated tones (`-50 ..= +50`).
    pub vibrance: i32,
    /// Global saturation (`-50 ..= +50`).
    pub saturation: i32,
    /// Atmospheric dehaze (`-50 ..= +50`): positive removes haze via dark-channel prior,
    /// negative adds soft atmospheric mist.
    pub dehaze: i32,
    /// Luminance-only unsharp mask sharpening (`0 ..= 100`).
    pub sharpness: i32,
    /// 5-point tone curve offsets (`-30 ..= +30`) at X = `[0.0, 0.25, 0.50, 0.75, 1.0]`:
    /// `[blacks, shadows, midtones, highlights, whites]`.
    pub curve: [i32; 5],
}

impl ColorGrading {
    pub fn is_basic_identity(&self) -> bool {
        self.exposure.abs() < 1e-3
            && self.contrast == 0
            && self.highlights == 0
            && self.shadows == 0
            && self.temperature == 0
            && self.tint == 0
            && self.vibrance == 0
            && self.saturation == 0
            && self.dehaze == 0
            && self.sharpness == 0
    }

    pub fn is_curve_identity(&self) -> bool {
        self.curve == [0, 0, 0, 0, 0]
    }

    pub fn is_identity(&self) -> bool {
        self.is_basic_identity() && self.is_curve_identity()
    }

    pub fn reset_basic(&mut self) {
        self.exposure = 0.0;
        self.contrast = 0;
        self.highlights = 0;
        self.shadows = 0;
        self.temperature = 0;
        self.tint = 0;
        self.vibrance = 0;
        self.saturation = 0;
        self.dehaze = 0;
        self.sharpness = 0;
    }

    pub fn reset_curve(&mut self) {
        self.curve = [0, 0, 0, 0, 0];
    }

    pub fn active_count(&self) -> usize {
        let mut n = 0;
        if self.exposure.abs() >= 1e-3 {
            n += 1;
        }
        for v in [
            self.contrast,
            self.highlights,
            self.shadows,
            self.temperature,
            self.tint,
            self.vibrance,
            self.saturation,
            self.dehaze,
            self.sharpness,
        ] {
            if v != 0 {
                n += 1;
            }
        }
        if !self.is_curve_identity() {
            n += 1;
        }
        n
    }

    /// Returns the 5 tone curve Y anchor values in `[0.0, 1.0]` at X = `[0.0, 0.25, 0.50, 0.75, 1.0]`.
    pub fn curve_ys(&self) -> [f32; 5] {
        const BASE_X: [f32; 5] = [0.0, 0.25, 0.50, 0.75, 1.0];
        let mut ys = [0.0f32; 5];
        for i in 0..5 {
            // Each unit = 0.008 in [0, 1], so ±30 shifts up to ±0.24 cleanly.
            ys[i] = (BASE_X[i] + self.curve[i] as f32 * 0.008).clamp(0.0, 1.0);
        }
        // Keep anchor Y non-decreasing so Fritsch-Carlson spline is always strictly monotone.
        for i in 1..5 {
            if ys[i] < ys[i - 1] {
                ys[i] = ys[i - 1];
            }
        }
        ys
    }

    /// Evaluates the Fritsch-Carlson monotone cubic Hermite tone curve at `x` in `[0.0, 1.0]`.
    pub fn eval_curve(&self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        if self.is_curve_identity() {
            return x;
        }
        let ys = self.curve_ys();
        let h = 0.25f32;
        let mut d = [0.0f32; 4];
        for i in 0..4 {
            d[i] = (ys[i + 1] - ys[i]) / h;
        }
        let mut m = [0.0f32; 5];
        m[0] = d[0];
        m[4] = d[3];
        for i in 1..4 {
            if d[i - 1] * d[i] <= 0.0 {
                m[i] = 0.0;
            } else {
                m[i] = 0.5 * (d[i - 1] + d[i]);
            }
        }
        for i in 0..4 {
            if d[i].abs() < 1e-6 {
                m[i] = 0.0;
                m[i + 1] = 0.0;
            } else {
                let a = m[i] / d[i];
                let b = m[i + 1] / d[i];
                let s = a * a + b * b;
                if s > 9.0 {
                    let tau = 3.0 / s.sqrt();
                    m[i] = tau * a * d[i];
                    m[i + 1] = tau * b * d[i];
                }
            }
        }
        let seg = ((x * 4.0).floor() as usize).min(3);
        let x0 = seg as f32 * h;
        let t = ((x - x0) / h).clamp(0.0, 1.0);
        let t2 = t * t;
        let t3 = t2 * t;
        let h00 = 2.0 * t3 - 3.0 * t2 + 1.0;
        let h10 = t3 - 2.0 * t2 + t;
        let h01 = -2.0 * t3 + 3.0 * t2;
        let h11 = t3 - t2;
        (h00 * ys[seg] + h10 * h * m[seg] + h01 * ys[seg + 1] + h11 * h * m[seg + 1])
            .clamp(0.0, 1.0)
    }

    /// Precomputes a 256-entry 1D tone curve LUT for fast pixel lookup.
    pub fn build_curve_lut(&self) -> [f32; 256] {
        let mut lut = [0.0f32; 256];
        for (i, slot) in lut.iter_mut().enumerate() {
            *slot = self.eval_curve(i as f32 / 255.0);
        }
        lut
    }
}

#[inline]
fn sample_curve_lut(lut: &[f32; 256], v: f32) -> f32 {
    let f = v.clamp(0.0, 1.0) * 255.0;
    let i0 = (f as usize).min(255);
    let i1 = (i0 + 1).min(255);
    let frac = f - i0 as f32;
    lut[i0] + (lut[i1] - lut[i0]) * frac
}

/// Applies `ColorGrading` (basic light/color + 5-point tone curve + luminance sharpness) and an
/// optional `Lut3D` in one unified non-destructive pipeline on a BGRA8 buffer.
///
/// Order: Basic Light/Color -> Tone Curve -> 3D LUT -> Luminance Unsharp Mask.
/// When `split_x` is `Some(0.5)`, pixels left of the split stay untouched for live A/B comparison.
/// Returns the optimal worker count for CPU-bound pixel loops, avoiding thread-spawn
/// overhead on tiny images/thumbnails while scaling across cores on high-res photos & RAW.
fn grading_thread_count(total_pixels: usize) -> usize {
    if total_pixels < 65_536 {
        return 1;
    }
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 12)
}

/// Fast multi-threaded bilinear downsampler for interactive grading previews (`<= max_edge`).
/// Returns `None` when the image is already within `max_edge` or invalid.
pub fn downsample_bgra_fast(
    bgra: &[u8],
    width: u32,
    height: u32,
    max_edge: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    let w = width as usize;
    let h = height as usize;
    let max_e = max_edge as usize;
    if w == 0 || h == 0 || max_e == 0 || w.max(h) <= max_e {
        return None;
    }
    let expected = w.checked_mul(h)?.checked_mul(4)?;
    if bgra.len() < expected {
        return None;
    }

    let scale = max_e as f32 / w.max(h) as f32;
    let dw = ((w as f32 * scale).round() as usize).max(1);
    let dh = ((h as f32 * scale).round() as usize).max(1);
    let mut dst = vec![0u8; dw.checked_mul(dh)?.checked_mul(4)?];

    let x_ratio = if dw > 1 {
        (w - 1) as f32 / (dw - 1) as f32
    } else {
        0.0
    };
    let y_ratio = if dh > 1 {
        (h - 1) as f32 / (dh - 1) as f32
    } else {
        0.0
    };

    let threads = grading_thread_count(dw * dh);
    let dst_row_bytes = dw * 4;
    let band_rows = dh.div_ceil(threads).max(1);

    let process_band = |(band_idx, band): (usize, &mut [u8])| {
        let y_start = band_idx * band_rows;
        for (local_y, dst_row) in band.chunks_exact_mut(dst_row_bytes).enumerate() {
            let dy = y_start + local_y;
            let sy = dy as f32 * y_ratio;
            let y0 = (sy as usize).min(h - 1);
            let y1 = (y0 + 1).min(h - 1);
            let fy = sy - y0 as f32;
            let iy = 1.0 - fy;
            let row0 = y0 * w;
            let row1 = y1 * w;

            for dx in 0..dw {
                let sx = dx as f32 * x_ratio;
                let x0 = (sx as usize).min(w - 1);
                let x1 = (x0 + 1).min(w - 1);
                let fx = sx - x0 as f32;
                let ix = 1.0 - fx;

                let w00 = ix * iy;
                let w10 = fx * iy;
                let w01 = ix * fy;
                let w11 = fx * fy;

                let p00 = (row0 + x0) * 4;
                let p10 = (row0 + x1) * 4;
                let p01 = (row1 + x0) * 4;
                let p11 = (row1 + x1) * 4;
                let dp = dx * 4;

                for c in 0..4 {
                    let v = bgra[p00 + c] as f32 * w00
                        + bgra[p10 + c] as f32 * w10
                        + bgra[p01 + c] as f32 * w01
                        + bgra[p11 + c] as f32 * w11;
                    dst_row[dp + c] = (v + 0.5) as u8;
                }
            }
        }
    };

    if threads <= 1 {
        dst.chunks_mut(band_rows * dst_row_bytes)
            .enumerate()
            .for_each(process_band);
    } else {
        dst.par_chunks_mut(band_rows * dst_row_bytes)
            .enumerate()
            .for_each(process_band);
    }

    Some((dw as u32, dh as u32, dst))
}

pub fn apply_grading_and_lut_to_bgra_copy(
    bgra: &[u8],
    width: u32,
    height: u32,
    grading: &ColorGrading,
    lut: Option<&Lut3D>,
    lut_strength: f32,
    split_x: Option<f32>,
) -> Option<Vec<u8>> {
    apply_grading_and_lut_to_bgra_copy_cancellable(
        bgra,
        width,
        height,
        grading,
        lut,
        lut_strength,
        split_x,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn apply_grading_and_lut_to_bgra_copy_cancellable(
    bgra: &[u8],
    width: u32,
    height: u32,
    grading: &ColorGrading,
    lut: Option<&Lut3D>,
    lut_strength: f32,
    split_x: Option<f32>,
    cancel: Option<(&AtomicU64, u64)>,
) -> Option<Vec<u8>> {
    let is_cancelled =
        || cancel.is_some_and(|(atom, expected)| atom.load(Ordering::Relaxed) != expected);
    if is_cancelled() {
        return None;
    }
    let w = width as usize;
    let h = height as usize;
    let expected = w.checked_mul(h)?.checked_mul(4)?;
    if expected == 0 || bgra.len() < expected {
        return None;
    }
    let lut_active = lut.filter(|_| lut_strength > 1e-4);
    let s = lut_strength.clamp(0.0, 1.0);
    let has_dehaze = grading.dehaze != 0;
    let has_basic = grading.exposure.abs() >= 1e-3
        || grading.contrast != 0
        || grading.highlights != 0
        || grading.shadows != 0
        || grading.temperature != 0
        || grading.tint != 0
        || grading.vibrance != 0
        || grading.saturation != 0;
    let has_curve = !grading.is_curve_identity();
    let has_sharp = grading.sharpness > 0;
    if !has_dehaze && !has_basic && !has_curve && !has_sharp && lut_active.is_none() {
        return Some(bgra[..expected].to_vec());
    }

    let mut out = bgra[..expected].to_vec();
    let b2f = &*BYTE_TO_F32;
    let curve_lut = has_curve.then(|| grading.build_curve_lut());

    // Precompute 256-entry exposure lookup table (eliminates 3x per-pixel `sqrtf` + division).
    let exp_mult = if grading.exposure.abs() >= 1e-3 {
        2.0f32.powf(grading.exposure.clamp(-2.0, 2.0))
    } else {
        1.0
    };
    let has_exp = (exp_mult - 1.0).abs() > 1e-4;
    let input_lut: [f32; 256] = if has_exp {
        let mut t = [0.0f32; 256];
        for (i, slot) in t.iter_mut().enumerate() {
            let v = b2f[i];
            let lin = v * v * exp_mult;
            let rolled = if lin > 0.85 {
                0.85 + (lin - 0.85) / (1.0 + (lin - 0.85) * 1.8)
            } else {
                lin
            };
            *slot = rolled.clamp(0.0, 1.0).sqrt();
        }
        t
    } else {
        *b2f
    };

    let has_hi_sh = grading.highlights != 0 || grading.shadows != 0;
    let has_contrast = grading.contrast != 0;
    let has_wb = grading.temperature != 0 || grading.tint != 0;
    let has_sat_vib = grading.vibrance != 0 || grading.saturation != 0;
    let contrast_amt = grading.contrast as f32 / 50.0; // -1..+1
    let hi_amt = grading.highlights as f32 / 50.0 * 0.35;
    let sh_amt = grading.shadows as f32 / 50.0 * 0.35;
    let temp_amt = grading.temperature as f32 / 50.0 * 0.14;
    let tint_amt = grading.tint as f32 / 50.0 * 0.10;
    let sat_factor = (1.0 + grading.saturation as f32 / 50.0 * 0.85).max(0.0);
    let vib_amt = grading.vibrance as f32 / 50.0 * 0.65;

    let split_col = split_x.map(|frac| ((w as f32 * frac.clamp(0.0, 1.0)).round() as usize).min(w));
    let start_col = split_col.unwrap_or(0);

    // 0. Resolution-independent Dark-Channel Prior Dehaze (positive = clear haze, negative = mist)
    if has_dehaze
        && w >= 2
        && h >= 2
        && !apply_dehaze_to_bgra(&mut out, w, h, grading.dehaze, start_col, cancel)
    {
        return None;
    }
    if is_cancelled() {
        return None;
    }

    let process_pixel = |px: &mut [u8]| {
        let mut r = input_lut[px[2] as usize];
        let mut g = input_lut[px[1] as usize];
        let mut b = input_lut[px[0] as usize];

        if has_basic {
            // 2. Highlights & Shadows (luma-weighted smooth masks)
            if has_hi_sh {
                let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                let hi_mask = y * y;
                let sh_mask = (1.0 - y) * (1.0 - y);
                let delta = hi_mask * hi_amt + sh_mask * sh_amt;
                r = (r + delta).clamp(0.0, 1.0);
                g = (g + delta).clamp(0.0, 1.0);
                b = (b + delta).clamp(0.0, 1.0);
            }

            // 3. Contrast (smooth S-curve around 0.5)
            if has_contrast {
                let apply_c = |v: f32| -> f32 {
                    if contrast_amt > 0.0 {
                        let s_val = v * v * (3.0 - 2.0 * v);
                        (v + (s_val - v) * (contrast_amt * 0.85)).clamp(0.0, 1.0)
                    } else {
                        let flat = 0.5 + (v - 0.5) * (1.0 + contrast_amt * 0.65);
                        flat.clamp(0.0, 1.0)
                    }
                };
                r = apply_c(r);
                g = apply_c(g);
                b = apply_c(b);
            }

            // 4. Temperature & Tint
            if has_wb {
                r = (r + temp_amt + tint_amt * 0.5).clamp(0.0, 1.0);
                g = (g - tint_amt * 0.7).clamp(0.0, 1.0);
                b = (b - temp_amt + tint_amt * 0.5).clamp(0.0, 1.0);
            }

            // 5. Vibrance (protects already-saturated colors) & Saturation
            if has_sat_vib {
                let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                let max_c = r.max(g).max(b);
                let min_c = r.min(g).min(b);
                let chroma = max_c - min_c;
                let vib_scale = 1.0 + vib_amt * (1.0 - chroma);
                let total_sat = (sat_factor * vib_scale).max(0.0);
                r = (y + (r - y) * total_sat).clamp(0.0, 1.0);
                g = (y + (g - y) * total_sat).clamp(0.0, 1.0);
                b = (y + (b - y) * total_sat).clamp(0.0, 1.0);
            }
        }

        // 6. Tone Curve (monotone cubic spline)
        if let Some(clut) = &curve_lut {
            r = sample_curve_lut(clut, r);
            g = sample_curve_lut(clut, g);
            b = sample_curve_lut(clut, b);
        }

        // 7. 3D LUT (tetrahedral interpolation)
        if let Some(lut) = lut_active {
            let mapped = lut.sample_tetrahedral(r, g, b);
            if s >= 0.999 {
                r = mapped[0];
                g = mapped[1];
                b = mapped[2];
            } else {
                r += (mapped[0] - r) * s;
                g += (mapped[1] - g) * s;
                b += (mapped[2] - b) * s;
            }
        }

        px[2] = (r * 255.0 + 0.5) as u8;
        px[1] = (g * 255.0 + 0.5) as u8;
        px[0] = (b * 255.0 + 0.5) as u8;
    };

    let threads = grading_thread_count(w * h);
    let row_bytes = w * 4;

    if has_basic || has_curve || lut_active.is_some() {
        let band_rows = (h.div_ceil(threads * 4)).clamp(16, 128);
        let run_band = |band: &mut [u8]| {
            if is_cancelled() {
                return;
            }
            if start_col == 0 {
                for px in band.as_chunks_mut::<4>().0 {
                    process_pixel(px);
                }
            } else {
                for row in band.chunks_exact_mut(row_bytes) {
                    if let Some(after) = row.get_mut(start_col * 4..) {
                        for px in after.as_chunks_mut::<4>().0 {
                            process_pixel(px);
                        }
                    }
                }
            }
        };
        if threads <= 1 {
            out.chunks_mut(band_rows * row_bytes).for_each(run_band);
        } else {
            out.par_chunks_mut(band_rows * row_bytes).for_each(run_band);
        }
        if is_cancelled() {
            return None;
        }
    }

    // 8. Luminance-only 3x3 Unsharp Mask (no color fringing) via persistent rayon pool
    if has_sharp && w >= 3 && h >= 3 {
        let amount = (grading.sharpness as f32 / 100.0) * 1.4;
        let mut luma = vec![0.0f32; w * h];
        let band_rows = (h.div_ceil(threads * 4)).clamp(16, 128);
        if threads <= 1 {
            for (dst, px) in luma.iter_mut().zip(out.as_chunks::<4>().0) {
                *dst = 0.2126 * px[2] as f32 + 0.7152 * px[1] as f32 + 0.0722 * px[0] as f32;
            }
        } else {
            out.par_chunks(band_rows * row_bytes)
                .zip(luma.par_chunks_mut(band_rows * w))
                .for_each(|(px_band, luma_band)| {
                    if is_cancelled() {
                        return;
                    }
                    for (dst, px) in luma_band.iter_mut().zip(px_band.as_chunks::<4>().0) {
                        *dst =
                            0.2126 * px[2] as f32 + 0.7152 * px[1] as f32 + 0.0722 * px[0] as f32;
                    }
                });
        }
        if is_cancelled() {
            return None;
        }

        let x_start = start_col.max(1);
        let x_end = w - 1;
        let luma_ref: &[f32] = &luma;
        let inner_rows = h - 2;
        let inner_slice = &mut out[row_bytes..(h - 1) * row_bytes];
        let sharp_band_rows = (inner_rows.div_ceil(threads * 4)).clamp(16, 128);
        let run_sharp = |(band_idx, band): (usize, &mut [u8])| {
            if is_cancelled() {
                return;
            }
            let y_base = 1 + band_idx * sharp_band_rows;
            for (local_y, row_slice) in band.chunks_exact_mut(row_bytes).enumerate() {
                let y = y_base + local_y;
                let row_off = y * w;
                for x in x_start..x_end {
                    let idx = row_off + x;
                    let blur = (luma_ref[idx - w - 1]
                        + 2.0 * luma_ref[idx - w]
                        + luma_ref[idx - w + 1]
                        + 2.0 * luma_ref[idx - 1]
                        + 4.0 * luma_ref[idx]
                        + 2.0 * luma_ref[idx + 1]
                        + luma_ref[idx + w - 1]
                        + 2.0 * luma_ref[idx + w]
                        + luma_ref[idx + w + 1])
                        * (1.0 / 16.0);
                    let delta = (luma_ref[idx] - blur) * amount;
                    if delta.abs() > 0.25 {
                        let p_off = x * 4;
                        row_slice[p_off] =
                            (row_slice[p_off] as f32 + delta).clamp(0.0, 255.0) as u8;
                        row_slice[p_off + 1] =
                            (row_slice[p_off + 1] as f32 + delta).clamp(0.0, 255.0) as u8;
                        row_slice[p_off + 2] =
                            (row_slice[p_off + 2] as f32 + delta).clamp(0.0, 255.0) as u8;
                    }
                }
            }
        };
        if threads <= 1 || inner_rows < 32 {
            inner_slice
                .chunks_mut(sharp_band_rows * row_bytes)
                .enumerate()
                .for_each(run_sharp);
        } else {
            inner_slice
                .par_chunks_mut(sharp_band_rows * row_bytes)
                .enumerate()
                .for_each(run_sharp);
        }
        if is_cancelled() {
            return None;
        }
    }

    // Draw subtle 2px split divider when in split-compare mode
    if let Some(col) = split_col {
        let row_bytes = w * 4;
        for row in out.chunks_exact_mut(row_bytes) {
            for dx in 0..2usize {
                let cx = col.saturating_sub(1) + dx;
                if cx < w {
                    let p = cx * 4;
                    row[p] = 255;
                    row[p + 1] = 255;
                    row[p + 2] = 255;
                    row[p + 3] = 220;
                }
            }
        }
    }

    Some(out)
}

/// Estimates quantifiable `(temperature, tint)` white-balance corrections (`-45..=45`)
/// from a BGRA8 image buffer by combining neutral-weighted pixel statistics with
/// Shades-of-Gray (p=4) fallback, resisting single-color dominant scenes (sky/foliage).
pub fn estimate_auto_white_balance(bgra: &[u8], width: u32, height: u32) -> (i32, i32) {
    let total_px = (width as usize).saturating_mul(height as usize);
    if total_px == 0 || bgra.len() < total_px * 4 {
        return (0, 0);
    }
    let stride = (total_px / 65_536).max(1);
    let b2f = &*BYTE_TO_F32;

    let mut neut_w = 0.0f64;
    let mut neut_r = 0.0f64;
    let mut neut_g = 0.0f64;
    let mut neut_b = 0.0f64;

    let mut sog_r = 0.0f64;
    let mut sog_g = 0.0f64;
    let mut sog_b = 0.0f64;
    let mut sog_n = 0u64;

    let pixels = bgra.as_chunks::<4>().0;
    for px in pixels.iter().take(total_px).step_by(stride) {
        if px[3] < 16 {
            continue;
        }
        let r = b2f[px[2] as usize] as f64;
        let g = b2f[px[1] as usize] as f64;
        let b = b2f[px[0] as usize] as f64;
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        if !(0.08..=0.95).contains(&y) {
            continue;
        }
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let chroma = max_c - min_c;

        // Shades-of-Gray (p = 4) accumulator across valid mid/bright tones
        let r2 = r * r;
        let g2 = g * g;
        let b2 = b * b;
        sog_r += r2 * r2;
        sog_g += g2 * g2;
        sog_b += b2 * b2;
        sog_n += 1;

        // Neutral-biased sample: favors near-neutral grays/highlights/skins while ignoring vivid primaries
        if chroma < 0.38 {
            let w = (1.0 - chroma / 0.38).powi(2) * (0.4 + 0.6 * y);
            neut_w += w;
            neut_r += r * w;
            neut_g += g * w;
            neut_b += b * w;
        }
    }

    if sog_n == 0 {
        return (0, 0);
    }

    let (est_r, est_g, est_b) = if neut_w > (sog_n as f64) * 0.03 {
        let nr = neut_r / neut_w;
        let ng = neut_g / neut_w;
        let nb = neut_b / neut_w;
        let sr = (sog_r / sog_n as f64).powf(0.25);
        let sg = (sog_g / sog_n as f64).powf(0.25);
        let sb = (sog_b / sog_n as f64).powf(0.25);
        // Blend 75% neutral-weighted estimate + 25% Shades-of-Gray for stability
        (
            nr * 0.75 + sr * 0.25,
            ng * 0.75 + sg * 0.25,
            nb * 0.75 + sb * 0.25,
        )
    } else {
        (
            (sog_r / sog_n as f64).powf(0.25),
            (sog_g / sog_n as f64).powf(0.25),
            (sog_b / sog_n as f64).powf(0.25),
        )
    };

    // Match the exact inverse of `apply_grading_and_lut_to_bgra_copy`:
    //   r' = r + temp_amt + 0.5 * tint_amt  (temp_amt = temp / 50 * 0.14)
    //   g' = g - 0.7 * tint_amt             (tint_amt = tint / 50 * 0.10)
    //   b' = b - temp_amt + 0.5 * tint_amt
    // Notice r' - b' = (r - b) + 2 * temp_amt => temp_amt = -(r - b) / 2
    // And g' - (r'+b')/2 = (g - (r+b)/2) - 1.2 * tint_amt => tint_amt = (g - (r+b)/2) / 1.2
    let rb_diff = (est_r - est_b) as f32;
    let gm_diff = (est_g - 0.5 * (est_r + est_b)) as f32;

    // Gentle damping (0.78) avoids over-neutralizing intentional golden-hour / sunset warmth
    let raw_temp = (-0.5 * rb_diff / 0.14) * 50.0 * 0.78;
    let raw_tint = (gm_diff / 1.2 / 0.10) * 50.0 * 0.78;

    let temp = if raw_temp.abs() < 2.0 {
        0
    } else {
        (raw_temp.round() as i32).clamp(-45, 45)
    };
    let tint = if raw_tint.abs() < 2.0 {
        0
    } else {
        (raw_tint.round() as i32).clamp(-45, 45)
    };
    (temp, tint)
}

/// Estimates a full one-click Auto Color & Auto Tone `ColorGrading` preset (Photoshop Auto Color +
/// Lightroom Auto style) from a BGRA8 image buffer, populating transparent, tweakable parameters.
pub fn estimate_auto_color(bgra: &[u8], width: u32, height: u32) -> ColorGrading {
    let total_px = (width as usize).saturating_mul(height as usize);
    if total_px == 0 || bgra.len() < total_px * 4 {
        return ColorGrading::default();
    }
    let (temperature, tint) = estimate_auto_white_balance(bgra, width, height);

    let stride = (total_px / 65_536).max(1);
    let b2f = &*BYTE_TO_F32;
    let mut hist = [0u64; 256];
    let mut n = 0u64;
    let mut chroma_sum = 0.0f64;

    for px in bgra
        .as_chunks::<4>()
        .0
        .iter()
        .take(total_px)
        .step_by(stride)
    {
        if px[3] < 16 {
            continue;
        }
        let r = b2f[px[2] as usize];
        let g = b2f[px[1] as usize];
        let b = b2f[px[0] as usize];
        let y = (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0);
        hist[(y * 255.0 + 0.5) as usize] += 1;
        chroma_sum += (r.max(g).max(b) - r.min(g).min(b)) as f64;
        n += 1;
    }
    if n == 0 {
        return ColorGrading {
            temperature,
            tint,
            ..Default::default()
        };
    }

    let pct = |q: f64| -> f32 {
        let target = ((n as f64) * q).round() as u64;
        let mut acc = 0u64;
        for (i, &c) in hist.iter().enumerate() {
            acc += c;
            if acc >= target {
                return i as f32 / 255.0;
            }
        }
        1.0
    };

    let p01 = pct(0.01);
    let p05 = pct(0.05);
    let p50 = pct(0.50);
    let p95 = pct(0.95);
    let p99 = pct(0.99);
    let mean_chroma = (chroma_sum / n as f64) as f32;

    // 1. Exposure: gently bring median luminance toward balanced midtone (~0.46)
    let mut exposure = 0.0f32;
    if p50 > 0.04 && (p50 - 0.46).abs() > 0.06 {
        // In gamma-2.2 space, doubling exposure scales luma by ~sqrt(2) ≈ 1.414
        let ideal_ev = (0.46 / p50).log2() * 1.15;
        // Clamp & dampen so moody/high-key photos keep their character
        let damped = (ideal_ev * 0.65).clamp(-1.2, 1.2);
        exposure = (damped * 10.0).round() / 10.0;
    }

    // 2. Highlights & Shadows recovery
    let highlights = if p99 > 0.94 && p95 > 0.82 {
        -(((p95 - 0.78) * 140.0).round() as i32).clamp(10, 35)
    } else if p99 < 0.82 {
        (((0.86 - p99) * 80.0).round() as i32).clamp(5, 20)
    } else {
        0
    };

    let shadows = if p05 < 0.10 && p50 < 0.44 {
        (((0.14 - p05) * 200.0).round() as i32).clamp(10, 35)
    } else {
        0
    };

    // 3. Contrast & Black/White anchor points
    let span = (p95 - p05).max(0.01);
    let contrast = if span < 0.65 {
        (((0.68 - span) * 70.0).round() as i32).clamp(5, 25)
    } else {
        0
    };

    let mut curve = [0i32; 5];
    if p01 > 0.055 {
        curve[0] = -(((p01 - 0.03) / 0.008 * 0.7).round() as i32).clamp(3, 12);
    }
    if p99 < 0.88 {
        curve[4] = (((0.92 - p99) / 0.008 * 0.5).round() as i32).clamp(3, 9);
    }

    // 4. Gentle skin-safe Vibrance boost for flat/muted images
    let vibrance = if mean_chroma < 0.17 {
        (((0.20 - mean_chroma) * 110.0).round() as i32).clamp(5, 18)
    } else {
        0
    };

    ColorGrading {
        exposure,
        contrast,
        highlights,
        shadows,
        temperature,
        tint,
        vibrance,
        saturation: 0,
        dehaze: 0,
        sharpness: 0,
        curve,
    }
}

/// Resolution-independent Dark-Channel Prior dehaze (`dehaze` in `-50..=50`).
/// Computes block-averaged dark channel & atmospheric light on a compact grid (<= 192px long edge)
/// ignoring transparent pixels so 1600px interactive proxy and full-resolution Stage 2 match
/// consistently without visible shifts, using persistent `rayon` workers and cancellation checks.
fn apply_dehaze_to_bgra(
    out: &mut [u8],
    w: usize,
    h: usize,
    dehaze: i32,
    start_col: usize,
    cancel: Option<(&AtomicU64, u64)>,
) -> bool {
    let is_cancelled =
        || cancel.is_some_and(|(atom, expected)| atom.load(Ordering::Relaxed) != expected);
    if is_cancelled() {
        return false;
    }
    let b2f = &*BYTE_TO_F32;
    let long_edge = w.max(h);
    let scale = if long_edge > 192 {
        192.0 / long_edge as f32
    } else {
        1.0
    };
    let gw = ((w as f32 * scale).round() as usize).max(1);
    let gh = ((h as f32 * scale).round() as usize).max(1);
    let g_len = gw * gh;

    let mut dark = vec![0.0f32; g_len];
    let mut grid_rgb = vec![[0.0f32; 3]; g_len];
    let mut opaque_indices = Vec::with_capacity(g_len);

    // Block-averaged 2x2 sub-cell sampling keeps 1600px proxy & 6000px full-res consistent
    // and filters out transparent background pixels from distorting airlight.
    for gy in 0..gh {
        let y0 = (gy * h) / gh;
        let y1 = (((gy + 1) * h) / gh).max(y0 + 1).min(h);
        let ym = (y0 + y1 - 1) / 2;
        let ys = [y0, ym];
        for gx in 0..gw {
            let x0 = (gx * w) / gw;
            let x1 = (((gx + 1) * w) / gw).max(x0 + 1).min(w);
            let xm = (x0 + x1 - 1) / 2;
            let xs = [x0, xm];
            let mut sr = 0.0f32;
            let mut sg = 0.0f32;
            let mut sb = 0.0f32;
            let mut cnt = 0u32;
            for &sy in &ys {
                let row_off = sy * w;
                for &sx in &xs {
                    let p = (row_off + sx) * 4;
                    if out[p + 3] >= 16 {
                        sr += b2f[out[p + 2] as usize];
                        sg += b2f[out[p + 1] as usize];
                        sb += b2f[out[p] as usize];
                        cnt += 1;
                    }
                }
            }
            let idx = gy * gw + gx;
            if cnt > 0 {
                let inv = 1.0 / cnt as f32;
                let r = sr * inv;
                let g = sg * inv;
                let b = sb * inv;
                dark[idx] = r.min(g).min(b);
                grid_rgb[idx] = [r, g, b];
                opaque_indices.push(idx);
            }
        }
    }

    if opaque_indices.is_empty() {
        return true;
    }

    // Estimate atmospheric light A from the brightest 0.5% opaque dark-channel cells
    let o_len = opaque_indices.len();
    let top_k = ((o_len as f32 * 0.005).ceil() as usize).clamp(1, o_len);
    opaque_indices.select_nth_unstable_by(o_len - top_k, |&a, &b| dark[a].total_cmp(&dark[b]));
    let mut ar = 0.0f32;
    let mut ag = 0.0f32;
    let mut ab = 0.0f32;
    for &idx in &opaque_indices[o_len - top_k..] {
        ar += grid_rgb[idx][0];
        ag += grid_rgb[idx][1];
        ab += grid_rgb[idx][2];
    }
    let inv_k = 1.0 / top_k as f32;
    let air_r = (ar * inv_k).clamp(0.72, 0.99);
    let air_g = (ag * inv_k).clamp(0.72, 0.99);
    let air_b = (ab * inv_k).clamp(0.72, 0.99);

    // 2-pass separable box blur on dark channel for smooth, halo-free transmission
    let radius = (gw.min(gh) / 24).clamp(1, 8);
    let mut tmp = vec![0.0f32; g_len];
    let mut smooth = dark;
    for _ in 0..2 {
        // Horizontal pass
        for y in 0..gh {
            let row = y * gw;
            for x in 0..gw {
                let x0 = x.saturating_sub(radius);
                let x1 = (x + radius).min(gw - 1);
                let mut sum = 0.0f32;
                for xx in x0..=x1 {
                    sum += smooth[row + xx];
                }
                tmp[row + x] = sum / (x1 - x0 + 1) as f32;
            }
        }
        // Vertical pass
        for y in 0..gh {
            let y0 = y.saturating_sub(radius);
            let y1 = (y + radius).min(gh - 1);
            let denom = (y1 - y0 + 1) as f32;
            for x in 0..gw {
                let mut sum = 0.0f32;
                for yy in y0..=y1 {
                    sum += tmp[yy * gw + x];
                }
                smooth[y * gw + x] = sum / denom;
            }
        }
    }

    let max_gx = gw.saturating_sub(1);
    let max_gy = gh.saturating_sub(1);
    let max_gx_f = max_gx as f32;
    let max_gy_f = max_gy as f32;
    let sample_smooth = |u: f32, v: f32| -> f32 {
        let fx = (u * max_gx_f).clamp(0.0, max_gx_f);
        let fy = (v * max_gy_f).clamp(0.0, max_gy_f);
        let x0 = (fx as usize).min(max_gx);
        let y0 = (fy as usize).min(max_gy);
        let x1 = (x0 + 1).min(max_gx);
        let y1 = (y0 + 1).min(max_gy);
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;
        let a00 = smooth[y0 * gw + x0];
        let a10 = smooth[y0 * gw + x1];
        let a01 = smooth[y1 * gw + x0];
        let a11 = smooth[y1 * gw + x1];
        let top = a00 + (a10 - a00) * tx;
        let bot = a01 + (a11 - a01) * tx;
        top + (bot - top) * ty
    };

    let inv_w = 1.0 / (w.saturating_sub(1)).max(1) as f32;
    let inv_h = 1.0 / (h.saturating_sub(1)).max(1) as f32;
    let row_bytes = w * 4;
    let threads = grading_thread_count(w * h);
    let band_rows = (h.div_ceil(threads * 4)).clamp(16, 128);
    let sample_ref = &sample_smooth;

    let process_row = |y: usize, row_slice: &mut [u8]| {
        let v = y as f32 * inv_h;
        if dehaze > 0 {
            let strength = (dehaze as f32 / 50.0).clamp(0.0, 1.0);
            let omega = 0.78 * strength;
            for x in start_col..w {
                let p = x * 4;
                if row_slice[p + 3] < 16 {
                    continue;
                }
                let u = x as f32 * inv_w;
                let d = sample_ref(u, v);
                let t = (1.0 - omega * d).clamp(0.28, 1.0);
                let inv_t = 1.0 / t;
                let r0 = b2f[row_slice[p + 2] as usize];
                let g0 = b2f[row_slice[p + 1] as usize];
                let b0 = b2f[row_slice[p] as usize];
                let mut r = ((r0 - air_r) * inv_t + air_r).clamp(0.0, 1.0);
                let mut g = ((g0 - air_g) * inv_t + air_g).clamp(0.0, 1.0);
                let mut b = ((b0 - air_b) * inv_t + air_b).clamp(0.0, 1.0);
                // Soft highlight protection to prevent harsh cloud clipping
                let max_c = r0.max(g0).max(b0);
                if max_c > 0.90 {
                    let blend = ((max_c - 0.90) / 0.10).clamp(0.0, 1.0) * 0.45;
                    r += (r0 - r) * blend;
                    g += (g0 - g) * blend;
                    b += (b0 - b) * blend;
                }
                row_slice[p + 2] = (r * 255.0 + 0.5) as u8;
                row_slice[p + 1] = (g * 255.0 + 0.5) as u8;
                row_slice[p] = (b * 255.0 + 0.5) as u8;
            }
        } else {
            let strength = ((-dehaze) as f32 / 50.0).clamp(0.0, 1.0);
            for x in start_col..w {
                let p = x * 4;
                if row_slice[p + 3] < 16 {
                    continue;
                }
                let u = x as f32 * inv_w;
                let d = sample_ref(u, v);
                let alpha = (strength * 0.45 * (0.55 + 0.45 * d)).clamp(0.0, 0.55);
                let r0 = b2f[row_slice[p + 2] as usize];
                let g0 = b2f[row_slice[p + 1] as usize];
                let b0 = b2f[row_slice[p] as usize];
                let r = (r0 + (air_r - r0) * alpha).clamp(0.0, 1.0);
                let g = (g0 + (air_g - g0) * alpha).clamp(0.0, 1.0);
                let b = (b0 + (air_b - b0) * alpha).clamp(0.0, 1.0);
                row_slice[p + 2] = (r * 255.0 + 0.5) as u8;
                row_slice[p + 1] = (g * 255.0 + 0.5) as u8;
                row_slice[p] = (b * 255.0 + 0.5) as u8;
            }
        }
    };

    let run_band = |(band_idx, band): (usize, &mut [u8])| {
        if is_cancelled() {
            return;
        }
        let y_base = band_idx * band_rows;
        for (local_y, row_slice) in band.chunks_exact_mut(row_bytes).enumerate() {
            process_row(y_base + local_y, row_slice);
        }
    };

    if threads <= 1 {
        out.chunks_mut(band_rows * row_bytes)
            .enumerate()
            .for_each(run_band);
    } else {
        out.par_chunks_mut(band_rows * row_bytes)
            .enumerate()
            .for_each(run_band);
    }
    !is_cancelled()
}

/// Click-to-neutralize white balance eyedropper (LightCraft / Lightroom style).
/// Samples a 5x5 neighborhood around `(px_x, px_y)` on a clean BGRA8 buffer and returns
/// `(temperature, tint, sampled_rgb)` so that the sampled neutral patch becomes `R ≈ G ≈ B`.
pub fn estimate_wb_from_point(
    bgra: &[u8],
    width: u32,
    height: u32,
    px_x: u32,
    px_y: u32,
) -> Option<(i32, i32, [u8; 3])> {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || bgra.len() < w.checked_mul(h)?.checked_mul(4)? {
        return None;
    }
    let cx = (px_x as usize).min(w - 1);
    let cy = (px_y as usize).min(h - 1);
    let x0 = cx.saturating_sub(2);
    let x1 = (cx + 2).min(w - 1);
    let y0 = cy.saturating_sub(2);
    let y1 = (cy + 2).min(h - 1);

    let b2f = &*BYTE_TO_F32;
    let mut r_sum = 0.0f64;
    let mut g_sum = 0.0f64;
    let mut b_sum = 0.0f64;
    let mut count = 0u64;

    for y in y0..=y1 {
        let row = y * w;
        for x in x0..=x1 {
            let p = (row + x) * 4;
            r_sum += b2f[bgra[p + 2] as usize] as f64;
            g_sum += b2f[bgra[p + 1] as usize] as f64;
            b_sum += b2f[bgra[p] as usize] as f64;
            count += 1;
        }
    }
    if count == 0 {
        return None;
    }

    let r = (r_sum / count as f64) as f32;
    let g = (g_sum / count as f64) as f32;
    let b = (b_sum / count as f64) as f32;

    // Exact inverse of `apply_grading_and_lut_to_bgra_copy` white-balance transform
    let rb_diff = r - b;
    let gm_diff = g - 0.5 * (r + b);
    let temp = ((-0.5 * rb_diff / 0.14) * 50.0).round().clamp(-50.0, 50.0) as i32;
    let tint = ((gm_diff / 1.2 / 0.10) * 50.0).round().clamp(-50.0, 50.0) as i32;

    let rgb = [
        (r * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
        (g * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
        (b * 255.0 + 0.5).clamp(0.0, 255.0) as u8,
    ];
    Some((temp, tint, rgb))
}

/// Applies `ColorGrading` + optional `Lut3D` to a specific frame of a GPUI `RenderImage`
/// for full-resolution export.
pub fn apply_grading_and_lut_to_render_image(
    src: &RenderImage,
    frame_idx: usize,
    grading: &ColorGrading,
    lut: Option<&Lut3D>,
    strength: f32,
) -> Option<Arc<RenderImage>> {
    let size = src.size(frame_idx);
    let w = size.width.0.max(0) as u32;
    let h = size.height.0.max(0) as u32;
    let bytes = src.as_bytes(frame_idx)?;
    let out = apply_grading_and_lut_to_bgra_copy(bytes, w, h, grading, lut, strength, None)?;
    let img = RgbaImage::from_raw(w, h, out)?;
    Some(Arc::new(RenderImage::new(smallvec![Frame::new(img)])))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_identity_cube(n: usize) -> String {
        let mut s = format!("TITLE \"Identity {n}\"\nLUT_3D_SIZE {n}\n");
        let denom = (n - 1) as f32;
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    s.push_str(&format!(
                        "{:.6} {:.6} {:.6}\n",
                        r as f32 / denom,
                        g as f32 / denom,
                        b as f32 / denom
                    ));
                }
            }
        }
        s
    }

    #[test]
    fn identity_cube_roundtrips_across_all_six_tetrahedra() {
        let text = build_identity_cube(5);
        let lut = Lut3D::from_cube_str(&text, "fallback").expect("parse identity cube");
        assert_eq!(lut.title, "Identity 5");
        assert_eq!(lut.size, 5);

        // Samples chosen to exercise all 6 tetrahedral regions (fr, fg, fb permutations)
        let samples = [
            [0.85, 0.55, 0.20], // fr >= fg >= fb
            [0.85, 0.20, 0.55], // fr >= fb > fg
            [0.55, 0.20, 0.85], // fb > fr >= fg
            [0.20, 0.55, 0.85], // fb > fg > fr
            [0.20, 0.85, 0.55], // fg >= fb > fr
            [0.55, 0.85, 0.20], // fg > fr >= fb
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
        ];
        for [r, g, b] in samples {
            let out = lut.sample_tetrahedral(r, g, b);
            assert!(
                (out[0] - r).abs() < 1e-4,
                "R mismatch for {r},{g},{b}: {out:?}"
            );
            assert!(
                (out[1] - g).abs() < 1e-4,
                "G mismatch for {r},{g},{b}: {out:?}"
            );
            assert!(
                (out[2] - b).abs() < 1e-4,
                "B mismatch for {r},{g},{b}: {out:?}"
            );
        }
    }

    #[test]
    fn cube_parser_handles_domain_comments_and_rejects_1d() {
        let cube = "# comment\r\nTITLE \"Warm\"\r\nDOMAIN_MIN 0.0 0.0 0.0\r\nDOMAIN_MAX 2.0 2.0 2.0\r\nLUT_3D_SIZE 2\r\n\
0 0 0\r\n1 0 0\r\n0 1 0\r\n1 1 0\r\n\
0 0 1\r\n1 0 1\r\n0 1 1\r\n1 1 1\r\n";
        let lut = Lut3D::from_cube_str(cube, "fb").expect("parse");
        let mid = lut.sample_tetrahedral(1.0, 1.0, 1.0);
        assert!((mid[0] - 0.5).abs() < 1e-4);
        assert!((mid[1] - 0.5).abs() < 1e-4);
        assert!((mid[2] - 0.5).abs() < 1e-4);

        let err_1d = Lut3D::from_cube_str("LUT_1D_SIZE 256\n0 0 0\n", "bad");
        assert!(err_1d.is_err());
    }

    #[test]
    fn hald_clut_level_2_identity_roundtrips() {
        // Level 2 -> width = 8, height = 8, N = 4 (64 pixels)
        let n = 4usize;
        let mut rgba = Vec::with_capacity(64 * 4);
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    rgba.push((r * 255 / (n - 1)) as u8);
                    rgba.push((g * 255 / (n - 1)) as u8);
                    rgba.push((b * 255 / (n - 1)) as u8);
                    rgba.push(255);
                }
            }
        }
        let lut = Lut3D::from_hald_rgba(8, 8, &rgba, "Hald2").expect("parse hald");
        assert_eq!(lut.size, 4);
        let out = lut.sample_tetrahedral(0.3, 0.7, 0.5);
        assert!((out[0] - 0.3).abs() < 1e-2);
        assert!((out[1] - 0.7).abs() < 1e-2);
        assert!((out[2] - 0.5).abs() < 1e-2);

        // Non-L^3 dimension rejected
        assert!(Lut3D::from_hald_rgba(10, 10, &vec![0u8; 400], "bad").is_err());
    }

    #[test]
    fn strength_blend_and_split_copy_work() {
        let bw = LutPreset::ClassicBw.build();
        // Pure red pixel in BGRA: B=0, G=0, R=255, A=255
        let src = [0u8, 0, 255, 255, 0, 0, 255, 255];
        let mut full = src;
        apply_lut_to_bgra_in_place(&mut full, &bw, 1.0);
        // After Classic B&W, R == G == B
        assert_eq!(full[0], full[1]);
        assert_eq!(full[1], full[2]);

        let mut zero = src;
        apply_lut_to_bgra_in_place(&mut zero, &bw, 0.0);
        assert_eq!(zero, src);

        // 4x1 split at 0.5: pixel 0 stays original red, pixel 3 becomes monochrome
        let wide = [0u8, 0, 255, 255].repeat(4);
        let split = apply_lut_to_bgra_copy(&wide, 4, 1, &bw, 1.0, Some(0.5)).expect("split");
        assert_eq!(&split[0..4], &[0, 0, 255, 255]);
        assert_eq!(split[12], split[13]);
        assert_eq!(split[13], split[14]);
    }

    #[test]
    fn all_presets_build_and_cube_roundtrip() {
        let tmp = std::env::temp_dir().join("lumeview_test_sony_fl2.cube");
        let mut count = 0usize;
        for cat in LutCategory::ALL {
            for &preset in cat.presets() {
                assert_eq!(preset.category(), cat);
                count += 1;
                let lut = preset.build();
                assert_eq!(lut.size, 17);
                assert_eq!(lut.table.len(), 17 * 17 * 17);
                let out = lut.sample_tetrahedral(0.42, 0.55, 0.31);
                for ch in out {
                    assert!(ch.is_finite() && (0.0..=1.0).contains(&ch));
                }
                if preset == LutPreset::SonyFl2 {
                    lut.write_cube_file(&tmp).expect("write cube");
                    let text = std::fs::read_to_string(&tmp).expect("read cube");
                    let parsed = Lut3D::from_cube_str(&text, "rt").expect("parse cube");
                    assert_eq!(parsed.size, 17);
                    let out2 = parsed.sample_tetrahedral(0.42, 0.55, 0.31);
                    for i in 0..3 {
                        assert!((out[i] - out2[i]).abs() < 1e-4);
                    }
                }
            }
        }
        assert_eq!(count, 27);
        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn color_grading_curve_and_sharpness_work() {
        let id = ColorGrading::default();
        assert!(id.is_identity());
        let gray = [128u8, 128, 128, 255].repeat(9); // 3x3
        let unchanged = apply_grading_and_lut_to_bgra_copy(&gray, 3, 3, &id, None, 1.0, None)
            .expect("identity");
        assert_eq!(unchanged, gray);

        // Positive exposure brightens mid-gray
        let bright = ColorGrading {
            exposure: 1.0,
            ..Default::default()
        };
        let out_b = apply_grading_and_lut_to_bgra_copy(&gray, 3, 3, &bright, None, 1.0, None)
            .expect("exposure");
        assert!(out_b[0] > 160);

        // Monotone cubic tone curve stays monotonic and bounded across all presets
        for preset in CurvePreset::ALL {
            let g = ColorGrading {
                curve: preset.points(),
                ..Default::default()
            };
            let lut = g.build_curve_lut();
            for i in 1..256 {
                assert!(
                    lut[i] >= lut[i - 1] - 1e-5,
                    "non-monotone at {i} for {preset:?}"
                );
                assert!((0.0..=1.0).contains(&lut[i]));
            }
        }

        // Sharpness boosts step-edge contrast without introducing color cast on monochrome
        let mut step = vec![0u8; 3 * 3 * 4];
        for y in 0..3 {
            for x in 0..3 {
                let v = if x == 1 && y == 1 { 180u8 } else { 80u8 };
                let p = (y * 3 + x) * 4;
                step[p] = v;
                step[p + 1] = v;
                step[p + 2] = v;
                step[p + 3] = 255;
            }
        }
        let sharp = ColorGrading {
            sharpness: 80,
            ..Default::default()
        };
        let out_s = apply_grading_and_lut_to_bgra_copy(&step, 3, 3, &sharp, None, 1.0, None)
            .expect("sharpness");
        let center = (3 + 1) * 4;
        assert!(out_s[center] > 180);
        assert_eq!(out_s[center], out_s[center + 1]);
        assert_eq!(out_s[center + 1], out_s[center + 2]);
    }

    #[test]
    fn auto_white_balance_and_auto_color_neutralize_cast() {
        // Warm/yellow cast in BGRA: B=130, G=190, R=215
        let warm = [130u8, 190, 215, 255].repeat(64);
        let (temp_w, _tint_w) = estimate_auto_white_balance(&warm, 8, 8);
        assert!(
            temp_w < -10,
            "expected cooling temp for warm cast, got {temp_w}"
        );

        // Green cast in BGRA: B=130, G=195, R=132
        let green = [130u8, 195, 132, 255].repeat(64);
        let (_temp_g, tint_g) = estimate_auto_white_balance(&green, 8, 8);
        assert!(
            tint_g > 10,
            "expected magenta tint for green cast, got {tint_g}"
        );

        // Flat dark neutral image -> Auto Color should lift exposure & contrast
        let dark = [55u8, 55, 55, 255].repeat(64);
        let auto = estimate_auto_color(&dark, 8, 8);
        assert!(
            auto.exposure > 0.3,
            "expected positive exposure, got {}",
            auto.exposure
        );
        assert!(
            auto.contrast > 0,
            "expected positive contrast, got {}",
            auto.contrast
        );
    }

    #[test]
    fn dehaze_restores_hazy_contrast_and_supports_mist() {
        // Synthetic hazy 16x16 image: dark shadow lifted to ~140 + bright sky at ~235
        let mut hazy = vec![0u8; 16 * 16 * 4];
        for y in 0..16 {
            for x in 0..16 {
                let p = (y * 16 + x) * 4;
                let v = if y < 8 { 235u8 } else { 140u8 };
                hazy[p] = v;
                hazy[p + 1] = v;
                hazy[p + 2] = v;
                hazy[p + 3] = 255;
            }
        }
        let pos = ColorGrading {
            dehaze: 40,
            ..Default::default()
        };
        let cleared = apply_grading_and_lut_to_bgra_copy(&hazy, 16, 16, &pos, None, 1.0, None)
            .expect("positive dehaze");
        let dark_px = (12 * 16 + 8) * 4;
        assert!(
            cleared[dark_px] < 130,
            "expected dehaze to deepen hazy shadow below 130, got {}",
            cleared[dark_px]
        );

        let neg = ColorGrading {
            dehaze: -40,
            ..Default::default()
        };
        let misty = apply_grading_and_lut_to_bgra_copy(&hazy, 16, 16, &neg, None, 1.0, None)
            .expect("negative dehaze");
        assert!(
            misty[dark_px] > 145,
            "expected negative dehaze to lift shadow with mist above 145, got {}",
            misty[dark_px]
        );
    }

    #[test]
    fn wb_eyedropper_neutralizes_sampled_patch() {
        // Warm-green tinted gray patch in BGRA: B=140, G=195, R=185
        let patch = [140u8, 195, 185, 255].repeat(64);
        let (temp, tint, rgb) = estimate_wb_from_point(&patch, 8, 8, 4, 4).expect("wb sample");
        assert_eq!(rgb, [185, 195, 140]);
        assert!(temp < 0, "expected negative temp, got {temp}");
        assert!(tint > 0, "expected positive tint, got {tint}");

        let g = ColorGrading {
            temperature: temp,
            tint,
            ..Default::default()
        };
        let out = apply_grading_and_lut_to_bgra_copy(&patch, 8, 8, &g, None, 1.0, None)
            .expect("apply wb");
        let p = (4 * 8 + 4) * 4;
        let b = out[p] as i32;
        let gr = out[p + 1] as i32;
        let r = out[p + 2] as i32;
        assert!(
            (r - b).abs() <= 4 && (gr - r).abs() <= 4,
            "expected neutralized gray, got RGB=({r}, {gr}, {b})"
        );
    }

    #[test]
    fn downsample_bgra_fast_preserves_aspect_and_uniform_color() {
        // 400x200 uniform teal BGRA image -> max_edge 100 => 100x50
        let src = [180u8, 140, 60, 255].repeat(400 * 200);
        assert!(downsample_bgra_fast(&src, 400, 200, 400).is_none());
        let (dw, dh, out) = downsample_bgra_fast(&src, 400, 200, 100).expect("downsampled");
        assert_eq!((dw, dh), (100, 50));
        assert_eq!(out.len(), 100 * 50 * 4);
        assert_eq!(&out[0..4], &[180, 140, 60, 255]);
        let last = (100 * 50 - 1) * 4;
        assert_eq!(&out[last..last + 4], &[180, 140, 60, 255]);
    }

    #[test]
    fn multithreaded_grading_pipeline_runs_cleanly_on_large_buffer() {
        // 300x300 = 90,000 pixels (>= 65,536 threshold -> exercises multi-threaded row bands)
        let w = 300u32;
        let h = 300u32;
        let mut src = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let v = ((x + y) % 200 + 30) as u8;
                src.extend_from_slice(&[v, v.saturating_add(10), v.saturating_sub(10), 255]);
            }
        }
        let g = ColorGrading {
            exposure: 0.3,
            contrast: 15,
            highlights: -10,
            shadows: 12,
            temperature: 8,
            tint: -4,
            vibrance: 10,
            saturation: 5,
            dehaze: 18,
            sharpness: 30,
            curve: [0, -4, 0, 6, 0],
        };
        let lut = LutPreset::FujiClassicChrome.build();
        let out = apply_grading_and_lut_to_bgra_copy(&src, w, h, &g, Some(&lut), 0.75, None)
            .expect("multithreaded grading");
        assert_eq!(out.len(), src.len());
        assert_ne!(out, src);
    }

    #[test]
    fn cube_parser_handles_non_ascii_and_rejects_degenerate_domains() {
        // Non-ASCII lines starting with multi-byte UTF-8 must never panic in `strip_keyword`.
        let non_ascii_bad = "标题 富士胶片\nLUT_3D_SIZE 2\n\
            0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
        assert!(Lut3D::from_cube_str(non_ascii_bad, "utf8_bad").is_err());

        let utf8_cube = "# 中文注释\nTITLE \"富士胶片测试\"\nLUT_3D_SIZE 2\n\
            0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
        let lut = Lut3D::from_cube_str(utf8_cube, "utf8").expect("parse utf8 cube");
        assert_eq!(lut.size, 2);

        // Degenerate or inverted DOMAIN_MIN/MAX must be rejected instead of producing NaN/Inf.
        let bad_domain = "LUT_3D_SIZE 2\nDOMAIN_MIN 1.0 0.0 0.0\nDOMAIN_MAX 1.0 1.0 1.0\n\
            0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
        assert!(Lut3D::from_cube_str(bad_domain, "bad_dom").is_err());

        let inverted_domain = "LUT_3D_SIZE 2\nDOMAIN_MIN 0.8 0.0 0.0\nDOMAIN_MAX 0.2 1.0 1.0\n\
            0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
        assert!(Lut3D::from_cube_str(inverted_domain, "inv_dom").is_err());
    }

    #[test]
    fn transparent_pixels_do_not_bias_auto_wb() {
        // 8x8 BGRA: 56 fully transparent bright-red pixels + 8 opaque neutral gray pixels.
        let mut buf = Vec::with_capacity(64 * 4);
        for i in 0..64 {
            if i < 56 {
                buf.extend_from_slice(&[0, 0, 255, 0]);
            } else {
                buf.extend_from_slice(&[128, 128, 128, 255]);
            }
        }
        let (temp, tint) = estimate_auto_white_balance(&buf, 8, 8);
        assert_eq!((temp, tint), (0, 0));
    }
}

//! Pure-Rust ICC color management (`moxcms`) and on-demand, mass-friendly image quality
//! diagnostics (blown-highlight / crushed-shadow warnings, focus peaking, shadow boost).

use gpui::RenderImage;
use image::{DynamicImage, Frame, RgbaImage};
use moxcms::{
    ColorProfile, DataColorSpace, InPlaceTransformExecutor, Layout, ProfileText,
    Transform8BitExecutor, TransformOptions,
};
use parking_lot::Mutex;
use smallvec::smallvec;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

static SRGB_PROFILE: LazyLock<ColorProfile> = LazyLock::new(ColorProfile::new_srgb);

const MAX_CACHED_ICC: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IccKind {
    None,
    Srgb,
    Convert(String),
}

struct CachedIccEntry {
    len: usize,
    kind: IccKind,
    profile: Option<Arc<ColorProfile>>,
    rgb_xform: Option<Arc<Transform8BitExecutor>>,
    rgba_in_place: Option<Arc<dyn InPlaceTransformExecutor<u8> + Send + Sync>>,
}

static ICC_CACHE: LazyLock<Mutex<HashMap<u64, CachedIccEntry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn icc_hash64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Fast cached classification of an embedded ICC profile so standard sRGB photos stay on the
/// zero-overhead single-pass fused decode path without reparsing profiles on every switch.
pub fn classify_icc_profile(icc_bytes: &[u8]) -> IccKind {
    if icc_bytes.is_empty() {
        return IccKind::None;
    }
    let key = icc_hash64(icc_bytes);
    {
        let cache = ICC_CACHE.lock();
        if let Some(entry) = cache.get(&key)
            && entry.len == icc_bytes.len()
        {
            return entry.kind.clone();
        }
    }

    let entry = match ColorProfile::new_from_slice(icc_bytes) {
        Ok(src) if src.color_space == DataColorSpace::Rgb => {
            let desc = src
                .description
                .as_ref()
                .map(profile_text_string)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| crate::i18n::tr("嵌入 ICC", "Embedded ICC").to_string());
            if is_srgb_profile_name(&desc) {
                CachedIccEntry {
                    len: icc_bytes.len(),
                    kind: IccKind::Srgb,
                    profile: None,
                    rgb_xform: None,
                    rgba_in_place: None,
                }
            } else {
                CachedIccEntry {
                    len: icc_bytes.len(),
                    kind: IccKind::Convert(format!("{desc} → sRGB")),
                    profile: Some(Arc::new(src)),
                    rgb_xform: None,
                    rgba_in_place: None,
                }
            }
        }
        _ => CachedIccEntry {
            len: icc_bytes.len(),
            kind: IccKind::None,
            profile: None,
            rgb_xform: None,
            rgba_in_place: None,
        },
    };
    let kind = entry.kind.clone();
    let mut cache = ICC_CACHE.lock();
    if cache.len() >= MAX_CACHED_ICC {
        cache.clear();
    }
    cache.insert(key, entry);
    kind
}

fn cached_rgb_transform(icc_bytes: &[u8]) -> Option<(String, Arc<Transform8BitExecutor>)> {
    let key = icc_hash64(icc_bytes);
    let IccKind::Convert(label) = classify_icc_profile(icc_bytes) else {
        return None;
    };
    let (profile, existing) = {
        let cache = ICC_CACHE.lock();
        let entry = cache.get(&key)?;
        if entry.len != icc_bytes.len() {
            return None;
        }
        (entry.profile.clone()?, entry.rgb_xform.clone())
    };
    if let Some(xform) = existing {
        return Some((label, xform));
    }
    let built = profile
        .create_transform_8bit(
            Layout::Rgb,
            &SRGB_PROFILE,
            Layout::Rgb,
            TransformOptions::default(),
        )
        .ok()?;
    let mut cache = ICC_CACHE.lock();
    if let Some(entry) = cache.get_mut(&key)
        && entry.len == icc_bytes.len()
    {
        entry.rgb_xform = Some(Arc::clone(&built));
    }
    Some((label, built))
}

fn cached_rgba_in_place_transform(
    icc_bytes: &[u8],
) -> Option<(String, Arc<dyn InPlaceTransformExecutor<u8> + Send + Sync>)> {
    let key = icc_hash64(icc_bytes);
    let IccKind::Convert(label) = classify_icc_profile(icc_bytes) else {
        return None;
    };
    let (profile, existing) = {
        let cache = ICC_CACHE.lock();
        let entry = cache.get(&key)?;
        if entry.len != icc_bytes.len() {
            return None;
        }
        (entry.profile.clone()?, entry.rgba_in_place.clone())
    };
    if let Some(xform) = existing {
        return Some((label, xform));
    }
    let built = profile
        .create_in_place_transform_8bit(Layout::Rgba, &SRGB_PROFILE, TransformOptions::default())
        .ok()?;
    let mut cache = ICC_CACHE.lock();
    if let Some(entry) = cache.get_mut(&key)
        && entry.len == icc_bytes.len()
    {
        entry.rgba_in_place = Some(Arc::clone(&built));
    }
    Some((label, built))
}

/// Converts a pre-swizzled `BGRA8` buffer from an embedded non-sRGB ICC profile to sRGB
/// in-place in L2-cache-friendly strips (zero full-frame temporary allocation).
pub fn apply_icc_to_srgb_bgra(bgra: &mut [u8], icc_bytes: &[u8]) -> Option<String> {
    let (label, xform) = cached_rgba_in_place_transform(icc_bytes)?;
    // Process 16K pixels (64 KB) per strip so B<->R swaps and color math stay inside L1/L2 cache.
    const STRIP_BYTES: usize = 64 * 1024;
    for chunk in bgra.chunks_mut(STRIP_BYTES) {
        let valid_len = (chunk.len() / 4) * 4;
        let strip = &mut chunk[..valid_len];
        for px in strip.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
        if xform.transform(strip).is_err() {
            for px in strip.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
            return None;
        }
        for px in strip.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
    }
    Some(label)
}

/// Toggleable visual diagnostic overlays (default all OFF; never modify files on disk).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiagOptions {
    pub exposure_warning: bool,
    pub focus_peaking: bool,
    pub shadow_boost: bool,
}

impl DiagOptions {
    pub fn is_any(self) -> bool {
        self.exposure_warning || self.focus_peaking || self.shadow_boost
    }
}

/// Extracts a readable ICC profile name from a `moxcms` `ProfileText`.
fn profile_text_string(text: &ProfileText) -> String {
    match text {
        ProfileText::PlainString(s) => s.trim().to_string(),
        ProfileText::Localizable(items) => items
            .iter()
            .find(|it| it.language.eq_ignore_ascii_case("en") && !it.value.trim().is_empty())
            .or_else(|| items.iter().find(|it| !it.value.trim().is_empty()))
            .map(|it| it.value.trim().to_string())
            .unwrap_or_default(),
        ProfileText::Description(d) => {
            if !d.unicode_string.trim().is_empty() {
                d.unicode_string.trim().to_string()
            } else if !d.ascii_string.trim().is_empty() {
                d.ascii_string.trim().to_string()
            } else {
                d.mac_string.trim().to_string()
            }
        }
    }
}

/// Fast check for standard sRGB profiles where skipping conversion preserves decode speed.
pub fn is_srgb_profile_name(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    lower == "srgb"
        || lower.starts_with("srgb ")
        || lower.starts_with("srgb2")
        || lower.starts_with("srgb-")
        || lower.contains("iec 61966-2.1")
        || lower.contains("iec61966-2-1")
        || lower.contains("iec61966-2.1")
}

/// Converts `img` from an embedded RGB ICC profile to sRGB in-place when needed.
/// Returns a concise metadata label (e.g. `"Display P3 → sRGB"` or `"sRGB"`), or `None`
/// when no usable ICC profile is embedded.
pub fn apply_icc_to_srgb(img: &mut DynamicImage, icc_bytes: &[u8]) -> Option<String> {
    match classify_icc_profile(icc_bytes) {
        IccKind::None => return None,
        IccKind::Srgb => return Some("sRGB".to_string()),
        IccKind::Convert(_) => {}
    }

    match img {
        DynamicImage::ImageRgb8(rgb) => {
            let (label, xform) = cached_rgb_transform(icc_bytes)?;
            let mut out = vec![0u8; rgb.as_raw().len()];
            xform.transform(rgb.as_raw(), &mut out).ok()?;
            let (w, h) = rgb.dimensions();
            *rgb = image::RgbImage::from_raw(w, h, out)?;
            Some(label)
        }
        DynamicImage::ImageRgba8(rgba) => {
            let (label, xform) = cached_rgba_in_place_transform(icc_bytes)?;
            xform.transform(rgba.as_mut()).ok()?;
            Some(label)
        }
        other => {
            let has_alpha = other.color().has_alpha();
            if has_alpha {
                let mut rgba = other.to_rgba8();
                let (label, xform) = cached_rgba_in_place_transform(icc_bytes)?;
                xform.transform(rgba.as_mut()).ok()?;
                *other = DynamicImage::ImageRgba8(rgba);
                Some(label)
            } else {
                let mut rgb = other.to_rgb8();
                let (label, xform) = cached_rgb_transform(icc_bytes)?;
                let mut out = vec![0u8; rgb.as_raw().len()];
                xform.transform(rgb.as_raw(), &mut out).ok()?;
                let (w, h) = rgb.dimensions();
                rgb = image::RgbImage::from_raw(w, h, out)?;
                *other = DynamicImage::ImageRgb8(rgb);
                Some(label)
            }
        }
    }
}

/// Computes a concise, plain-Chinese quality warning summary from BGRA8 pixels.
/// Returns `None` when exposure and sharpness look healthy.
pub fn analyze_quality_note(bgra: &[u8], w: u32, h: u32, is_raw_preview: bool) -> Option<String> {
    let pixel_count = (w as usize).checked_mul(h as usize)?;
    if pixel_count == 0 || bgra.len() < pixel_count * 4 {
        return None;
    }

    let stride_px = (pixel_count / 120_000).max(1);
    let mut total = 0usize;
    let mut over = 0usize;
    let mut under = 0usize;
    let mut luma_sum = 0u64;
    let mut luma_sq_sum = 0u64;

    let mut i = 0usize;
    while i < pixel_count {
        let off = i * 4;
        let b = bgra[off];
        let g = bgra[off + 1];
        let r = bgra[off + 2];
        let a = bgra[off + 3];
        if a >= 16 {
            total += 1;
            if r >= 252 && g >= 252 && b >= 252 {
                over += 1;
            } else if r <= 5 && g <= 5 && b <= 5 {
                under += 1;
            }
            let l = ((r as u32 * 54 + g as u32 * 183 + b as u32 * 19) >> 8) as u64;
            luma_sum += l;
            luma_sq_sum += l * l;
        }
        i += stride_px;
    }
    if total == 0 {
        return None;
    }

    let over_pct = over as f32 * 100.0 / total as f32;
    let under_pct = under as f32 * 100.0 / total as f32;
    let mean = luma_sum as f64 / total as f64;
    let variance = (luma_sq_sum as f64 / total as f64 - mean * mean).max(0.0);

    let en = crate::i18n::is_en();
    let mut parts: Vec<String> = Vec::new();
    if over_pct >= 2.5 {
        if en {
            parts.push(format!("Blown highlights {over_pct:.1}%"));
        } else {
            parts.push(format!("高光过曝 {over_pct:.1}%"));
        }
    }
    if under_pct >= 8.0 {
        if en {
            parts.push(format!("Crushed shadows {under_pct:.1}%"));
        } else {
            parts.push(format!("暗部偏死 {under_pct:.1}%"));
        }
    }

    // Coarse edge-sharpness check on a subsampled grid (only flag when scene has real contrast
    // so solid-color graphics/wallpapers are never mislabeled as blurry).
    if w >= 64 && h >= 64 && variance >= 250.0 {
        let step = (w.max(h) / 256).max(1) as usize;
        let gw = (w as usize / step).max(3);
        let gh = (h as usize / step).max(3);
        let luma_at = |gx: usize, gy: usize| -> i32 {
            let off = ((gy * step) * w as usize + (gx * step)) * 4;
            let b = bgra[off] as i32;
            let g = bgra[off + 1] as i32;
            let r = bgra[off + 2] as i32;
            (r * 54 + g * 183 + b * 19) >> 8
        };
        let mut lap_sum = 0.0f64;
        let mut lap_sq = 0.0f64;
        let mut count = 0u64;
        for gy in 1..(gh - 1) {
            for gx in 1..(gw - 1) {
                let c = luma_at(gx, gy);
                let lap = (luma_at(gx - 1, gy)
                    + luma_at(gx + 1, gy)
                    + luma_at(gx, gy - 1)
                    + luma_at(gx, gy + 1)
                    - 4 * c) as f64;
                lap_sum += lap;
                lap_sq += lap * lap;
                count += 1;
            }
        }
        if count > 0 {
            let lmean = lap_sum / count as f64;
            let lvar = (lap_sq / count as f64 - lmean * lmean).max(0.0);
            if lvar < 45.0 {
                parts.push(crate::i18n::tr("疑似偏糊", "Possibly soft").to_string());
            }
        }
    }

    if parts.is_empty() {
        return None;
    }
    let mut note = parts.join(" · ");
    if is_raw_preview {
        note.push_str(crate::i18n::tr("（机内预览）", " (embedded preview)"));
    }
    Some(note)
}

static SHADOW_LUT: LazyLock<[u8; 256]> = LazyLock::new(|| {
    let mut lut = [0u8; 256];
    for (i, slot) in lut.iter_mut().enumerate() {
        let norm = i as f32 / 255.0;
        *slot = (norm.powf(0.45) * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    lut
});

/// Renders a non-destructive diagnostic overlay copy of a BGRA8 frame (`shadow_boost`,
/// `exposure_warning`, `focus_peaking`). Never mutates the source buffer or disk file.
pub fn render_diagnostic_frame(
    src_bgra: &[u8],
    w: u32,
    h: u32,
    opts: DiagOptions,
) -> Option<Arc<RenderImage>> {
    let wu = w as usize;
    let hu = h as usize;
    let expected = wu.checked_mul(hu)?.checked_mul(4)?;
    if expected == 0 || src_bgra.len() < expected {
        return None;
    }

    let mut out = src_bgra[..expected].to_vec();
    let shadow_lut = &*SHADOW_LUT;

    // 1. Temporary shadow boost (gamma lift) on base image.
    if opts.shadow_boost {
        for px in out.as_chunks_mut::<4>().0 {
            px[0] = shadow_lut[px[0] as usize];
            px[1] = shadow_lut[px[1] as usize];
            px[2] = shadow_lut[px[2] as usize];
        }
    }

    // 2. Focus peaking (emerald edge highlight computed against original luminance).
    if opts.focus_peaking && wu >= 3 && hu >= 3 {
        let stride = wu * 4;
        for y in 1..(hu - 1) {
            let row = y * stride;
            let row_u = row - stride;
            let row_d = row + stride;
            for x in 1..(wu - 1) {
                let i = row + x * 4;
                if src_bgra[i + 3] < 16 {
                    continue;
                }
                let lum = |idx: usize| -> i32 {
                    (src_bgra[idx + 2] as i32 * 54
                        + src_bgra[idx + 1] as i32 * 183
                        + src_bgra[idx] as i32 * 19)
                        >> 8
                };
                let gx = (lum(i + 4) - lum(i - 4)).abs();
                let gy = (lum(row_d + x * 4) - lum(row_u + x * 4)).abs();
                let mag = gx + gy;
                if mag >= 72 {
                    // Blend crisp emerald green (#22c55e) in BGRA order.
                    out[i] = ((out[i] as u16 + 94 * 3) / 4) as u8;
                    out[i + 1] = ((out[i + 1] as u16 + 197 * 3) / 4) as u8;
                    out[i + 2] = ((out[i + 2] as u16 + 34 * 3) / 4) as u8;
                }
            }
        }
    }

    // 3. Exposure warnings: blown highlights (red tint) & crushed blacks (blue tint).
    if opts.exposure_warning {
        for (src_px, dst_px) in src_bgra[..expected]
            .as_chunks::<4>()
            .0
            .iter()
            .zip(out.as_chunks_mut::<4>().0.iter_mut())
        {
            if src_px[3] < 16 {
                continue;
            }
            let b = src_px[0];
            let g = src_px[1];
            let r = src_px[2];
            if r >= 252 && g >= 252 && b >= 252 {
                // Red highlight clipping marker (#ef4444) in BGRA.
                dst_px[0] = ((dst_px[0] as u16 + 68 * 3) / 4) as u8;
                dst_px[1] = ((dst_px[1] as u16 + 68 * 3) / 4) as u8;
                dst_px[2] = ((dst_px[2] as u16 + 239 * 3) / 4) as u8;
            } else if r <= 5 && g <= 5 && b <= 5 {
                // Blue crushed-shadow marker (#38bdf8) in BGRA.
                dst_px[0] = ((dst_px[0] as u16 + 248 * 3) / 4) as u8;
                dst_px[1] = ((dst_px[1] as u16 + 189 * 3) / 4) as u8;
                dst_px[2] = ((dst_px[2] as u16 + 56 * 3) / 4) as u8;
            }
        }
    }

    let img = RgbaImage::from_raw(w, h, out)?;
    Some(Arc::new(RenderImage::new(smallvec![Frame::new(img)])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_standard_srgb_names() {
        assert!(is_srgb_profile_name("sRGB IEC61966-2.1"));
        assert!(is_srgb_profile_name("sRGB"));
        assert!(!is_srgb_profile_name("Display P3"));
        assert!(!is_srgb_profile_name("Adobe RGB (1998)"));
    }

    #[test]
    fn icc_conversion_handles_display_p3_to_srgb() {
        let p3 = ColorProfile::new_display_p3();
        let bytes = p3.encode().expect("encode Display P3 profile");
        let mut rgb = image::RgbImage::new(2, 2);
        rgb.put_pixel(0, 0, image::Rgb([255, 0, 0]));
        rgb.put_pixel(1, 0, image::Rgb([0, 255, 0]));
        rgb.put_pixel(0, 1, image::Rgb([128, 128, 128]));
        rgb.put_pixel(1, 1, image::Rgb([255, 255, 255]));
        let mut dyn_img = DynamicImage::ImageRgb8(rgb);

        let label = apply_icc_to_srgb(&mut dyn_img, &bytes);
        assert!(
            label.as_deref().is_some_and(|s| s.contains("→ sRGB")),
            "expected Display P3 -> sRGB label, got {label:?}"
        );
        // Pure neutral white must stay near-white after P3 -> sRGB transform.
        let w = dyn_img.to_rgb8().get_pixel(1, 1).0;
        assert!(w[0] >= 250 && w[1] >= 250 && w[2] >= 250);
    }

    #[test]
    fn classify_icc_fast_paths_srgb_and_caches_bgra_transform() {
        let srgb_bytes = ColorProfile::new_srgb().encode().expect("encode sRGB");
        assert_eq!(classify_icc_profile(&srgb_bytes), IccKind::Srgb);

        let p3_bytes = ColorProfile::new_display_p3().encode().expect("encode P3");
        assert!(matches!(
            classify_icc_profile(&p3_bytes),
            IccKind::Convert(_)
        ));

        let mut bgra = vec![255u8, 255u8, 255u8, 255u8, 0u8, 0u8, 255u8, 255u8];
        let label = apply_icc_to_srgb_bgra(&mut bgra, &p3_bytes).expect("bgra transform");
        assert!(label.contains("→ sRGB"));
        assert!(bgra[0] >= 250 && bgra[1] >= 250 && bgra[2] >= 250);
        // Second call reuses the cached transform executor.
        let mut bgra2 = vec![255u8, 255u8, 255u8, 255u8];
        assert!(apply_icc_to_srgb_bgra(&mut bgra2, &p3_bytes).is_some());
    }

    #[test]
    fn quality_note_detects_clipping_and_marks_raw_preview() {
        let (w, h) = (16u32, 16u32);
        let mut bgra = vec![255u8; (w * h * 4) as usize]; // All blown white
        for px in bgra.as_chunks_mut::<4>().0.iter_mut().take(40) {
            px[0] = 2;
            px[1] = 2;
            px[2] = 2;
            px[3] = 255;
        }
        let note = analyze_quality_note(&bgra, w, h, true).expect("should report warnings");
        assert!(note.contains("高光过曝"));
        assert!(note.contains("暗部偏死"));
        assert!(note.contains("机内预览"));
    }

    #[test]
    fn diagnostic_overlay_highlights_clipping_and_edges_without_mutating_source() {
        let (w, h) = (8u32, 8u32);
        let mut src = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                let v = if x == 0 {
                    255
                } else if x == 1 {
                    0
                } else {
                    120
                };
                src[i] = v;
                src[i + 1] = v;
                src[i + 2] = v;
                src[i + 3] = 255;
            }
        }
        let src_snap = src.clone();
        let out = render_diagnostic_frame(
            &src,
            w,
            h,
            DiagOptions {
                exposure_warning: true,
                focus_peaking: true,
                shadow_boost: true,
            },
        )
        .expect("render overlay");
        assert_eq!(src, src_snap);
        let bytes = out.as_bytes(0).unwrap();
        // Blown white pixel (0,0) gets tinted toward red (R > B).
        assert!(bytes[2] > bytes[0]);
        // Crushed black pixel (1,0) gets tinted toward blue (B > R).
        assert!(bytes[4] > bytes[6]);
    }
}

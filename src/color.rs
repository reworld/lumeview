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
    last_used: u64,
}

static ICC_CACHE: LazyLock<Mutex<(u64, HashMap<u64, CachedIccEntry>)>> =
    LazyLock::new(|| Mutex::new((0, HashMap::new())));

fn icc_hash64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

struct ResolvedIcc {
    key: u64,
    kind: IccKind,
    profile: Option<Arc<ColorProfile>>,
    rgb_xform: Option<Arc<Transform8BitExecutor>>,
    rgba_in_place: Option<Arc<dyn InPlaceTransformExecutor<u8> + Send + Sync>>,
}

/// Atomically classifies and returns the cached ICC profile/executors in a single lookup so
/// concurrent cache eviction can never cause a caller to lose a valid profile and skip conversion.
fn resolve_icc_entry(icc_bytes: &[u8]) -> ResolvedIcc {
    if icc_bytes.is_empty() {
        return ResolvedIcc {
            key: 0,
            kind: IccKind::None,
            profile: None,
            rgb_xform: None,
            rgba_in_place: None,
        };
    }
    let key = icc_hash64(icc_bytes);
    {
        let mut guard = ICC_CACHE.lock();
        guard.0 = guard.0.wrapping_add(1);
        let stamp = guard.0;
        if let Some(entry) = guard.1.get_mut(&key)
            && entry.len == icc_bytes.len()
        {
            entry.last_used = stamp;
            return ResolvedIcc {
                key,
                kind: entry.kind.clone(),
                profile: entry.profile.clone(),
                rgb_xform: entry.rgb_xform.clone(),
                rgba_in_place: entry.rgba_in_place.clone(),
            };
        }
    }

    let (kind, profile) = match ColorProfile::new_from_slice(icc_bytes) {
        Ok(src) if src.color_space == DataColorSpace::Rgb => {
            let desc = src
                .description
                .as_ref()
                .map(profile_text_string)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| crate::i18n::tr("嵌入 ICC", "Embedded ICC").to_string());
            if is_srgb_profile_name(&desc) {
                (IccKind::Srgb, None)
            } else {
                (
                    IccKind::Convert(format!("{desc} → sRGB")),
                    Some(Arc::new(src)),
                )
            }
        }
        _ => (IccKind::None, None),
    };

    let mut guard = ICC_CACHE.lock();
    guard.0 = guard.0.wrapping_add(1);
    let stamp = guard.0;
    if guard.1.len() >= MAX_CACHED_ICC
        && !guard.1.contains_key(&key)
        && let Some(victim) = guard
            .1
            .iter()
            .min_by_key(|(_, e)| e.last_used)
            .map(|(k, _)| *k)
    {
        guard.1.remove(&victim);
    }
    let entry = guard.1.entry(key).or_insert_with(|| CachedIccEntry {
        len: icc_bytes.len(),
        kind: kind.clone(),
        profile: profile.clone(),
        rgb_xform: None,
        rgba_in_place: None,
        last_used: stamp,
    });
    if entry.len != icc_bytes.len() {
        *entry = CachedIccEntry {
            len: icc_bytes.len(),
            kind: kind.clone(),
            profile: profile.clone(),
            rgb_xform: None,
            rgba_in_place: None,
            last_used: stamp,
        };
    } else {
        entry.last_used = stamp;
    }
    ResolvedIcc {
        key,
        kind: entry.kind.clone(),
        profile: entry.profile.clone(),
        rgb_xform: entry.rgb_xform.clone(),
        rgba_in_place: entry.rgba_in_place.clone(),
    }
}

/// Fast cached classification of an embedded ICC profile so standard sRGB photos stay on the
/// zero-overhead single-pass fused decode path without reparsing profiles on every switch.
pub fn classify_icc_profile(icc_bytes: &[u8]) -> IccKind {
    resolve_icc_entry(icc_bytes).kind
}

fn cached_rgb_transform(icc_bytes: &[u8]) -> Option<(String, Arc<Transform8BitExecutor>)> {
    let resolved = resolve_icc_entry(icc_bytes);
    let IccKind::Convert(label) = resolved.kind else {
        return None;
    };
    if let Some(xform) = resolved.rgb_xform {
        return Some((label, xform));
    }
    let profile = resolved.profile?;
    let built = profile
        .create_transform_8bit(
            Layout::Rgb,
            &SRGB_PROFILE,
            Layout::Rgb,
            TransformOptions::default(),
        )
        .ok()?;
    let mut guard = ICC_CACHE.lock();
    if let Some(entry) = guard.1.get_mut(&resolved.key)
        && entry.len == icc_bytes.len()
    {
        entry.rgb_xform = Some(Arc::clone(&built));
    }
    Some((label, built))
}

fn cached_rgba_in_place_transform(
    icc_bytes: &[u8],
) -> Option<(String, Arc<dyn InPlaceTransformExecutor<u8> + Send + Sync>)> {
    let resolved = resolve_icc_entry(icc_bytes);
    let IccKind::Convert(label) = resolved.kind else {
        return None;
    };
    if let Some(xform) = resolved.rgba_in_place {
        return Some((label, xform));
    }
    let profile = resolved.profile?;
    let built = profile
        .create_in_place_transform_8bit(Layout::Rgba, &SRGB_PROFILE, TransformOptions::default())
        .ok()?;
    let mut guard = ICC_CACHE.lock();
    if let Some(entry) = guard.1.get_mut(&resolved.key)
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
        crate::decoder::rgba_to_bgra_in_place(strip);
        if xform.transform(strip).is_err() {
            crate::decoder::rgba_to_bgra_in_place(strip);
            return None;
        }
        crate::decoder::rgba_to_bgra_in_place(strip);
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

/// Fast check for standard gamma-2.2 sRGB profiles where skipping conversion preserves decode speed.
/// Explicitly rejects linear / scene-referred / custom-gamma sRGB profiles so they are properly converted.
pub fn is_srgb_profile_name(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    if lower.contains("linear")
        || lower.contains("g10")
        || lower.contains("gamma 1")
        || lower.contains("gamma1")
        || lower.contains("scrgb")
        || lower.contains("hdr")
        || lower.contains("pq")
        || lower.contains("hlg")
    {
        return false;
    }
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
        let gw = w as usize / step;
        let gh = h as usize / step;
        if gw >= 3 && gh >= 3 {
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

/// Applies diagnostic overlays in-place onto an owned BGRA8 buffer (zero extra full-frame clone).
pub fn apply_diagnostic_in_place(buf: &mut [u8], w: u32, h: u32, opts: DiagOptions) {
    let wu = w as usize;
    let hu = h as usize;
    let Some(expected) = wu.checked_mul(hu).and_then(|n| n.checked_mul(4)) else {
        return;
    };
    if expected == 0 || buf.len() < expected || !opts.is_any() {
        return;
    }
    let buf = &mut buf[..expected];
    let shadow_lut = &*SHADOW_LUT;

    // Precompute edge flags against pre-shadow-boost luminance when focus peaking is active.
    let edge_mask: Vec<u8> = if opts.focus_peaking && wu >= 3 && hu >= 3 {
        let mut mask = vec![0u8; wu * hu];
        let stride = wu * 4;
        for y in 1..(hu - 1) {
            let row = y * stride;
            let row_u = row - stride;
            let row_d = row + stride;
            for x in 1..(wu - 1) {
                let i = row + x * 4;
                if buf[i + 3] < 16 {
                    continue;
                }
                let lum = |idx: usize| -> i32 {
                    (buf[idx + 2] as i32 * 54 + buf[idx + 1] as i32 * 183 + buf[idx] as i32 * 19)
                        >> 8
                };
                let gx = (lum(i + 4) - lum(i - 4)).abs();
                let gy = (lum(row_d + x * 4) - lum(row_u + x * 4)).abs();
                if gx + gy >= 72 {
                    mask[y * wu + x] = 1;
                }
            }
        }
        mask
    } else {
        Vec::new()
    };

    for (idx, px) in buf.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let orig_b = px[0];
        let orig_g = px[1];
        let orig_r = px[2];
        let a = px[3];
        if opts.shadow_boost {
            px[0] = shadow_lut[orig_b as usize];
            px[1] = shadow_lut[orig_g as usize];
            px[2] = shadow_lut[orig_r as usize];
        }
        if !edge_mask.is_empty() && edge_mask[idx] != 0 {
            px[0] = ((px[0] as u16 + 94 * 3) / 4) as u8;
            px[1] = ((px[1] as u16 + 197 * 3) / 4) as u8;
            px[2] = ((px[2] as u16 + 34 * 3) / 4) as u8;
        }
        if opts.exposure_warning && a >= 16 {
            if orig_r >= 252 && orig_g >= 252 && orig_b >= 252 {
                px[0] = ((px[0] as u16 + 68 * 3) / 4) as u8;
                px[1] = ((px[1] as u16 + 68 * 3) / 4) as u8;
                px[2] = ((px[2] as u16 + 239 * 3) / 4) as u8;
            } else if orig_r <= 5 && orig_g <= 5 && orig_b <= 5 {
                px[0] = ((px[0] as u16 + 248 * 3) / 4) as u8;
                px[1] = ((px[1] as u16 + 189 * 3) / 4) as u8;
                px[2] = ((px[2] as u16 + 56 * 3) / 4) as u8;
            }
        }
    }
}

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
    apply_diagnostic_in_place(&mut out, w, h, opts);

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
        assert!(!is_srgb_profile_name("sRGB Linear"));
        assert!(!is_srgb_profile_name("sRGB-elle-V4-g10.icc"));
        assert!(!is_srgb_profile_name("Display P3"));
        assert!(!is_srgb_profile_name("Adobe RGB (1998)"));
    }

    #[test]
    fn quality_note_handles_extreme_aspect_ratio_without_panic() {
        let (w, h) = (8192u32, 64u32);
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        for (i, px) in bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let v = if i % 2 == 0 { 220 } else { 30 };
            px[0] = v;
            px[1] = v;
            px[2] = v;
            px[3] = 255;
        }
        let _ = analyze_quality_note(&bgra, w, h, false);
        let _ = analyze_quality_note(&bgra, h, w, false);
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

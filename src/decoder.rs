use crate::color::{IccKind, apply_icc_to_srgb, apply_icc_to_srgb_bgra, classify_icc_profile};
use crate::folder::is_supported_raw;
use crate::metadata::{
    ImageMetadata, compute_bgra_histogram, format_system_time_local, read_exif_orientation,
    read_exif_summary, read_exif_summary_from_bytes,
};
use crate::raw::{decode_raw_full_with_orientation, decode_raw_thumbnail};
use crate::wic::{
    decode_wic_bgra_with_orientation, decode_wic_thumbnail_with_orientation, is_wic_modern_ext,
};
use anyhow::{Context, Result, anyhow};
use flate2::read::GzDecoder;
use gpui::RenderImage;
use image::codecs::gif::GifDecoder;
use image::codecs::jpeg::{JpegDecoder, JpegEncoder};
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::imageops::FilterType;
use image::{
    AnimationDecoder, Delay, DynamicImage, Frame, ImageDecoder, ImageFormat, ImageReader, Limits,
    RgbaImage,
};
use rayon::prelude::*;
use smallvec::SmallVec;
use std::fs;
use std::io::{BufReader, BufWriter, Cursor, Read};
use std::path::Path;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

static SAVE_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Maximum pixel width/height accepted by direct decoders (guards against crafted image bombs).
const MAX_SAFE_DECODE_DIM: u32 = 32_768;
/// Maximum allocation budget for direct decoders (768 MiB — accommodates 100MP photos while blocking multi-GB OOM aborts).
const MAX_SAFE_DECODE_ALLOC: u64 = 768 * 1024 * 1024;
/// Maximum SVG / decompressed SVGZ payload size (64 MiB).
const MAX_SVG_BYTES: u64 = 64 * 1024 * 1024;
/// Maximum JXL pixel count before `render_frame(0)` (100 MP -> ~1.6 GB f32 worst-case).
const MAX_JXL_PIXELS: u64 = 100_000_000;

fn safe_image_limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SAFE_DECODE_DIM);
    limits.max_image_height = Some(MAX_SAFE_DECODE_DIM);
    limits.max_alloc = Some(MAX_SAFE_DECODE_ALLOC);
    limits
}

fn check_safe_dimensions(w: u32, h: u32, label: &str) -> Result<()> {
    if w == 0 || h == 0 {
        return Err(anyhow!("{label} 图片尺寸无效 ({w}x{h})"));
    }
    if w > MAX_SAFE_DECODE_DIM || h > MAX_SAFE_DECODE_DIM {
        return Err(anyhow!(
            "{label} 图片尺寸超出安全上限 ({w}x{h} > {MAX_SAFE_DECODE_DIM})"
        ));
    }
    let bytes = (w as u64).saturating_mul(h as u64).saturating_mul(4);
    if bytes > MAX_SAFE_DECODE_ALLOC {
        return Err(anyhow!("{label} 像素内存超出安全上限 ({w}x{h})"));
    }
    Ok(())
}

static ACTIVE_FULL_DECODES: AtomicUsize = AtomicUsize::new(0);

struct ActiveDecodeGuard;

impl Drop for ActiveDecodeGuard {
    fn drop(&mut self) {
        ACTIVE_FULL_DECODES.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Safe cap for GPU texture upload on D3D11 (directx_atlas allows 16384; 8192 keeps RAM/VRAM crisp & lean).
pub const MAX_DISPLAY_DIM: u32 = 8192;
/// Maximum uncompressed animation frame memory budget (~192 MB).
const MAX_ANIM_BYTES: usize = 192 * 1024 * 1024;
/// Maximum target pixel dimension for SVG vector rasterization.
const SVG_TARGET_MAX: u32 = 2048;

static SVG_FONTDB: LazyLock<Arc<resvg::usvg::fontdb::Database>> = LazyLock::new(|| {
    let mut db = resvg::usvg::fontdb::Database::new();
    db.load_system_fonts();
    Arc::new(db)
});

#[derive(Clone)]
pub struct DecodedImage {
    pub render_image: Arc<RenderImage>,
    /// Pre-converted BGRA frame delays in milliseconds for smooth animation playback.
    pub frame_delays_ms: Vec<u32>,
    /// Backing texture dimensions (after EXIF orientation & screen/GPU cap).
    pub width: u32,
    pub height: u32,
    /// Stable logical canvas dimensions (consistent across Stage-1 proxy and Stage-2 final
    /// decode, capped to `MAX_DISPLAY_DIM` and using embedded preview dims for RAW files).
    pub logical_width: u32,
    pub logical_height: u32,
    /// Estimated uncompressed RGBA/BGRA memory held by this image's frames.
    pub byte_size: usize,
    /// True when decoded at a screen-resolution cap (< `MAX_DISPLAY_DIM`) and can upgrade
    /// seamlessly to full native resolution when the user zooms in or exports.
    pub is_progressive_proxy: bool,
    pub meta: ImageMetadata,
}

pub fn sample_bgra_frame(
    img: &RenderImage,
    frame_index: usize,
    width: u32,
    height: u32,
    x: u32,
    y: u32,
) -> Option<[u8; 4]> {
    if x >= width || y >= height {
        return None;
    }
    let bytes = img.as_bytes(frame_index)?;
    let idx = ((y as usize) * (width as usize) + (x as usize)) * 4;
    if idx + 3 >= bytes.len() {
        return None;
    }
    Some([bytes[idx + 2], bytes[idx + 1], bytes[idx], bytes[idx + 3]])
}

pub fn decode_full(path: &Path) -> Result<DecodedImage> {
    decode_full_with_max_dim(path, MAX_DISPLAY_DIM)
}

/// Decodes an image capped to `max_dim` on the long edge (clamped to `[256, MAX_DISPLAY_DIM]`).
/// Using the current screen's physical resolution bucket (e.g. 2560 / 3840) cuts RAM, VRAM upload
/// latency, and cache footprint by 4x–10x on 24MP–60MP photos, while preserving true original
/// dimensions in `meta.orig_width/orig_height` for seamless Stage-2 zoom upgrades.
pub fn decode_full_with_max_dim(path: &Path, max_dim: u32) -> Result<DecodedImage> {
    ACTIVE_FULL_DECODES.fetch_add(1, Ordering::AcqRel);
    let _active_decode_guard = ActiveDecodeGuard;
    let cap_dim = max_dim.clamp(256, MAX_DISPLAY_DIM);
    let start = Instant::now();
    let file_meta =
        fs::metadata(path).with_context(|| format!("无法读取文件: {}", path.display()))?;
    let modified_text = format_system_time_local(file_meta.modified().ok());
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let is_raw = is_supported_raw(path);
    let is_jpeg_ext = matches!(ext.as_str(), "jpg" | "jpeg" | "jpe" | "jfif");
    // For JPEGs, read file bytes ONCE and parse EXIF + decode from memory (eliminates double open/read).
    let jpeg_bytes = if is_jpeg_ext {
        fs::read(path).ok()
    } else {
        None
    };
    let exif_summary = if let Some(ref bytes) = jpeg_bytes {
        // Parse the full in-memory JPEG so EXIF past large ICC/XMP/APP13 segments is never lost.
        read_exif_summary_from_bytes(bytes)
    } else if is_raw
        || is_wic_modern_ext(&ext)
        || matches!(ext.as_str(), "tif" | "tiff" | "webp" | "png" | "apng")
    {
        read_exif_summary(path)
    } else {
        Default::default()
    };
    let orientation = exif_summary.orientation;

    let mut raw_is_preview = false;
    let mut raw_preview_dims = None;
    let mut icc_profile_name: Option<String> = None;

    let (
        frames,
        frame_delays_ms,
        orig_w,
        orig_h,
        disp_w,
        disp_h,
        format_name,
        color_type,
        has_alpha,
        downscaled,
        frames_truncated,
    ) = match ext.as_str() {
        "svg" | "svgz" => {
            let (mut rgba, ow, oh) = decode_svg(path, ext == "svgz", SVG_TARGET_MAX)?;
            let alpha = detect_has_alpha(rgba.as_raw());
            rgba_to_bgra_in_place(rgba.as_mut());
            let (w, h) = rgba.dimensions();
            (
                smallvec::smallvec![Frame::new(rgba)],
                vec![0],
                ow,
                oh,
                w,
                h,
                if ext == "svgz" {
                    "SVGZ 矢量"
                } else {
                    "SVG 矢量"
                }
                .to_string(),
                "RGBA8".to_string(),
                alpha,
                false,
                false,
            )
        }
        "jxl" => {
            let (mut rgba, ow, oh, jxl_icc) = decode_jxl(path)?;
            if let Some(icc_bytes) = jxl_icc.as_deref() {
                let mut dyn_img = DynamicImage::ImageRgba8(rgba);
                icc_profile_name = apply_icc_to_srgb(&mut dyn_img, icc_bytes);
                rgba = dyn_img.into_rgba8();
            }
            let (rgba_final, downscaled) = cap_display_size(rgba, cap_dim);
            rgba = rgba_final;
            let (w, h) = rgba.dimensions();
            let alpha = detect_has_alpha(rgba.as_raw());
            rgba_to_bgra_in_place(rgba.as_mut());
            (
                smallvec::smallvec![Frame::new(rgba)],
                vec![0],
                ow,
                oh,
                w,
                h,
                "JPEG XL".to_string(),
                "RGBA8".to_string(),
                alpha,
                downscaled,
                false,
            )
        }
        _ if is_raw => {
            let raw = decode_raw_full_with_orientation(path, cap_dim, Some(orientation))?;
            let (w, h) = (raw.width, raw.height);
            let (raw_ow, raw_oh) = (raw.orig_width, raw.orig_height);
            raw_is_preview = raw.is_embedded_preview;
            let (ow, oh) = match exif_summary.sensor_dims {
                Some((sw, sh)) if sw.max(sh) > raw_ow.max(raw_oh) => {
                    raw_preview_dims = Some((raw_ow, raw_oh));
                    (sw, sh)
                }
                _ => {
                    if raw.is_embedded_preview {
                        raw_preview_dims = Some((raw_ow, raw_oh));
                    }
                    (raw_ow, raw_oh)
                }
            };
            (
                smallvec::smallvec![Frame::new(raw.bgra)],
                vec![0],
                ow,
                oh,
                w,
                h,
                raw.format_name,
                "RGB8".to_string(),
                false,
                raw.downscaled,
                false,
            )
        }
        "gif" => decode_gif_frames(path, orientation)?,
        "webp" => decode_webp_frames(path, orientation, cap_dim, &mut icc_profile_name)?,
        "png" | "apng" => decode_png_or_apng(path, orientation, cap_dim, &mut icc_profile_name)?,
        _ if is_wic_modern_ext(&ext) => {
            let (bgra, ow, oh, downscaled) =
                decode_wic_bgra_with_orientation(path, cap_dim, orientation)?;
            let (w, h) = bgra.dimensions();
            let alpha = detect_has_alpha(bgra.as_raw());
            let label = match ext.as_str() {
                "avif" => "AVIF",
                _ => "HEIC/HEIF",
            }
            .to_string();
            (
                smallvec::smallvec![Frame::new(bgra)],
                vec![0],
                ow,
                oh,
                w,
                h,
                label,
                "BGRA8".to_string(),
                alpha,
                downscaled,
                false,
            )
        }
        _ if jpeg_bytes.is_some() => {
            let Some(bytes) = jpeg_bytes.as_deref() else {
                return Err(anyhow!("内部状态异常: 缺少已读取的 JPEG 数据"));
            };
            match JpegDecoder::new(Cursor::new(bytes)) {
                Ok(mut dec) => {
                    let (jw, jh) = dec.dimensions();
                    check_safe_dimensions(jw, jh, "JPEG")?;
                    dec.set_limits(safe_image_limits())
                        .with_context(|| format!("JPEG 安全限制检查失败: {}", path.display()))?;
                    let icc = dec.icc_profile().ok().flatten();
                    let img = DynamicImage::from_decoder(dec)
                        .with_context(|| format!("JPEG 解码失败: {}", path.display()))?;
                    finalize_single_dynamic(
                        img,
                        "JPEG".to_string(),
                        orientation,
                        cap_dim,
                        icc.as_deref(),
                        &mut icc_profile_name,
                    )
                }
                Err(_) => {
                    decode_raster_single(path, &ext, orientation, cap_dim, &mut icc_profile_name)?
                }
            }
        }
        _ => decode_raster_single(path, &ext, orientation, cap_dim, &mut icc_profile_name)?,
    };

    let histogram = frames
        .first()
        .map(|f| Arc::new(compute_bgra_histogram(f.buffer().as_raw())));

    let frame_count = frames.len().max(1);
    let is_animated = frame_count > 1;
    let byte_size = frame_count
        .saturating_mul(disp_w as usize)
        .saturating_mul(disp_h as usize)
        .saturating_mul(4);

    let decode_ms = start.elapsed().as_secs_f32() * 1000.0;
    let render_image = Arc::new(RenderImage::new(frames));
    // Animated & SVG branches ignore `cap_dim` and decode at their own cap (up to `MAX_DISPLAY_DIM`),
    // so never mark single-frame GIF/APNG/animated-WebP >8K or SVG as progressive proxies.
    let respects_screen_cap = !matches!(
        format_name.as_str(),
        "GIF" | "WebP 动图" | "APNG 动图" | "SVG 矢量" | "SVGZ 矢量"
    );
    let is_progressive_proxy =
        respects_screen_cap && downscaled && cap_dim < MAX_DISPLAY_DIM && !is_animated;
    let (logical_width, logical_height) = if respects_screen_cap {
        let (lw, lh) = raw_preview_dims.unwrap_or((orig_w, orig_h));
        cap_dims_preserve_aspect(lw, lh, MAX_DISPLAY_DIM)
    } else {
        (disp_w, disp_h)
    };

    Ok(DecodedImage {
        render_image,
        frame_delays_ms,
        width: disp_w,
        height: disp_h,
        logical_width,
        logical_height,
        byte_size,
        is_progressive_proxy,
        meta: ImageMetadata {
            format_name,
            orig_width: orig_w,
            orig_height: orig_h,
            display_width: disp_w,
            display_height: disp_h,
            color_type,
            has_alpha,
            frame_count,
            is_animated,
            frames_truncated,
            decode_ms,
            downscaled_for_gpu: downscaled,
            raw_is_preview,
            raw_preview_dims,
            modified_text,
            icc_profile_name,
            exif: exif_summary.fields,
            histogram,
        },
    })
}

/// True RAW sensor decoding into a `DecodedImage` (bypasses camera-embedded JPEG preview).
/// Pass `max_dim: Some(4096)` for responsive viewport LUT grading, or `None` for full-res export.
pub fn decode_raw_sensor_image(path: &Path, max_dim: Option<u32>) -> Result<DecodedImage> {
    ACTIVE_FULL_DECODES.fetch_add(1, Ordering::AcqRel);
    let _active_guard = ActiveDecodeGuard;
    let started = Instant::now();
    let exif_summary = read_exif_summary(path);
    let raw = crate::raw::decode_raw_sensor(path, max_dim)?;
    let (w, h) = (raw.width, raw.height);
    let (orig_w, orig_h) = (raw.orig_width, raw.orig_height);
    let histogram = Some(Arc::new(compute_bgra_histogram(raw.bgra.as_raw())));
    let byte_size = raw.bgra.len();
    let render_image = Arc::new(RenderImage::new(smallvec::smallvec![Frame::new(raw.bgra)]));
    let (logical_width, logical_height) = cap_dims_preserve_aspect(orig_w, orig_h, MAX_DISPLAY_DIM);
    let modified_text =
        format_system_time_local(fs::metadata(path).ok().and_then(|m| m.modified().ok()));
    let decode_ms = started.elapsed().as_secs_f32() * 1000.0;
    Ok(DecodedImage {
        render_image,
        frame_delays_ms: vec![0],
        width: w,
        height: h,
        logical_width,
        logical_height,
        byte_size,
        is_progressive_proxy: raw.downscaled && max_dim.is_some_and(|m| m < MAX_DISPLAY_DIM),
        meta: ImageMetadata {
            format_name: raw.format_name,
            orig_width: orig_w,
            orig_height: orig_h,
            display_width: w,
            display_height: h,
            color_type: "RGB16→sRGB8 (Sensor RAW)".to_string(),
            has_alpha: false,
            frame_count: 1,
            is_animated: false,
            frames_truncated: false,
            decode_ms,
            downscaled_for_gpu: raw.downscaled,
            raw_is_preview: false,
            raw_preview_dims: None,
            modified_text,
            icc_profile_name: None,
            exif: exif_summary.fields,
            histogram,
        },
    })
}

/// Scales `(w, h)` proportionally so the long edge does not exceed `max_dim`.
pub fn cap_dims_preserve_aspect(w: u32, h: u32, max_dim: u32) -> (u32, u32) {
    if w == 0 || h == 0 || w.max(h) <= max_dim {
        return (w, h);
    }
    let scale = max_dim as f64 / w.max(h) as f64;
    let nw = ((w as f64 * scale).round() as u32).max(1);
    let nh = ((h as f64 * scale).round() as u32).max(1);
    (nw, nh)
}

/// Fast aspect-fit thumbnail created directly from an already-decoded BGRA frame (zero disk re-read!).
/// Uses 4-tap stratified BGRA sampling (`~0.1ms` for 128px output regardless of 4K/8K source size).
pub fn thumbnail_from_decoded(decoded: &DecodedImage, max_dim: u32) -> Option<Arc<RenderImage>> {
    let bytes = decoded.render_image.as_bytes(0)?;
    let (w, h) = (decoded.width, decoded.height);
    if w == 0 || h == 0 || max_dim == 0 {
        return None;
    }
    let scale = (max_dim as f32 / w.max(h) as f32).min(1.0);
    let nw = ((w as f32 * scale).round() as u32).max(1) as usize;
    let nh = ((h as f32 * scale).round() as u32).max(1) as usize;
    let sw = w as usize;
    let sh = h as usize;
    let stride = sw.checked_mul(4)?;
    if bytes.len() < sh.checked_mul(stride)? {
        return None;
    }
    let mut x_taps = Vec::with_capacity(nw);
    for dx in 0..nw {
        let x0 = (dx * sw) / nw;
        let x1 = (((dx + 1) * sw) / nw).max(x0 + 1).min(sw);
        let xa = (x0 + (x1 - x0) / 4).min(sw - 1) * 4;
        let xb = (x0 + ((x1 - x0) * 3) / 4).min(sw - 1) * 4;
        x_taps.push((xa, xb));
    }
    let mut out = vec![0u8; nw * nh * 4];
    for dy in 0..nh {
        let y0 = (dy * sh) / nh;
        let y1 = (((dy + 1) * sh) / nh).max(y0 + 1).min(sh);
        let ya = (y0 + (y1 - y0) / 4).min(sh - 1) * stride;
        let yb = (y0 + ((y1 - y0) * 3) / 4).min(sh - 1) * stride;
        let row_a = &bytes[ya..ya + stride];
        let row_b = &bytes[yb..yb + stride];
        let dst_row = &mut out[dy * nw * 4..(dy + 1) * nw * 4];
        for (px, &(xa, xb)) in dst_row.as_chunks_mut::<4>().0.iter_mut().zip(x_taps.iter()) {
            px[0] =
                ((row_a[xa] as u32 + row_a[xb] as u32 + row_b[xa] as u32 + row_b[xb] as u32 + 2)
                    >> 2) as u8;
            px[1] = ((row_a[xa + 1] as u32
                + row_a[xb + 1] as u32
                + row_b[xa + 1] as u32
                + row_b[xb + 1] as u32
                + 2)
                >> 2) as u8;
            px[2] = ((row_a[xa + 2] as u32
                + row_a[xb + 2] as u32
                + row_b[xa + 2] as u32
                + row_b[xb + 2] as u32
                + 2)
                >> 2) as u8;
            px[3] = ((row_a[xa + 3] as u32
                + row_a[xb + 3] as u32
                + row_b[xa + 3] as u32
                + row_b[xb + 3] as u32
                + 2)
                >> 2) as u8;
        }
    }
    let thumb = RgbaImage::from_raw(nw as u32, nh as u32, out)?;
    Some(Arc::new(RenderImage::new(smallvec::smallvec![Frame::new(
        thumb
    )])))
}

/// Strictly `<1ms` fast-only thumbnail extractor (embedded EXIF IFD1 JPEG thumbnail via 256 KB
/// prefix read). Returns `None` without ever performing a full-resolution decode so thumbnail
/// workers can run this tier concurrently with active/prefetch 33-60MP decodes at zero contention.
pub fn decode_thumbnail_fast_only(path: &Path, max_dim: u32) -> Option<Arc<RenderImage>> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if matches!(ext.as_str(), "jpg" | "jpeg" | "jpe" | "jfif") {
        let mut rgba = extract_jpeg_exif_thumbnail(path, max_dim)?;
        rgba_to_bgra_in_place(rgba.as_mut());
        return Some(Arc::new(RenderImage::new(smallvec::smallvec![Frame::new(
            rgba
        )])));
    }
    None
}

/// Fast aspect-fit thumbnail decoded to BGRA `RenderImage` (never decodes extra animation frames!).
///
/// For camera JPEGs (Sony/Canon/Nikon/iPhone), tries a 128 KB prefix read to extract the
/// embedded EXIF IFD1 JPEG thumbnail first (20x-100x faster than decoding a 33MP photo),
/// and always downscales with fast `Triangle` filtering before applying EXIF rotation.
pub fn decode_thumbnail(path: &Path, max_dim: u32) -> Result<Arc<RenderImage>> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let mut rgba = match ext.as_str() {
        "svg" | "svgz" => decode_svg(path, ext == "svgz", max_dim)?.0,
        "jxl" => {
            let (full, _, _, _) = decode_jxl(path)?;
            resize_fit(full, max_dim)
        }
        _ if is_supported_raw(path) => decode_raw_thumbnail(path, max_dim)?,
        _ if is_wic_modern_ext(&ext) => {
            let orient = read_exif_orientation(path);
            let bgra = decode_wic_thumbnail_with_orientation(path, max_dim, orient)?;
            return Ok(Arc::new(RenderImage::new(smallvec::smallvec![Frame::new(
                bgra
            )])));
        }
        "jpg" | "jpeg" | "jpe" | "jfif" => {
            if let Some(exif_thumb) = extract_jpeg_exif_thumbnail(path, max_dim) {
                exif_thumb
            } else {
                let orient = read_exif_orientation(path);
                let reader = open_image_reader(path, &ext)?;
                let img = reader
                    .decode()
                    .with_context(|| format!("缩略图解码失败: {}", path.display()))?;
                // Resize FIRST on fast Triangle filter, then rotate the tiny thumbnail!
                let small = resize_fit(img.into_rgba8(), max_dim);
                if orient != 1 {
                    apply_orientation_dyn(DynamicImage::ImageRgba8(small), orient).into_rgba8()
                } else {
                    small
                }
            }
        }
        _ => {
            let orient = read_exif_orientation(path);
            let reader = open_image_reader(path, &ext)?;
            let img = reader
                .decode()
                .with_context(|| format!("缩略图解码失败: {}", path.display()))?;
            let small = resize_fit(img.into_rgba8(), max_dim);
            if orient != 1 {
                apply_orientation_dyn(DynamicImage::ImageRgba8(small), orient).into_rgba8()
            } else {
                small
            }
        }
    };

    rgba_to_bgra_in_place(rgba.as_mut());
    Ok(Arc::new(RenderImage::new(smallvec::smallvec![Frame::new(
        rgba
    )])))
}

/// Decodes a compact grayscale thumbnail `(width, height, luma8)` for fast sharpness scoring
/// and perceptual hashing without allocating GPU textures.
pub fn decode_thumbnail_luma(path: &Path, max_dim: u32) -> Result<(u32, u32, Vec<u8>)> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let (w, h, pixels, is_bgra) = match ext.as_str() {
        "svg" | "svgz" => {
            let img = decode_svg(path, ext == "svgz", max_dim)?.0;
            let (w, h) = img.dimensions();
            (w, h, img.into_raw(), false)
        }
        "jxl" => {
            let (full, _, _, _) = decode_jxl(path)?;
            let small = resize_fit(full, max_dim);
            let (w, h) = small.dimensions();
            (w, h, small.into_raw(), false)
        }
        _ if is_supported_raw(path) => {
            let img = decode_raw_thumbnail(path, max_dim)?;
            let (w, h) = img.dimensions();
            (w, h, img.into_raw(), false)
        }
        _ if is_wic_modern_ext(&ext) => {
            let orient = read_exif_orientation(path);
            let bgra = decode_wic_thumbnail_with_orientation(path, max_dim, orient)?;
            let (w, h) = bgra.dimensions();
            (w, h, bgra.into_raw(), true)
        }
        "jpg" | "jpeg" | "jpe" | "jfif" => {
            let img = if let Some(exif_thumb) = extract_jpeg_exif_thumbnail(path, max_dim) {
                exif_thumb
            } else {
                let orient = read_exif_orientation(path);
                let reader = open_image_reader(path, &ext)?;
                let dec = reader
                    .decode()
                    .with_context(|| format!("缩略图解码失败: {}", path.display()))?;
                let small = resize_fit(dec.into_rgba8(), max_dim);
                if orient != 1 {
                    apply_orientation_dyn(DynamicImage::ImageRgba8(small), orient).into_rgba8()
                } else {
                    small
                }
            };
            let (w, h) = img.dimensions();
            (w, h, img.into_raw(), false)
        }
        _ => {
            let orient = read_exif_orientation(path);
            let reader = open_image_reader(path, &ext)?;
            let dec = reader
                .decode()
                .with_context(|| format!("缩略图解码失败: {}", path.display()))?;
            let small = resize_fit(dec.into_rgba8(), max_dim);
            let img = if orient != 1 {
                apply_orientation_dyn(DynamicImage::ImageRgba8(small), orient).into_rgba8()
            } else {
                small
            };
            let (w, h) = img.dimensions();
            (w, h, img.into_raw(), false)
        }
    };

    let mut luma = Vec::with_capacity((w as usize).saturating_mul(h as usize));
    for px in pixels.as_chunks::<4>().0 {
        let (r, g, b) = if is_bgra {
            (px[2] as u32, px[1] as u32, px[0] as u32)
        } else {
            (px[0] as u32, px[1] as u32, px[2] as u32)
        };
        // Fast BT.709 integer luma approximation: (54*R + 183*G + 19*B) >> 8
        luma.push(((54 * r + 183 * g + 19 * b) >> 8) as u8);
    }
    Ok((w, h, luma))
}

/// Extracts an embedded EXIF IFD1 JPEG thumbnail by reading at most the first 256 KB of a JPEG
/// (accommodating Sony/Canon/Lightroom JPEGs with larger XMP/ICC/MakerNote headers before IFD1/SOF).
fn extract_jpeg_exif_thumbnail(path: &Path, max_dim: u32) -> Option<RgbaImage> {
    let mut file = fs::File::open(path).ok()?;
    let mut head = vec![0u8; 256 * 1024];
    let mut n = 0usize;
    while n < head.len() {
        match file.read(&mut head[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    head.truncate(n);
    extract_jpeg_exif_thumbnail_bytes(&head, max_dim)
}

fn crop_exif_thumb_letterbox(img: RgbaImage, primary_w: u32, primary_h: u32) -> RgbaImage {
    let (tw, th) = img.dimensions();
    if primary_w == 0 || primary_h == 0 || tw < 32 || th < 32 {
        return img;
    }
    let primary_ar = primary_w as f32 / primary_h as f32;
    let thumb_ar = tw as f32 / th as f32;
    // Many cameras (Sony/Canon/Nikon) embed 160x120 (4:3) EXIF thumbnails with black
    // letterbox bars for 3:2 or 16:9 photos. Crop those bars so preview & filmstrip match
    // the true photo aspect ratio without width jumps.
    if primary_ar > thumb_ar * 1.04 {
        let crop_h = ((tw as f32 / primary_ar).round() as u32).clamp(1, th);
        let margin = (th.saturating_sub(crop_h)) / 2;
        if margin >= 2 && crop_h >= 32 {
            let mut sum = 0u64;
            let mut count = 0u64;
            for y in (0..margin).chain((th - margin)..th) {
                for x in (0..tw).step_by(2) {
                    let p = img.get_pixel(x, y);
                    sum += p[0] as u64 + p[1] as u64 + p[2] as u64;
                    count += 3;
                }
            }
            if count > 0 && (sum / count) < 28 {
                return image::imageops::crop_imm(&img, 0, margin, tw, crop_h).to_image();
            }
        }
    } else if thumb_ar > primary_ar * 1.04 {
        let crop_w = ((th as f32 * primary_ar).round() as u32).clamp(1, tw);
        let margin = (tw.saturating_sub(crop_w)) / 2;
        if margin >= 2 && crop_w >= 32 {
            let mut sum = 0u64;
            let mut count = 0u64;
            for y in (0..th).step_by(2) {
                for x in (0..margin).chain((tw - margin)..tw) {
                    let p = img.get_pixel(x, y);
                    sum += p[0] as u64 + p[1] as u64 + p[2] as u64;
                    count += 3;
                }
            }
            if count > 0 && (sum / count) < 28 {
                return image::imageops::crop_imm(&img, margin, 0, crop_w, th).to_image();
            }
        }
    }
    img
}

fn extract_jpeg_exif_thumbnail_bytes(head: &[u8], max_dim: u32) -> Option<RgbaImage> {
    if head.len() < 32 || head[0] != 0xFF || head[1] != 0xD8 {
        return None;
    }
    let mut pos = 2usize;
    let mut found_thumb: Option<(&[u8], u32)> = None;
    let mut primary_dims: Option<(u32, u32)> = None;
    while pos + 4 <= head.len() {
        if head[pos] != 0xFF {
            break;
        }
        while pos < head.len() && head[pos] == 0xFF {
            pos += 1;
        }
        if pos >= head.len() {
            break;
        }
        let marker = head[pos];
        pos += 1;
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if matches!(marker, 0x01 | 0xD0..=0xD7) {
            continue;
        }
        if pos + 2 > head.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([head[pos], head[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > head.len() {
            break;
        }
        let seg = &head[pos + 2..pos + seg_len];
        if found_thumb.is_none() && marker == 0xE1 && seg.len() > 14 && &seg[..6] == b"Exif\0\0" {
            let tiff = &seg[6..];
            let le = match &tiff[0..2] {
                b"II" => Some(true),
                b"MM" => Some(false),
                _ => None,
            };
            if let Some(le) = le {
                let rd16 = |o: usize| -> Option<u16> {
                    let b = tiff.get(o..o + 2)?;
                    Some(if le {
                        u16::from_le_bytes([b[0], b[1]])
                    } else {
                        u16::from_be_bytes([b[0], b[1]])
                    })
                };
                let rd32 = |o: usize| -> Option<u32> {
                    let b = tiff.get(o..o + 4)?;
                    Some(if le {
                        u32::from_le_bytes([b[0], b[1], b[2], b[3]])
                    } else {
                        u32::from_be_bytes([b[0], b[1], b[2], b[3]])
                    })
                };
                if rd16(2) == Some(42)
                    && let Some(ifd0) = rd32(4).map(|v| v as usize)
                    && let Some(count0) = rd16(ifd0).map(|v| v as usize)
                {
                    let mut primary_orient = 1u32;
                    for i in 0..count0.min(128) {
                        let e = ifd0 + 2 + i * 12;
                        if rd16(e) == Some(0x0112) {
                            if let Some(v) = rd16(e + 8).map(|v| v as u32)
                                && (1..=8).contains(&v)
                            {
                                primary_orient = v;
                            }
                            break;
                        }
                    }
                    if let Some(ifd1) = rd32(ifd0 + 2 + count0 * 12).map(|v| v as usize)
                        && ifd1 > 0
                        && ifd1 + 2 <= tiff.len()
                        && let Some(count1) = rd16(ifd1).map(|v| v as usize)
                    {
                        let mut thumb_off = None;
                        let mut thumb_len = None;
                        for i in 0..count1.min(128) {
                            let e = ifd1 + 2 + i * 12;
                            if e + 12 > tiff.len() {
                                break;
                            }
                            match rd16(e) {
                                Some(0x0201) => thumb_off = rd32(e + 8).map(|v| v as usize),
                                Some(0x0202) => thumb_len = rd32(e + 8).map(|v| v as usize),
                                _ => {}
                            }
                        }
                        if let (Some(off), Some(len)) = (thumb_off, thumb_len)
                            && len >= 512
                            && let Some(end) = off.checked_add(len)
                            && let Some(slice) = tiff.get(off..end)
                            && slice.starts_with(&[0xFF, 0xD8, 0xFF])
                        {
                            found_thumb = Some((slice, primary_orient));
                        }
                    }
                }
            }
        } else if primary_dims.is_none() && matches!(marker, 0xC0..=0xC3) && seg.len() >= 5 {
            let ph = u16::from_be_bytes([seg[1], seg[2]]) as u32;
            let pw = u16::from_be_bytes([seg[3], seg[4]]) as u32;
            if pw > 0 && ph > 0 {
                primary_dims = Some((pw, ph));
            }
        }
        if found_thumb.is_some() && primary_dims.is_some() {
            break;
        }
        pos += seg_len;
    }

    let (slice, primary_orient) = found_thumb?;
    let img = image::load_from_memory_with_format(slice, ImageFormat::Jpeg).ok()?;
    let (tw, th) = (img.width(), img.height());
    // Reject tiny blurry thumbnails (<96px long edge) so filmstrip stays crisp.
    if tw.max(th) < 96 {
        return None;
    }
    let rgba = if let Some((pw, ph)) = primary_dims {
        crop_exif_thumb_letterbox(img.into_rgba8(), pw, ph)
    } else {
        img.into_rgba8()
    };
    let small = resize_fit(rgba, max_dim);
    Some(if primary_orient != 1 {
        apply_orientation_dyn(DynamicImage::ImageRgba8(small), primary_orient).into_rgba8()
    } else {
        small
    })
}

/// Fused single-pass `RGB8 -> BGRA8` conversion with single-write memory bandwidth,
/// parallelized via Rayon across up to 4 bands on large (≥4 MP) images.
pub fn rgb8_to_bgra8_fused(rgb: &image::RgbImage) -> RgbaImage {
    let (w, h) = rgb.dimensions();
    let wi = w as usize;
    let hi = h as usize;
    let src = rgb.as_raw();
    let src_row_bytes = wi * 3;
    let dst_row_bytes = wi * 4;
    let total_bytes = hi * dst_row_bytes;
    let mut dst = vec![0u8; total_bytes];
    let threads = fast_pixel_threads(wi.saturating_mul(hi));
    let bands = threads.max(1).min(hi.max(1));
    let rows_per = hi.div_ceil(bands);
    let convert_band = |dslice: &mut [u8], y0: usize| {
        for (i, out_row) in dslice.chunks_exact_mut(dst_row_bytes).enumerate() {
            let sy = y0 + i;
            let in_row = &src[sy * src_row_bytes..(sy + 1) * src_row_bytes];
            for (out_px, s) in out_row
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(in_row.as_chunks::<3>().0.iter())
            {
                out_px[0] = s[2];
                out_px[1] = s[1];
                out_px[2] = s[0];
                out_px[3] = 255;
            }
        }
    };
    if bands <= 1 || hi == 0 {
        convert_band(&mut dst, 0);
    } else {
        dst.par_chunks_mut(rows_per * dst_row_bytes)
            .enumerate()
            .for_each(|(band_idx, hd)| {
                convert_band(hd, band_idx * rows_per);
            });
    }
    RgbaImage::from_raw(w, h, dst).expect("fused bgra buffer matches dimensions")
}

fn fast_pixel_threads(src_pixels: usize) -> usize {
    if src_pixels < 4_000_000 {
        return 1;
    }
    let max_t = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 4);
    match ACTIVE_FULL_DECODES.load(Ordering::Relaxed) {
        0 | 1 => max_t,
        2 => max_t.min(2),
        _ => 1,
    }
}

/// Fused single-pass EXIF orientation + `RGB8 -> BGRA8` with 32x32 cache-tiled transpose.
/// Eliminates the full-frame intermediate `RgbImage` allocation on portrait camera photos
/// and parallelizes large (≥4 MP) rotations across up to 4 scoped worker threads.
pub fn rgb8_oriented_to_bgra8(rgb: &image::RgbImage, orientation: u32) -> Option<RgbaImage> {
    if !matches!(orientation, 1 | 3 | 6 | 8) {
        return None;
    }
    if orientation == 1 {
        return Some(rgb8_to_bgra8_fused(rgb));
    }
    let (w, h) = rgb.dimensions();
    let threads = fast_pixel_threads((w as usize).saturating_mul(h as usize));
    rgb8_oriented_to_bgra8_threads(rgb, orientation, threads)
}

fn rgb8_oriented_to_bgra8_threads(
    rgb: &image::RgbImage,
    orientation: u32,
    threads: usize,
) -> Option<RgbaImage> {
    let (w, h) = rgb.dimensions();
    let wi = w as usize;
    let hi = h as usize;
    let stride_bytes = wi.checked_mul(3)?;
    let src = rgb.as_raw();
    if src.len() < hi.checked_mul(stride_bytes)? {
        return None;
    }
    if orientation == 3 {
        let row_bytes = wi.checked_mul(4)?;
        let mut dst = vec![0u8; hi.checked_mul(row_bytes)?];
        let bands = threads.max(1).min(hi.max(1));
        let rows_per = hi.div_ceil(bands);
        let run = |dslice: &mut [u8], y0: usize| {
            for (i, out_row) in dslice.chunks_exact_mut(row_bytes).enumerate() {
                let sy = hi - 1 - (y0 + i);
                let in_row = &src[sy * stride_bytes..(sy + 1) * stride_bytes];
                for (out_px, sp) in out_row
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(in_row.as_chunks::<3>().0.iter().rev())
                {
                    out_px[0] = sp[2];
                    out_px[1] = sp[1];
                    out_px[2] = sp[0];
                    out_px[3] = 255;
                }
            }
        };
        if bands <= 1 {
            run(&mut dst, 0);
        } else {
            let band_bytes = rows_per * row_bytes;
            dst.par_chunks_mut(band_bytes)
                .enumerate()
                .for_each(|(band_idx, hd)| {
                    run(hd, band_idx * rows_per);
                });
        }
        return RgbaImage::from_raw(w, h, dst);
    }

    let (ow, oh) = (hi, wi);
    let total_bytes = ow.checked_mul(oh)?.checked_mul(4)?;
    let mut dst = vec![0u8; total_bytes];
    // SAFETY: Different tile-row bands operate on strictly disjoint `y` ranges.
    // For CW90 (orient=6), column `dx = hi - 1 - y`; for CCW90 (orient=8), column `dx = y`.
    // Thus no two bands ever write the same destination byte offset.
    let dst_ptr = dst.as_mut_ptr() as usize;
    const TILE: usize = 32;
    let tile_rows = hi.div_ceil(TILE);
    let bands = threads.max(1).min(tile_rows.max(1));
    let per_band = tile_rows.div_ceil(bands);
    let cw90 = orientation == 6;
    let run_band = |t0: usize, t1: usize| {
        let mut by = t0 * TILE;
        let by_lim = (t1 * TILE).min(hi);
        while by < by_lim {
            let y_end = (by + TILE).min(hi);
            let mut bx = 0;
            while bx < wi {
                let x_end = (bx + TILE).min(wi);
                for y in by..y_end {
                    let row = &src[y * stride_bytes..(y + 1) * stride_bytes];
                    let dx = if cw90 { hi - 1 - y } else { y };
                    for x in bx..x_end {
                        let si = x * 3;
                        let px = u32::from_le_bytes([row[si + 2], row[si + 1], row[si], 255]);
                        let dy = if cw90 { x } else { wi - 1 - x };
                        let di = (dy * ow + dx) * 4;
                        unsafe {
                            std::ptr::write_unaligned((dst_ptr + di) as *mut u32, px);
                        }
                    }
                }
                bx += TILE;
            }
            by += TILE;
        }
    };
    if bands <= 1 {
        run_band(0, tile_rows);
    } else {
        (0..bands).into_par_iter().for_each(|band_idx| {
            let b = band_idx * per_band;
            if b < tile_rows {
                let e = (b + per_band).min(tile_rows);
                run_band(b, e);
            }
        });
    }
    RgbaImage::from_raw(ow as u32, oh as u32, dst)
}

/// Ultra-fast division-free 2x2 stratified downsample + EXIF orientation (`1/3/6/8`) + `RGB8 -> BGRA8`.
/// Reads only 4 taps per output pixel (`>> 2`, zero integer divisions), hoists source row slices to
/// eliminate per-pixel bounds checks, uses 32x32 cache tiling for 90°/270° rotations, and parallelizes
/// large (≥4 MP) images across up to 4 scoped worker threads.
pub fn rgb8_downsample_oriented_to_bgra8(
    rgb: &image::RgbImage,
    orientation: u32,
    max_dim: u32,
) -> Option<RgbaImage> {
    if !matches!(orientation, 1 | 3 | 6 | 8) || max_dim == 0 {
        return None;
    }
    let (sw, sh) = rgb.dimensions();
    if sw == 0 || sh == 0 {
        return None;
    }
    if sw <= max_dim && sh <= max_dim {
        return rgb8_oriented_to_bgra8(rgb, orientation);
    }
    let threads = fast_pixel_threads((sw as usize).saturating_mul(sh as usize));
    rgb8_downsample_oriented_to_bgra8_threads(rgb, orientation, max_dim, threads)
}

fn rgb8_downsample_oriented_to_bgra8_threads(
    rgb: &image::RgbImage,
    orientation: u32,
    max_dim: u32,
    threads: usize,
) -> Option<RgbaImage> {
    let (sw, sh) = rgb.dimensions();
    let scale = max_dim as f32 / sw.max(sh) as f32;
    let nw = ((sw as f32 * scale).round() as u32).max(1) as usize;
    let nh = ((sh as f32 * scale).round() as u32).max(1) as usize;
    let sw_u = sw as usize;
    let sh_u = sh as usize;
    let stride_bytes = sw_u.checked_mul(3)?;
    let (ow, oh) = if matches!(orientation, 6 | 8) {
        (nh, nw)
    } else {
        (nw, nh)
    };
    let row_bytes = ow.checked_mul(4)?;
    let total_bytes = oh.checked_mul(row_bytes)?;
    let src = rgb.as_raw();
    if src.len() < sh_u.checked_mul(stride_bytes)? {
        return None;
    }

    let mut x_taps: Vec<(usize, usize)> = Vec::with_capacity(nw);
    for dx in 0..nw {
        let x0 = (dx * sw_u) / nw;
        let x1 = (((dx + 1) * sw_u) / nw).max(x0 + 1).min(sw_u);
        let xa = (x0 + (x1 - x0) / 4).min(sw_u - 1);
        let xb = (x0 + ((x1 - x0) * 3) / 4).min(sw_u - 1);
        x_taps.push((xa * 3, xb * 3));
    }

    let mut y_taps: Vec<(usize, usize)> = Vec::with_capacity(nh);
    for dy in 0..nh {
        let y0 = (dy * sh_u) / nh;
        let y1 = (((dy + 1) * sh_u) / nh).max(y0 + 1).min(sh_u);
        let ya = (y0 + (y1 - y0) / 4).min(sh_u - 1);
        let yb = (y0 + ((y1 - y0) * 3) / 4).min(sh_u - 1);
        y_taps.push((ya * stride_bytes, yb * stride_bytes));
    }

    let mut dst = vec![0u8; total_bytes];
    if orientation == 1 || orientation == 3 {
        let rev = orientation == 3;
        let bands = threads.max(1).min(nh.max(1));
        let rows_per = nh.div_ceil(bands);
        let xt = &x_taps;
        let yt = &y_taps;
        let run = |dslice: &mut [u8], y0: usize| {
            for (i, out_row) in dslice.chunks_exact_mut(row_bytes).enumerate() {
                let sy_idx = if rev { nh - 1 - (y0 + i) } else { y0 + i };
                let (ra, rb) = yt[sy_idx];
                let row_a = &src[ra..ra + stride_bytes];
                let row_b = &src[rb..rb + stride_bytes];
                if rev {
                    for (out_px, &(xa, xb)) in out_row
                        .as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .zip(xt.iter().rev())
                    {
                        let r = ((row_a[xa] as u32
                            + row_a[xb] as u32
                            + row_b[xa] as u32
                            + row_b[xb] as u32
                            + 2)
                            >> 2) as u8;
                        let g = ((row_a[xa + 1] as u32
                            + row_a[xb + 1] as u32
                            + row_b[xa + 1] as u32
                            + row_b[xb + 1] as u32
                            + 2)
                            >> 2) as u8;
                        let b = ((row_a[xa + 2] as u32
                            + row_a[xb + 2] as u32
                            + row_b[xa + 2] as u32
                            + row_b[xb + 2] as u32
                            + 2)
                            >> 2) as u8;
                        out_px[0] = b;
                        out_px[1] = g;
                        out_px[2] = r;
                        out_px[3] = 255;
                    }
                } else {
                    for (out_px, &(xa, xb)) in
                        out_row.as_chunks_mut::<4>().0.iter_mut().zip(xt.iter())
                    {
                        let r = ((row_a[xa] as u32
                            + row_a[xb] as u32
                            + row_b[xa] as u32
                            + row_b[xb] as u32
                            + 2)
                            >> 2) as u8;
                        let g = ((row_a[xa + 1] as u32
                            + row_a[xb + 1] as u32
                            + row_b[xa + 1] as u32
                            + row_b[xb + 1] as u32
                            + 2)
                            >> 2) as u8;
                        let b = ((row_a[xa + 2] as u32
                            + row_a[xb + 2] as u32
                            + row_b[xa + 2] as u32
                            + row_b[xb + 2] as u32
                            + 2)
                            >> 2) as u8;
                        out_px[0] = b;
                        out_px[1] = g;
                        out_px[2] = r;
                        out_px[3] = 255;
                    }
                }
            }
        };
        if bands <= 1 {
            run(&mut dst, 0);
        } else {
            let band_bytes = rows_per * row_bytes;
            dst.par_chunks_mut(band_bytes)
                .enumerate()
                .for_each(|(band_idx, hd)| {
                    run(hd, band_idx * rows_per);
                });
        }
        return RgbaImage::from_raw(ow as u32, oh as u32, dst);
    }

    // 32x32 cache-tiled transpose for 90° CW (6) and 90° CCW (8).
    // SAFETY: Different tile-row bands operate on strictly disjoint `dy` ranges.
    // For CW90 (orient=6), column `tx = nh - 1 - dy`; for CCW90 (orient=8), column `tx = dy`.
    // Thus no two bands ever write the same destination byte offset.
    let dst_ptr = dst.as_mut_ptr() as usize;
    const TILE: usize = 32;
    let tile_rows = nh.div_ceil(TILE);
    let bands = threads.max(1).min(tile_rows.max(1));
    let per_band = tile_rows.div_ceil(bands);
    let cw90 = orientation == 6;
    let xt = &x_taps;
    let yt = &y_taps;
    let run_band = |t0: usize, t1: usize| {
        let mut by = t0 * TILE;
        let by_lim = (t1 * TILE).min(nh);
        while by < by_lim {
            let y_end = (by + TILE).min(nh);
            let mut bx = 0;
            while bx < nw {
                let x_end = (bx + TILE).min(nw);
                for (dy, &(ra, rb)) in yt[by..y_end].iter().enumerate().map(|(i, v)| (by + i, v)) {
                    let row_a = &src[ra..ra + stride_bytes];
                    let row_b = &src[rb..rb + stride_bytes];
                    let tx = if cw90 { nh - 1 - dy } else { dy };
                    for (dx, &(xa, xb)) in
                        xt[bx..x_end].iter().enumerate().map(|(i, v)| (bx + i, v))
                    {
                        let r = ((row_a[xa] as u32
                            + row_a[xb] as u32
                            + row_b[xa] as u32
                            + row_b[xb] as u32
                            + 2)
                            >> 2) as u8;
                        let g = ((row_a[xa + 1] as u32
                            + row_a[xb + 1] as u32
                            + row_b[xa + 1] as u32
                            + row_b[xb + 1] as u32
                            + 2)
                            >> 2) as u8;
                        let b = ((row_a[xa + 2] as u32
                            + row_a[xb + 2] as u32
                            + row_b[xa + 2] as u32
                            + row_b[xb + 2] as u32
                            + 2)
                            >> 2) as u8;
                        let px = u32::from_le_bytes([b, g, r, 255]);
                        let ty = if cw90 { dx } else { nw - 1 - dx };
                        let di = (ty * ow + tx) * 4;
                        unsafe {
                            std::ptr::write_unaligned((dst_ptr + di) as *mut u32, px);
                        }
                    }
                }
                bx += TILE;
            }
            by += TILE;
        }
    };
    if bands <= 1 {
        run_band(0, tile_rows);
    } else {
        (0..bands).into_par_iter().for_each(|band_idx| {
            let b = band_idx * per_band;
            if b < tile_rows {
                let e = (b + per_band).min(tile_rows);
                run_band(b, e);
            }
        });
    }
    RgbaImage::from_raw(ow as u32, oh as u32, dst)
}

/// Converts a `DynamicImage` directly into display-capped BGRA8, using fused RGB8->BGRA8 when opaque.
pub fn dynamic_to_bgra_capped(
    img: DynamicImage,
    max_dim: u32,
) -> (RgbaImage, u32, u32, bool, bool) {
    let has_alpha_type = img.color().has_alpha();
    match img {
        DynamicImage::ImageRgb8(rgb) => {
            let (w, h) = rgb.dimensions();
            if w <= max_dim && h <= max_dim {
                let bgra = rgb8_to_bgra8_fused(&rgb);
                return (bgra, w, h, false, false);
            }
            let scale = max_dim as f32 / w.max(h) as f32;
            let nw = ((w as f32 * scale).round() as u32).max(1);
            let nh = ((h as f32 * scale).round() as u32).max(1);
            let resized = image::imageops::resize(&rgb, nw, nh, FilterType::Triangle);
            let bgra = rgb8_to_bgra8_fused(&resized);
            (bgra, nw, nh, false, true)
        }
        other => {
            let rgba_raw = other.into_rgba8();
            let (mut rgba, downscaled) = cap_display_size(rgba_raw, max_dim);
            let (disp_w, disp_h) = rgba.dimensions();
            let has_alpha = has_alpha_type && detect_has_alpha(rgba.as_raw());
            rgba_to_bgra_in_place(rgba.as_mut());
            (rgba, disp_w, disp_h, has_alpha, downscaled)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ViewTransform {
    /// Clockwise rotation in 90-degree increments: 0, 1, 2, 3.
    pub quarter_turns: u8,
    pub flip_h: bool,
    pub flip_v: bool,
}

impl ViewTransform {
    pub fn is_identity(self) -> bool {
        self.quarter_turns % 4 == 0 && !self.flip_h && !self.flip_v
    }

    pub fn rotate_cw(&mut self) {
        self.quarter_turns = (self.quarter_turns + 1) % 4;
    }

    pub fn rotate_ccw(&mut self) {
        self.quarter_turns = (self.quarter_turns + 3) % 4;
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Applies `ViewTransform` to every frame of a BGRA `RenderImage`, returning a fresh `Arc<RenderImage>` and `(w, h)`.
pub fn apply_view_transform(
    base: &DecodedImage,
    transform: ViewTransform,
) -> (Arc<RenderImage>, u32, u32) {
    if transform.is_identity() {
        return (base.render_image.clone(), base.width, base.height);
    }

    let frame_count = base.render_image.frame_count();
    let mut out_frames: SmallVec<[Frame; 1]> = SmallVec::with_capacity(frame_count);
    let mut out_w = base.width;
    let mut out_h = base.height;

    for i in 0..frame_count {
        let Some(src) = base.render_image.as_bytes(i) else {
            continue;
        };
        let (buf, w, h) = transform_bgra_buffer(src, base.width, base.height, transform);
        out_w = w;
        out_h = h;
        let delay_ms = base.frame_delays_ms.get(i).copied().unwrap_or(0).max(1);
        let delay = Delay::from_numer_denom_ms(delay_ms, 1);
        let img = RgbaImage::from_raw(w, h, buf).expect("transformed buffer matches dimensions");
        out_frames.push(Frame::from_parts(img, 0, 0, delay));
    }

    (Arc::new(RenderImage::new(out_frames)), out_w, out_h)
}

/// Encodes the given frame of a BGRA `RenderImage` to PNG bytes (for clipboard copy or save).
pub fn encode_frame_to_png_bytes(img: &RenderImage, frame_index: usize) -> Result<Vec<u8>> {
    let sz = img.size(frame_index);
    let w = sz.width.0.max(0) as u32;
    let h = sz.height.0.max(0) as u32;
    let bgra = img
        .as_bytes(frame_index)
        .ok_or_else(|| anyhow!("无效帧索引"))?;
    let mut rgba = bgra.to_vec();
    rgba_to_bgra_in_place(&mut rgba); // symmetric R <-> B swap
    let mut out = Vec::new();
    let encoder = png::Encoder::new(&mut out, w, h);
    let mut png_enc = encoder;
    png_enc.set_color(png::ColorType::Rgba);
    png_enc.set_depth(png::BitDepth::Eight);
    let mut writer = png_enc.write_header()?;
    writer.write_image_data(&rgba)?;
    drop(writer);
    Ok(out)
}

/// Saves the current BGRA frame atomically to disk using the format implied by `dest` extension
/// (defaults to PNG; JPEG uses quality 95 for clean photographic exports).
pub fn save_frame_to_path(img: &RenderImage, frame_index: usize, dest: &Path) -> Result<()> {
    let sz = img.size(frame_index);
    let w = sz.width.0.max(0) as u32;
    let h = sz.height.0.max(0) as u32;
    let bgra = img
        .as_bytes(frame_index)
        .ok_or_else(|| anyhow!("无效帧索引"))?;
    let mut rgba = bgra.to_vec();
    rgba_to_bgra_in_place(&mut rgba);
    let rgba_img = RgbaImage::from_raw(w, h, rgba).ok_or_else(|| anyhow!("像素缓冲尺寸异常"))?;

    let ext = dest
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let parent = dest.parent().unwrap_or_else(|| Path::new("."));
    let file_name = dest
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("export");
    let seq = SAVE_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = parent.join(format!(
        ".{file_name}.{}.{seq}.lumeview.tmp",
        std::process::id()
    ));

    let write_res =
        (|| -> Result<()> {
            match ext.as_str() {
                "jpg" | "jpeg" => {
                    let rgb = flatten_rgba_on_white(&rgba_img);
                    let file = fs::File::create(&tmp_path)?;
                    let mut enc = JpegEncoder::new_with_quality(BufWriter::new(file), 95);
                    enc.encode_image(&rgb)?;
                }
                "bmp" => flatten_rgba_on_white(&rgba_img)
                    .save_with_format(&tmp_path, ImageFormat::Bmp)?,
                "webp" => DynamicImage::ImageRgba8(rgba_img)
                    .save_with_format(&tmp_path, ImageFormat::WebP)?,
                "tif" | "tiff" => DynamicImage::ImageRgba8(rgba_img)
                    .save_with_format(&tmp_path, ImageFormat::Tiff)?,
                _ => DynamicImage::ImageRgba8(rgba_img)
                    .save_with_format(&tmp_path, ImageFormat::Png)?,
            }
            Ok(())
        })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    if let Err(err) = fs::rename(&tmp_path, dest) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err.into());
    }
    Ok(())
}

/// Alpha-composites an RGBA image over opaque white for opaque export formats (JPEG/BMP).
fn flatten_rgba_on_white(rgba: &RgbaImage) -> image::RgbImage {
    let (w, h) = rgba.dimensions();
    let src = rgba.as_raw();
    let mut out = Vec::with_capacity((w as usize) * (h as usize) * 3);
    for px in src.as_chunks::<4>().0 {
        let a = px[3] as u16;
        if a == 255 {
            out.extend_from_slice(&px[0..3]);
        } else if a == 0 {
            out.extend_from_slice(&[255, 255, 255]);
        } else {
            let inv = 255 - a;
            out.push(((px[0] as u16 * a + 255 * inv + 127) / 255) as u8);
            out.push(((px[1] as u16 * a + 255 * inv + 127) / 255) as u8);
            out.push(((px[2] as u16 * a + 255 * inv + 127) / 255) as u8);
        }
    }
    image::RgbImage::from_raw(w, h, out).expect("flattened rgb buffer matches dimensions")
}

type DecodedFramesResult = (
    SmallVec<[Frame; 1]>,
    Vec<u32>,
    u32,
    u32,
    u32,
    u32,
    String,
    String,
    bool,
    bool,
    bool,
);

fn open_image_reader(path: &Path, ext: &str) -> Result<ImageReader<BufReader<fs::File>>> {
    let file = fs::File::open(path).with_context(|| format!("无法打开文件: {}", path.display()))?;
    let reader = ImageReader::new(BufReader::with_capacity(128 * 1024, file))
        .with_guessed_format()
        .with_context(|| format!("无法识别图片格式: {}", path.display()))?;
    if reader.format().is_some() {
        return Ok(reader);
    }
    let file2 = fs::File::open(path)?;
    let mut reader2 = ImageReader::new(BufReader::with_capacity(128 * 1024, file2));
    if let Some(fmt) = ImageFormat::from_extension(ext) {
        reader2.set_format(fmt);
    }
    Ok(reader2)
}

fn finalize_single_dynamic(
    mut img: DynamicImage,
    fmt_name: String,
    orientation: u32,
    target_max_dim: u32,
    icc_bytes: Option<&[u8]>,
    icc_label_out: &mut Option<String>,
) -> DecodedFramesResult {
    let color_type = format!("{:?}", img.color());
    let (raw_w, raw_h) = (img.width(), img.height());
    let (orig_w, orig_h) = if matches!(orientation, 5..=8) {
        (raw_h, raw_w)
    } else {
        (raw_w, raw_h)
    };
    let icc_kind = icc_bytes.map(classify_icc_profile).unwrap_or(IccKind::None);
    // Keep opaque RGB8 photos on the single-pass fused 4-tap downsampler even when an ICC
    // profile is embedded: sRGB skips color conversion completely, while wide-gamut profiles
    // convert the already-downsampled BGRA buffer via the cached `moxcms` transform.
    if let DynamicImage::ImageRgb8(ref rgb) = img
        && let Some(mut bgra) = rgb8_downsample_oriented_to_bgra8(rgb, orientation, target_max_dim)
    {
        match icc_kind {
            IccKind::None => {}
            IccKind::Srgb => {
                *icc_label_out = Some("sRGB".to_string());
            }
            IccKind::Convert(_) => {
                if let Some(bytes) = icc_bytes {
                    *icc_label_out = apply_icc_to_srgb_bgra(bgra.as_mut(), bytes);
                }
            }
        }
        let (disp_w, disp_h) = bgra.dimensions();
        let downscaled = disp_w < orig_w || disp_h < orig_h;
        return (
            smallvec::smallvec![Frame::new(bgra)],
            vec![0],
            orig_w,
            orig_h,
            disp_w,
            disp_h,
            fmt_name,
            color_type,
            false,
            downscaled,
            false,
        );
    }
    // Resize before ICC/orientation on huge non-RGB8 images so wide-gamut transforms stay fast.
    if raw_w > target_max_dim || raw_h > target_max_dim {
        let scale = target_max_dim as f32 / raw_w.max(raw_h) as f32;
        let nw = ((raw_w as f32 * scale).round() as u32).max(1);
        let nh = ((raw_h as f32 * scale).round() as u32).max(1);
        img = img.resize_exact(nw, nh, FilterType::Triangle);
    }
    match icc_kind {
        IccKind::None => {}
        IccKind::Srgb => {
            *icc_label_out = Some("sRGB".to_string());
        }
        IccKind::Convert(_) => {
            if let Some(bytes) = icc_bytes {
                *icc_label_out = apply_icc_to_srgb(&mut img, bytes);
            }
        }
    }
    let oriented = apply_orientation_dyn(img, orientation);
    let (bgra, disp_w, disp_h, has_alpha, _) = dynamic_to_bgra_capped(oriented, target_max_dim);
    let downscaled = disp_w < orig_w || disp_h < orig_h;

    (
        smallvec::smallvec![Frame::new(bgra)],
        vec![0],
        orig_w,
        orig_h,
        disp_w,
        disp_h,
        fmt_name,
        color_type,
        has_alpha,
        downscaled,
        false,
    )
}

fn decode_raster_single(
    path: &Path,
    ext: &str,
    orientation: u32,
    target_max_dim: u32,
    icc_label_out: &mut Option<String>,
) -> Result<DecodedFramesResult> {
    let reader = open_image_reader(path, ext)?;
    let fmt_name = reader
        .format()
        .map(format_display_name)
        .unwrap_or_else(|| ext.to_ascii_uppercase());
    let mut dec = reader
        .into_decoder()
        .with_context(|| format!("图片解码器创建失败: {}", path.display()))?;
    let icc = dec.icc_profile().ok().flatten();
    let img = DynamicImage::from_decoder(dec)
        .with_context(|| format!("图片解码失败: {}", path.display()))?;
    Ok(finalize_single_dynamic(
        img,
        fmt_name,
        orientation,
        target_max_dim,
        icc.as_deref(),
        icc_label_out,
    ))
}

fn decode_gif_frames(path: &Path, orientation: u32) -> Result<DecodedFramesResult> {
    let file = fs::File::open(path)?;
    let mut decoder = GifDecoder::new(BufReader::with_capacity(128 * 1024, file))
        .with_context(|| format!("GIF 解码失败: {}", path.display()))?;
    let (gw, gh) = decoder.dimensions();
    check_safe_dimensions(gw, gh, "GIF")?;
    decoder
        .set_limits(safe_image_limits())
        .with_context(|| format!("GIF 安全限制检查失败: {}", path.display()))?;
    let mut frames_iter = decoder.into_frames();
    let (frames, delays, orig_w, orig_h, disp_w, disp_h, has_alpha, downscaled, truncated) =
        collect_animated_frames(&mut frames_iter, orientation)?;
    Ok((
        frames,
        delays,
        orig_w,
        orig_h,
        disp_w,
        disp_h,
        "GIF".to_string(),
        "RGBA8".to_string(),
        has_alpha,
        downscaled,
        truncated,
    ))
}

fn decode_webp_frames(
    path: &Path,
    orientation: u32,
    target_max_dim: u32,
    icc_label_out: &mut Option<String>,
) -> Result<DecodedFramesResult> {
    let file = fs::File::open(path)?;
    let mut decoder = WebPDecoder::new(BufReader::with_capacity(128 * 1024, file))
        .with_context(|| format!("WebP 解码失败: {}", path.display()))?;
    let (ww, wh) = decoder.dimensions();
    check_safe_dimensions(ww, wh, "WebP")?;
    decoder
        .set_limits(safe_image_limits())
        .with_context(|| format!("WebP 安全限制检查失败: {}", path.display()))?;
    if decoder.has_animation() {
        let mut frames_iter = decoder.into_frames();
        let (frames, delays, orig_w, orig_h, disp_w, disp_h, has_alpha, downscaled, truncated) =
            collect_animated_frames(&mut frames_iter, orientation)?;
        return Ok((
            frames,
            delays,
            orig_w,
            orig_h,
            disp_w,
            disp_h,
            "WebP 动图".to_string(),
            "RGBA8".to_string(),
            has_alpha,
            downscaled,
            truncated,
        ));
    }
    let icc = decoder.icc_profile().ok().flatten();
    let img = DynamicImage::from_decoder(decoder)
        .with_context(|| format!("WebP 静态图解码失败: {}", path.display()))?;
    Ok(finalize_single_dynamic(
        img,
        "WebP".to_string(),
        orientation,
        target_max_dim,
        icc.as_deref(),
        icc_label_out,
    ))
}

fn decode_png_or_apng(
    path: &Path,
    orientation: u32,
    target_max_dim: u32,
    icc_label_out: &mut Option<String>,
) -> Result<DecodedFramesResult> {
    let file = fs::File::open(path)?;
    let mut decoder = PngDecoder::with_limits(
        BufReader::with_capacity(128 * 1024, file),
        safe_image_limits(),
    )
    .with_context(|| format!("PNG 解码失败: {}", path.display()))?;
    let (pw, ph) = decoder.dimensions();
    check_safe_dimensions(pw, ph, "PNG")?;
    if decoder.is_apng().unwrap_or(false) {
        if let Ok(apng) = decoder.apng() {
            let mut frames_iter = apng.into_frames();
            let (frames, delays, orig_w, orig_h, disp_w, disp_h, has_alpha, downscaled, truncated) =
                collect_animated_frames(&mut frames_iter, orientation)?;
            return Ok((
                frames,
                delays,
                orig_w,
                orig_h,
                disp_w,
                disp_h,
                "APNG 动图".to_string(),
                "RGBA8".to_string(),
                has_alpha,
                downscaled,
                truncated,
            ));
        }
        return decode_raster_single(path, "png", orientation, target_max_dim, icc_label_out);
    }
    let icc = decoder.icc_profile().ok().flatten();
    let img = DynamicImage::from_decoder(decoder)
        .with_context(|| format!("PNG 解码失败: {}", path.display()))?;
    Ok(finalize_single_dynamic(
        img,
        "PNG".to_string(),
        orientation,
        target_max_dim,
        icc.as_deref(),
        icc_label_out,
    ))
}

type AnimatedFramesData = (
    SmallVec<[Frame; 1]>,
    Vec<u32>,
    u32,
    u32,
    u32,
    u32,
    bool,
    bool,
    bool,
);

fn collect_animated_frames(
    iter: &mut image::Frames<'_>,
    orientation: u32,
) -> Result<AnimatedFramesData> {
    let mut frames: SmallVec<[Frame; 1]> = SmallVec::new();
    let mut delays = Vec::new();
    let mut total_bytes = 0usize;
    let mut orig_w = 0;
    let mut orig_h = 0;
    let mut disp_w = 0;
    let mut disp_h = 0;
    let mut has_alpha = false;
    let mut downscaled = false;
    let mut truncated = false;

    for next in iter.by_ref() {
        let frame = next.context("动画帧解码失败")?;
        let delay: Duration = frame.delay().into();
        let delay_ms = (delay.as_millis() as u32).max(20);
        let rgba_raw = frame.into_buffer();
        let rgba_oriented = if orientation != 1 {
            apply_orientation_dyn(DynamicImage::ImageRgba8(rgba_raw), orientation).into_rgba8()
        } else {
            rgba_raw
        };
        if orig_w == 0 {
            orig_w = rgba_oriented.width();
            orig_h = rgba_oriented.height();
        }
        let (mut rgba, ds) = cap_display_size(rgba_oriented, MAX_DISPLAY_DIM);
        downscaled |= ds;
        if disp_w == 0 {
            disp_w = rgba.width();
            disp_h = rgba.height();
            has_alpha = detect_has_alpha(rgba.as_raw());
        }
        let frame_bytes = (rgba.width() as usize) * (rgba.height() as usize) * 4;
        if !frames.is_empty() && total_bytes.saturating_add(frame_bytes) > MAX_ANIM_BYTES {
            truncated = true;
            break;
        }
        total_bytes = total_bytes.saturating_add(frame_bytes);
        rgba_to_bgra_in_place(rgba.as_mut());
        delays.push(delay_ms);
        frames.push(Frame::from_parts(
            rgba,
            0,
            0,
            Delay::from_numer_denom_ms(delay_ms, 1),
        ));
    }

    if frames.is_empty() {
        return Err(anyhow!("未解码出任何有效帧"));
    }
    Ok((
        frames, delays, orig_w, orig_h, disp_w, disp_h, has_alpha, downscaled, truncated,
    ))
}

fn decode_svg(path: &Path, gzipped: bool, max_dim: u32) -> Result<(RgbaImage, u32, u32)> {
    let meta = fs::metadata(path).with_context(|| format!("无法读取 SVG: {}", path.display()))?;
    if meta.len() > MAX_SVG_BYTES {
        return Err(anyhow!(
            "SVG 文件过大（超过 {} MiB 安全上限）",
            MAX_SVG_BYTES / (1024 * 1024)
        ));
    }
    let raw = fs::read(path).with_context(|| format!("无法读取 SVG: {}", path.display()))?;
    let svg_bytes = if gzipped {
        let gz = GzDecoder::new(raw.as_slice());
        let mut out = Vec::new();
        gz.take(MAX_SVG_BYTES + 1)
            .read_to_end(&mut out)
            .context("SVGZ 解压失败")?;
        if out.len() as u64 > MAX_SVG_BYTES {
            return Err(anyhow!(
                "SVGZ 解压体积超出 {} MiB 安全上限",
                MAX_SVG_BYTES / (1024 * 1024)
            ));
        }
        out
    } else {
        raw
    };

    let options = resvg::usvg::Options {
        fontdb: Arc::clone(&SVG_FONTDB),
        ..resvg::usvg::Options::default()
    };
    let tree = resvg::usvg::Tree::from_data(&svg_bytes, &options).context("SVG 解析失败")?;
    let size = tree.size();
    let orig_w = size.width().max(1.0).round() as u32;
    let orig_h = size.height().max(1.0).round() as u32;

    let scale = (max_dim as f32 / size.width().max(size.height()).max(1.0)).clamp(0.1, 16.0);
    let target_w = ((size.width() * scale).round() as u32).clamp(1, MAX_DISPLAY_DIM);
    let target_h = ((size.height() * scale).round() as u32).clamp(1, MAX_DISPLAY_DIM);

    let mut pixmap = tiny_skia::Pixmap::new(target_w, target_h).context("创建 SVG 画布失败")?;
    let sx = target_w as f32 / size.width().max(1.0);
    let sy = target_h as f32 / size.height().max(1.0);
    let transform = tiny_skia::Transform::from_scale(sx, sy);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // tiny_skia outputs premultiplied RGBA; convert to straight RGBA.
    let mut data = pixmap.take();
    for px in data.as_chunks_mut::<4>().0 {
        let a = px[3];
        if a > 0 && a < 255 {
            let inv = 255.0 / a as f32;
            px[0] = ((px[0] as f32 * inv).round() as u32).min(255) as u8;
            px[1] = ((px[1] as f32 * inv).round() as u32).min(255) as u8;
            px[2] = ((px[2] as f32 * inv).round() as u32).min(255) as u8;
        }
    }
    let img = RgbaImage::from_raw(target_w, target_h, data).context("SVG 像素缓冲构建失败")?;
    Ok((img, orig_w, orig_h))
}

fn decode_jxl(path: &Path) -> Result<(RgbaImage, u32, u32, Option<Vec<u8>>)> {
    let image = jxl_oxide::JxlImage::builder()
        .open(path)
        .map_err(|e| anyhow!("JXL 打开失败: {e}"))?;
    let hdr_w = image.width();
    let hdr_h = image.height();
    if hdr_w == 0 || hdr_h == 0 || hdr_w > MAX_SAFE_DECODE_DIM || hdr_h > MAX_SAFE_DECODE_DIM {
        return Err(anyhow!("JXL 尺寸超出安全上限 ({hdr_w}x{hdr_h})"));
    }
    if (hdr_w as u64).saturating_mul(hdr_h as u64) > MAX_JXL_PIXELS {
        return Err(anyhow!("JXL 像素数量超出安全上限 ({hdr_w}x{hdr_h})"));
    }
    let pixel_fmt = image.pixel_format();
    let is_gray = matches!(
        pixel_fmt,
        jxl_oxide::PixelFormat::Gray | jxl_oxide::PixelFormat::Graya
    );
    let color_channels = if is_gray { 1usize } else { 3usize };
    let ec_info = &image.image_header().metadata.ec_info;
    let alpha_ch = ec_info
        .iter()
        .position(|ec| ec.is_alpha())
        .map(|i| color_channels + i);
    let black_ch = ec_info
        .iter()
        .position(|ec| ec.is_black())
        .map(|i| color_channels + i);
    let rendered_icc = if !is_gray && black_ch.is_none() {
        let icc = image.rendered_icc();
        if icc.is_empty() { None } else { Some(icc) }
    } else {
        None
    };

    let render = image
        .render_frame(0)
        .map_err(|e| anyhow!("JXL 渲染失败: {e}"))?;
    let fb = render.image_all_channels();
    let w = u32::try_from(fb.width()).map_err(|_| anyhow!("JXL 宽度溢出"))?;
    let h = u32::try_from(fb.height()).map_err(|_| anyhow!("JXL 高度溢出"))?;
    check_safe_dimensions(w, h, "JXL")?;
    let channels = fb.channels();
    let buf = fb.buf();
    let pixel_count = (w as usize)
        .checked_mul(h as usize)
        .ok_or_else(|| anyhow!("JXL 像素数溢出"))?;
    let rgba_bytes = pixel_count
        .checked_mul(4)
        .ok_or_else(|| anyhow!("JXL 像素缓冲大小溢出"))?;
    let expected_samples = pixel_count
        .checked_mul(channels)
        .ok_or_else(|| anyhow!("JXL 采样缓冲大小溢出"))?;
    if channels < color_channels || buf.len() < expected_samples {
        return Err(anyhow!("不支持或损坏的 JXL 通道布局: {channels}"));
    }

    let mut rgba = vec![255u8; rgba_bytes];
    let to_u8 = |v: f32| -> u8 { (v.clamp(0.0, 1.0) * 255.0).round() as u8 };
    if is_gray {
        for (i, dst) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let base = i * channels;
            let v = to_u8(buf[base]);
            dst[0] = v;
            dst[1] = v;
            dst[2] = v;
            dst[3] = alpha_ch
                .filter(|&ch| ch < channels)
                .map_or(255, |ch| to_u8(buf[base + ch]));
        }
    } else if let Some(k_ch) = black_ch.filter(|&ch| ch < channels) {
        // CMYK(+A): convert subtractive CMYK channels cleanly to RGB.
        for (i, dst) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let base = i * channels;
            let c = buf[base].clamp(0.0, 1.0);
            let m = buf[base + 1].clamp(0.0, 1.0);
            let y = buf[base + 2].clamp(0.0, 1.0);
            let k = buf[base + k_ch].clamp(0.0, 1.0);
            dst[0] = to_u8((1.0 - c) * (1.0 - k));
            dst[1] = to_u8((1.0 - m) * (1.0 - k));
            dst[2] = to_u8((1.0 - y) * (1.0 - k));
            dst[3] = alpha_ch
                .filter(|&ch| ch < channels)
                .map_or(255, |ch| to_u8(buf[base + ch]));
        }
    } else {
        for (i, dst) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let base = i * channels;
            dst[0] = to_u8(buf[base]);
            dst[1] = to_u8(buf[base + 1]);
            dst[2] = to_u8(buf[base + 2]);
            dst[3] = alpha_ch
                .filter(|&ch| ch < channels)
                .map_or(255, |ch| to_u8(buf[base + ch]));
        }
    }

    let img = RgbaImage::from_raw(w, h, rgba).context("JXL 像素缓冲构建失败")?;
    Ok((img, w, h, rendered_icc))
}

fn format_display_name(fmt: ImageFormat) -> String {
    match fmt {
        ImageFormat::Jpeg => "JPEG",
        ImageFormat::Png => "PNG",
        ImageFormat::Gif => "GIF",
        ImageFormat::WebP => "WebP",
        ImageFormat::Bmp => "BMP",
        ImageFormat::Tiff => "TIFF",
        ImageFormat::Ico => "ICO",
        ImageFormat::Tga => "TGA",
        ImageFormat::Pnm => "PNM",
        ImageFormat::Dds => "DDS",
        ImageFormat::Qoi => "QOI",
        ImageFormat::Farbfeld => "Farbfeld",
        ImageFormat::Hdr => "HDR",
        ImageFormat::OpenExr => "OpenEXR",
        _ => "Image",
    }
    .to_string()
}

fn apply_orientation_dyn(img: DynamicImage, orientation: u32) -> DynamicImage {
    match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}

fn cap_display_size(img: RgbaImage, max_dim: u32) -> (RgbaImage, bool) {
    let (w, h) = img.dimensions();
    if w <= max_dim && h <= max_dim {
        return (img, false);
    }
    let scale = max_dim as f32 / w.max(h) as f32;
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    (
        image::imageops::resize(&img, nw, nh, FilterType::Triangle),
        true,
    )
}

fn resize_fit(img: RgbaImage, max_dim: u32) -> RgbaImage {
    let (w, h) = img.dimensions();
    if w <= max_dim && h <= max_dim {
        return img;
    }
    let scale = max_dim as f32 / w.max(h) as f32;
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    image::imageops::resize(&img, nw, nh, FilterType::Triangle)
}

/// Vectorization-friendly word-level RGBA <-> BGRA in-place swap.
#[inline]
pub fn rgba_to_bgra_in_place(buf: &mut [u8]) {
    #[cfg(target_endian = "little")]
    {
        let (prefix, words, suffix) = unsafe { buf.align_to_mut::<u32>() };
        if prefix.is_empty() && suffix.is_empty() {
            for w in words {
                let v = *w;
                *w = (v & 0xFF00_FF00) | ((v & 0x00FF_0000) >> 16) | ((v & 0x0000_00FF) << 16);
            }
            return;
        }
    }
    for px in buf.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
}

#[inline]
fn detect_has_alpha(buf: &[u8]) -> bool {
    let (chunks, rem) = buf.as_chunks::<16>();
    for c in chunks {
        if (c[3] & c[7] & c[11] & c[15]) < 255 {
            return true;
        }
    }
    rem.as_chunks::<4>().0.iter().any(|px| px[3] < 255)
}

fn transform_bgra_buffer(src: &[u8], w: u32, h: u32, t: ViewTransform) -> (Vec<u8>, u32, u32) {
    let wi = w as usize;
    let hi = h as usize;
    let turns = t.quarter_turns % 4;
    let swap_dims = turns == 1 || turns == 3;
    let (ow, oh) = if swap_dims { (hi, wi) } else { (wi, hi) };
    let mut dst = vec![0u8; ow * oh * 4];

    // Cache-friendly 32x32 tiled transpose for 90°/270° rotations and branch-free row loops for 0°/180°.
    const TILE: usize = 32;

    if !swap_dims {
        let rev_x = (turns == 2) ^ t.flip_h;
        let rev_y = (turns == 2) ^ t.flip_v;
        for y in 0..hi {
            let dy = if rev_y { hi - 1 - y } else { y };
            if !rev_x {
                let si = y * wi * 4;
                let di = dy * ow * 4;
                dst[di..di + wi * 4].copy_from_slice(&src[si..si + wi * 4]);
            } else {
                let src_row = &src[y * wi * 4..(y + 1) * wi * 4];
                let dst_row = &mut dst[dy * ow * 4..(dy + 1) * ow * 4];
                for x in 0..wi {
                    let si = x * 4;
                    let di = (wi - 1 - x) * 4;
                    dst_row[di..di + 4].copy_from_slice(&src_row[si..si + 4]);
                }
            }
        }
    } else {
        let flip_h = t.flip_h;
        let flip_v = t.flip_v;
        let mut by = 0;
        while by < hi {
            let y_end = (by + TILE).min(hi);
            let mut bx = 0;
            while bx < wi {
                let x_end = (bx + TILE).min(wi);
                for y in by..y_end {
                    for x in bx..x_end {
                        let (mut dx, mut dy) = if turns == 1 {
                            (hi - 1 - y, x)
                        } else {
                            (y, wi - 1 - x)
                        };
                        if flip_h {
                            dx = ow - 1 - dx;
                        }
                        if flip_v {
                            dy = oh - 1 - dy;
                        }
                        let si = (y * wi + x) * 4;
                        let di = (dy * ow + dx) * 4;
                        dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
                    }
                }
                bx += TILE;
            }
            by += TILE;
        }
    }

    (dst, ow as u32, oh as u32)
}

pub fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (u16, u8, u8) {
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let l = (max + min) * 0.5;
    if (max - min).abs() < 1e-6 {
        return (0, 0, (l * 100.0).round() as u8);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if (max - rf).abs() < 1e-6 {
        ((gf - bf) / d + if gf < bf { 6.0 } else { 0.0 }) / 6.0
    } else if (max - gf).abs() < 1e-6 {
        ((bf - rf) / d + 2.0) / 6.0
    } else {
        ((rf - gf) / d + 4.0) / 6.0
    };
    (
        (h * 360.0).round() as u16 % 360,
        (s * 100.0).round() as u8,
        (l * 100.0).round() as u8,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bgra_swizzle_is_involution() {
        let orig = vec![10, 20, 30, 255, 1, 2, 3, 128];
        let mut buf = orig.clone();
        rgba_to_bgra_in_place(&mut buf);
        assert_eq!(buf, vec![30, 20, 10, 255, 3, 2, 1, 128]);
        rgba_to_bgra_in_place(&mut buf);
        assert_eq!(buf, orig);
    }

    #[test]
    fn rotate_90_swaps_dimensions_and_pixels() {
        // 2x1: left=red(0,0,255,255), right=blue(255,0,0,255) in BGRA
        let src = vec![0, 0, 255, 255, 255, 0, 0, 255];
        let (out, ow, oh) = transform_bgra_buffer(
            &src,
            2,
            1,
            ViewTransform {
                quarter_turns: 1,
                flip_h: false,
                flip_v: false,
            },
        );
        assert_eq!((ow, oh), (1, 2));
        assert_eq!(out, src);
    }

    #[test]
    fn rgb_to_hsl_primary_colors() {
        assert_eq!(rgb_to_hsl(255, 0, 0), (0, 100, 50));
        assert_eq!(rgb_to_hsl(0, 255, 0), (120, 100, 50));
        assert_eq!(rgb_to_hsl(0, 0, 255), (240, 100, 50));
    }

    #[test]
    fn flatten_rgba_on_white_composites_transparency_cleanly() {
        let mut rgba = RgbaImage::new(3, 1);
        rgba.put_pixel(0, 0, image::Rgba([10, 20, 30, 0])); // fully transparent -> pure white
        rgba.put_pixel(1, 0, image::Rgba([255, 0, 0, 128])); // ~50% red on white
        rgba.put_pixel(2, 0, image::Rgba([12, 34, 56, 255])); // opaque untouched
        let rgb = flatten_rgba_on_white(&rgba);
        assert_eq!(rgb.get_pixel(0, 0).0, [255, 255, 255]);
        assert_eq!(rgb.get_pixel(1, 0).0[0], 255);
        assert!((126..=129).contains(&rgb.get_pixel(1, 0).0[1]));
        assert_eq!(rgb.get_pixel(2, 0).0, [12, 34, 56]);
    }

    #[test]
    fn fused_rgb8_to_bgra8_matches_swizzled_rgba() {
        let mut rgb = image::RgbImage::new(2, 1);
        rgb.put_pixel(0, 0, image::Rgb([10, 20, 30]));
        rgb.put_pixel(1, 0, image::Rgb([200, 150, 100]));
        let bgra = rgb8_to_bgra8_fused(&rgb);
        assert_eq!(bgra.as_raw(), &[30, 20, 10, 255, 100, 150, 200, 255]);
    }

    #[test]
    fn extract_jpeg_exif_thumbnail_reads_ifd1_and_rotates() {
        // Encode a 160x120 synthetic embedded JPEG thumbnail.
        let thumb_rgb = image::RgbImage::from_fn(160, 120, |_, _| image::Rgb([40, 180, 220]));
        let mut thumb_jpg = Vec::new();
        DynamicImage::ImageRgb8(thumb_rgb)
            .write_to(&mut std::io::Cursor::new(&mut thumb_jpg), ImageFormat::Jpeg)
            .unwrap();

        // Build minimal TIFF with IFD0 (Orientation = 6 -> 90° CW) and IFD1 (thumb offset/len).
        // Header(8) + IFD0(2 + 12 + 4 = 18) = 26 -> IFD1 at 26 (2 + 24 + 4 = 30) -> thumb at 56.
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"II");
        tiff.extend_from_slice(&42u16.to_le_bytes());
        tiff.extend_from_slice(&8u32.to_le_bytes()); // IFD0 offset
        // IFD0: 1 entry (Orientation = 6)
        tiff.extend_from_slice(&1u16.to_le_bytes());
        tiff.extend_from_slice(&0x0112u16.to_le_bytes());
        tiff.extend_from_slice(&3u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&6u16.to_le_bytes());
        tiff.extend_from_slice(&0u16.to_le_bytes());
        tiff.extend_from_slice(&26u32.to_le_bytes()); // next IFD -> IFD1
        // IFD1: 2 entries (0x0201 offset=56, 0x0202 len)
        tiff.extend_from_slice(&2u16.to_le_bytes());
        tiff.extend_from_slice(&0x0201u16.to_le_bytes());
        tiff.extend_from_slice(&4u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&56u32.to_le_bytes());
        tiff.extend_from_slice(&0x0202u16.to_le_bytes());
        tiff.extend_from_slice(&4u16.to_le_bytes());
        tiff.extend_from_slice(&1u32.to_le_bytes());
        tiff.extend_from_slice(&(thumb_jpg.len() as u32).to_le_bytes());
        tiff.extend_from_slice(&0u32.to_le_bytes());
        assert_eq!(tiff.len(), 56);
        tiff.extend_from_slice(&thumb_jpg);

        // Wrap in JPEG SOI + APP1 Exif segment + dummy SOS.
        let mut app1_body = b"Exif\0\0".to_vec();
        app1_body.extend_from_slice(&tiff);
        let seg_len = (app1_body.len() + 2) as u16;
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
        jpeg.extend_from_slice(&seg_len.to_be_bytes());
        jpeg.extend_from_slice(&app1_body);
        jpeg.extend_from_slice(&[0xFF, 0xDA]);

        let out = extract_jpeg_exif_thumbnail_bytes(&jpeg, 128).expect("extract EXIF thumb");
        // Rotated 90° CW: 160x120 -> 96x128 (portrait!).
        assert!(out.height() > out.width());
        assert_eq!(out.height(), 128);
    }

    #[test]
    fn crop_exif_thumb_letterbox_strips_black_bars_for_3_2_photos() {
        // 160x120 4:3 thumbnail with 7px black letterbox bars top & bottom around a 3:2 photo.
        let letterboxed = RgbaImage::from_fn(160, 120, |_, y| {
            if !(7..113).contains(&y) {
                image::Rgba([4, 4, 4, 255])
            } else {
                image::Rgba([180, 140, 100, 255])
            }
        });
        let cropped = crop_exif_thumb_letterbox(letterboxed, 6000, 4000);
        assert_eq!(cropped.width(), 160);
        assert_eq!(cropped.height(), 107);

        // Bright 4:3 content without black bars must NOT be cropped.
        let bright = RgbaImage::from_fn(160, 120, |_, _| image::Rgba([200, 200, 200, 255]));
        let untouched = crop_exif_thumb_letterbox(bright, 6000, 4000);
        assert_eq!(untouched.dimensions(), (160, 120));
    }

    #[test]
    fn rgb8_downsample_oriented_fuses_area_average_and_rotation() {
        // 80x40 image: left half pure red, right half pure blue.
        let rgb = image::RgbImage::from_fn(80, 40, |x, _| {
            if x < 40 {
                image::Rgb([240, 20, 10])
            } else {
                image::Rgb([10, 20, 240])
            }
        });
        // Orientation 1, max_dim 40 -> 40x20 BGRA.
        let flat = rgb8_downsample_oriented_to_bgra8(&rgb, 1, 40).expect("downsampled orient 1");
        assert_eq!(flat.dimensions(), (40, 20));
        assert_eq!(flat.get_pixel(5, 10).0, [10, 20, 240, 255]); // red in BGRA
        assert_eq!(flat.get_pixel(35, 10).0, [240, 20, 10, 255]); // blue in BGRA

        // Orientation 6 (90° CW), max_dim 40 -> 20x40 portrait BGRA (top half red, bottom half blue).
        let rot = rgb8_downsample_oriented_to_bgra8(&rgb, 6, 40).expect("downsampled orient 6");
        assert_eq!(rot.dimensions(), (20, 40));
        assert_eq!(rot.get_pixel(10, 5).0, [10, 20, 240, 255]); // top = original left (red)
        assert_eq!(rot.get_pixel(10, 35).0, [240, 20, 10, 255]); // bottom = original right (blue)

        // Orientation 3 (180°) flips left/right halves.
        let r180 = rgb8_downsample_oriented_to_bgra8(&rgb, 3, 40).expect("downsampled orient 3");
        assert_eq!(r180.dimensions(), (40, 20));
        assert_eq!(r180.get_pixel(5, 10).0, [240, 20, 10, 255]); // blue on left
        assert_eq!(r180.get_pixel(35, 10).0, [10, 20, 240, 255]); // red on right

        // Orientation 8 (270° CW / 90° CCW) puts blue on top and red on bottom.
        let r270 = rgb8_downsample_oriented_to_bgra8(&rgb, 8, 40).expect("downsampled orient 8");
        assert_eq!(r270.dimensions(), (20, 40));
        assert_eq!(r270.get_pixel(10, 5).0, [240, 20, 10, 255]);
        assert_eq!(r270.get_pixel(10, 35).0, [10, 20, 240, 255]);

        assert_eq!(cap_dims_preserve_aspect(12000, 8000, 8192), (8192, 5461));
        assert_eq!(cap_dims_preserve_aspect(4000, 3000, 8192), (4000, 3000));
    }

    #[test]
    fn decode_real_and_synthetic_formats() {
        let dir = std::env::temp_dir().join(format!("lumeview-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Synthetic transparent PNG
        let png_path = dir.join("alpha.png");
        let mut img = RgbaImage::new(64, 48);
        img.put_pixel(10, 10, image::Rgba([255, 0, 128, 120]));
        img.save(&png_path).unwrap();
        let dec = decode_full(&png_path).unwrap();
        assert_eq!((dec.width, dec.height), (64, 48));
        assert!(dec.meta.has_alpha);
        assert_eq!(
            sample_bgra_frame(&dec.render_image, 0, dec.width, dec.height, 10, 10),
            Some([255, 0, 128, 120])
        );
        let thumb = thumbnail_from_decoded(&dec, 32).unwrap();
        assert_eq!((thumb.size(0).width.0, thumb.size(0).height.0), (32, 24));

        // Synthetic SVG vector
        let svg_path = dir.join("vec.svg");
        std::fs::write(
            &svg_path,
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="80"><rect width="120" height="80" fill="#38bdf8"/></svg>"##,
        )
        .unwrap();
        let svg_dec = decode_full(&svg_path).unwrap();
        assert_eq!(
            (svg_dec.meta.orig_width, svg_dec.meta.orig_height),
            (120, 80)
        );

        // Synthetic WebP
        let webp_path = dir.join("sample.webp");
        img.save_with_format(&webp_path, ImageFormat::WebP).unwrap();
        let webp_dec = decode_full(&webp_path).unwrap();
        assert_eq!((webp_dec.width, webp_dec.height), (64, 48));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn oriented_and_downsampled_4t_match_1t_all_orientations() {
        let mut rgb = image::RgbImage::new(131, 97);
        for (x, y, px) in rgb.enumerate_pixels_mut() {
            *px = image::Rgb([
                ((x * 3 + y) & 255) as u8,
                (((x * 5) ^ (y * 7)) & 255) as u8,
                ((y * 11 + x * 2) & 255) as u8,
            ]);
        }
        for orient in [3u32, 6, 8] {
            let a = rgb8_oriented_to_bgra8_threads(&rgb, orient, 1).unwrap();
            let b = rgb8_oriented_to_bgra8_threads(&rgb, orient, 4).unwrap();
            assert_eq!(a.dimensions(), b.dimensions(), "full orient={orient}");
            assert_eq!(a.as_raw(), b.as_raw(), "full orient={orient}");
        }
        for orient in [1u32, 3, 6, 8] {
            let a = rgb8_downsample_oriented_to_bgra8_threads(&rgb, orient, 64, 1).unwrap();
            let b = rgb8_downsample_oriented_to_bgra8_threads(&rgb, orient, 64, 4).unwrap();
            assert_eq!(a.dimensions(), b.dimensions(), "down orient={orient}");
            assert_eq!(a.as_raw(), b.as_raw(), "down orient={orient}");
        }
    }

    #[test]
    #[ignore = "33MP release decode performance benchmark"]
    fn bench_33mp_jpeg_decode_breakdown() {
        // Sony A7 IV 33MP resolution (7008 x 4672) synthetic photo JPEG benchmark.
        let dir = std::env::temp_dir().join(format!("lumeview-bench33-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let jpg_path = dir.join("a7iv_33mp.jpg");
        let w = 7008u32;
        let h = 4672u32;
        let mut raw = vec![0u8; (w as usize) * (h as usize) * 3];
        for y in 0..h as usize {
            let row = &mut raw[y * (w as usize) * 3..(y + 1) * (w as usize) * 3];
            for x in 0..w as usize {
                let off = x * 3;
                row[off] = ((x.wrapping_mul(3) ^ y.wrapping_mul(5)) & 255) as u8;
                row[off + 1] = ((x.wrapping_add(y.wrapping_mul(2))) & 255) as u8;
                row[off + 2] = ((y.wrapping_mul(7) ^ (x >> 1)) & 255) as u8;
            }
        }
        let rgb = image::RgbImage::from_raw(w, h, raw).unwrap();
        {
            let f = std::fs::File::create(&jpg_path).unwrap();
            let mut enc = JpegEncoder::new_with_quality(BufWriter::new(f), 92);
            enc.encode_image(&rgb).unwrap();
        }
        let file_mb = std::fs::metadata(&jpg_path).unwrap().len() as f64 / (1024.0 * 1024.0);
        eprintln!("Generated 33MP JPEG: {w}x{h}, {file_mb:.2} MiB");

        // Warmup
        let _ = decode_full_with_max_dim(&jpg_path, 2560).unwrap();

        for cap in [2560u32, 3840, 8192] {
            let mut times = Vec::new();
            for _ in 0..3 {
                let dec = decode_full_with_max_dim(&jpg_path, cap).unwrap();
                times.push(dec.meta.decode_ms);
            }
            eprintln!("Solo decode cap={cap}: {times:.1?} ms");
        }

        // Breakdown on cap=2560
        let t0 = Instant::now();
        let bytes = std::fs::read(&jpg_path).unwrap();
        let t_read = t0.elapsed().as_secs_f32() * 1000.0;
        let t1 = Instant::now();
        let _exif = read_exif_summary_from_bytes(&bytes);
        let t_exif = t1.elapsed().as_secs_f32() * 1000.0;
        let t2 = Instant::now();
        let dec = JpegDecoder::new(Cursor::new(&bytes)).unwrap();
        let dyn_img = DynamicImage::from_decoder(dec).unwrap();
        let t_jpeg = t2.elapsed().as_secs_f32() * 1000.0;
        let rgb_dec = dyn_img.into_rgb8();
        let t3 = Instant::now();
        let bgra1 = rgb8_downsample_oriented_to_bgra8(&rgb_dec, 1, 2560).unwrap();
        let t_down1 = t3.elapsed().as_secs_f32() * 1000.0;
        let t4 = Instant::now();
        let _bgra6 = rgb8_downsample_oriented_to_bgra8(&rgb_dec, 6, 2560).unwrap();
        let t_down6 = t4.elapsed().as_secs_f32() * 1000.0;
        let t5 = Instant::now();
        let _hist = compute_bgra_histogram(bgra1.as_raw());
        let t_hist = t5.elapsed().as_secs_f32() * 1000.0;
        eprintln!(
            "Breakdown (cap=2560): read={t_read:.1}ms exif={t_exif:.1}ms jpeg={t_jpeg:.1}ms down_o1={t_down1:.1}ms down_o6={t_down6:.1}ms hist={t_hist:.1}ms"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}

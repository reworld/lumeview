use crate::folder::is_supported_raw;
use crate::metadata::{
    ImageMetadata, compute_bgra_histogram, format_system_time_local, read_exif_orientation,
    read_exif_summary, read_png_text_metadata,
};
use crate::raw::{decode_raw_full, decode_raw_thumbnail};
use anyhow::{Context, Result, anyhow};
use flate2::read::GzDecoder;
use gpui::RenderImage;
use image::codecs::gif::GifDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::imageops::FilterType;
use image::{AnimationDecoder, Delay, DynamicImage, Frame, ImageFormat, ImageReader, RgbaImage};
use smallvec::SmallVec;
use std::fs;
use std::io::{BufReader, Read};
use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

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
    /// Original un-swizzled display dimensions (after EXIF orientation & GPU cap).
    pub width: u32,
    pub height: u32,
    /// Estimated uncompressed RGBA/BGRA memory held by this image's frames.
    pub byte_size: usize,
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
    let start = Instant::now();
    let file_meta = fs::metadata(path).with_context(|| format!("无法读取文件: {}", path.display()))?;
    let modified_text = format_system_time_local(file_meta.modified().ok());
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let is_raw = is_supported_raw(path);
    let exif_summary = if is_raw
        || matches!(
            ext.as_str(),
            "jpg" | "jpeg" | "jpe" | "jfif" | "tif" | "tiff" | "webp" | "png" | "apng"
        ) {
        read_exif_summary(path)
    } else {
        Default::default()
    };
    let orientation = exif_summary.orientation;

    let mut raw_is_preview = false;
    let mut raw_preview_dims = None;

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
                if ext == "svgz" { "SVGZ 矢量" } else { "SVG 矢量" }.to_string(),
                "RGBA8".to_string(),
                alpha,
                false,
                false,
            )
        }
        "jxl" => {
            let (mut rgba, ow, oh) = decode_jxl(path)?;
            let (rgba_final, downscaled) = cap_display_size(rgba, MAX_DISPLAY_DIM);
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
            let raw = decode_raw_full(path, MAX_DISPLAY_DIM)?;
            let (w, h) = (raw.width, raw.height);
            raw_is_preview = raw.is_embedded_preview;
            let (ow, oh) = match exif_summary.sensor_dims {
                Some((sw, sh)) if sw.max(sh) > w.max(h) => {
                    raw_preview_dims = Some((w, h));
                    (sw, sh)
                }
                _ => {
                    if raw.is_embedded_preview {
                        raw_preview_dims = Some((w, h));
                    }
                    (w, h)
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
                false,
                false,
            )
        }
        "gif" => decode_gif_frames(path, orientation)?,
        "webp" => decode_webp_frames(path, orientation)?,
        "png" | "apng" => decode_png_or_apng(path, orientation)?,
        _ => decode_raster_single(path, &ext, orientation)?,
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
    let mut ai_prompt = read_png_text_metadata(path);
    ai_prompt.extend(exif_summary.ai_prompt);

    Ok(DecodedImage {
        render_image,
        frame_delays_ms,
        width: disp_w,
        height: disp_h,
        byte_size,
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
            exif: exif_summary.fields,
            ai_prompt,
            histogram,
        },
    })
}

/// Fast aspect-fit thumbnail created directly from an already-decoded BGRA frame (zero disk re-read!).
pub fn thumbnail_from_decoded(decoded: &DecodedImage, max_dim: u32) -> Option<Arc<RenderImage>> {
    let bytes = decoded.render_image.as_bytes(0)?;
    let (w, h) = (decoded.width, decoded.height);
    if w == 0 || h == 0 {
        return None;
    }
    let scale = (max_dim as f32 / w.max(h) as f32).min(1.0);
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    // Zero-copy view over decoded BGRA bytes (avoids duplicating up to 256 MB for 8K images).
    let img = image::ImageBuffer::<image::Rgba<u8>, &[u8]>::from_raw(w, h, bytes)?;
    // Channels are independent during Triangle resampling, so BGRA stays BGRA with zero swizzle.
    let thumb = image::imageops::resize(&img, nw, nh, FilterType::Triangle);
    Some(Arc::new(RenderImage::new(smallvec::smallvec![Frame::new(thumb)])))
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
            let (full, _, _) = decode_jxl(path)?;
            resize_fit(full, max_dim)
        }
        _ if is_supported_raw(path) => decode_raw_thumbnail(path, max_dim)?,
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
    Ok(Arc::new(RenderImage::new(smallvec::smallvec![Frame::new(rgba)])))
}

/// Extracts an embedded EXIF IFD1 JPEG thumbnail by reading at most the first 128 KB of a JPEG.
fn extract_jpeg_exif_thumbnail(path: &Path, max_dim: u32) -> Option<RgbaImage> {
    let mut file = fs::File::open(path).ok()?;
    let mut head = vec![0u8; 128 * 1024];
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

fn extract_jpeg_exif_thumbnail_bytes(head: &[u8], max_dim: u32) -> Option<RgbaImage> {
    if head.len() < 32 || head[0] != 0xFF || head[1] != 0xD8 {
        return None;
    }
    let mut pos = 2usize;
    while pos + 4 <= head.len() {
        if head[pos] != 0xFF {
            return None;
        }
        while pos < head.len() && head[pos] == 0xFF {
            pos += 1;
        }
        if pos >= head.len() {
            return None;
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
            return None;
        }
        let seg_len = u16::from_be_bytes([head[pos], head[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > head.len() {
            return None;
        }
        let seg = &head[pos + 2..pos + seg_len];
        if marker == 0xE1 && seg.len() > 14 && &seg[..6] == b"Exif\0\0" {
            let tiff = &seg[6..];
            let le = match &tiff[0..2] {
                b"II" => true,
                b"MM" => false,
                _ => return None,
            };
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
            if rd16(2)? != 42 {
                return None;
            }
            let ifd0 = rd32(4)? as usize;
            let count0 = rd16(ifd0)? as usize;
            let mut primary_orient = 1u32;
            for i in 0..count0.min(128) {
                let e = ifd0 + 2 + i * 12;
                if rd16(e)? == 0x0112 {
                    let v = rd16(e + 8)? as u32;
                    if (1..=8).contains(&v) {
                        primary_orient = v;
                    }
                    break;
                }
            }
            let ifd1 = rd32(ifd0 + 2 + count0 * 12)? as usize;
            if ifd1 == 0 || ifd1 + 2 > tiff.len() {
                return None;
            }
            let count1 = rd16(ifd1)? as usize;
            let mut thumb_off = None;
            let mut thumb_len = None;
            for i in 0..count1.min(128) {
                let e = ifd1 + 2 + i * 12;
                if e + 12 > tiff.len() {
                    break;
                }
                match rd16(e)? {
                    0x0201 => thumb_off = rd32(e + 8).map(|v| v as usize),
                    0x0202 => thumb_len = rd32(e + 8).map(|v| v as usize),
                    _ => {}
                }
            }
            let (off, len) = (thumb_off?, thumb_len?);
            if len < 512 {
                return None;
            }
            let slice = tiff.get(off..off.checked_add(len)?)?;
            if !slice.starts_with(&[0xFF, 0xD8, 0xFF]) {
                return None;
            }
            let img = image::load_from_memory_with_format(slice, ImageFormat::Jpeg).ok()?;
            let (tw, th) = (img.width(), img.height());
            // Reject tiny blurry thumbnails (<96px long edge) so filmstrip stays crisp.
            if tw.max(th) < 96 {
                return None;
            }
            let small = resize_fit(img.into_rgba8(), max_dim);
            return Some(if primary_orient != 1 {
                apply_orientation_dyn(DynamicImage::ImageRgba8(small), primary_orient).into_rgba8()
            } else {
                small
            });
        }
        pos += seg_len;
    }
    None
}

/// Fused single-pass `RGB8 -> BGRA8` conversion (skips intermediate RGBA8 buffer + second swap pass).
pub fn rgb8_to_bgra8_fused(rgb: &image::RgbImage) -> RgbaImage {
    let (w, h) = rgb.dimensions();
    let src = rgb.as_raw();
    let mut dst = vec![255u8; (w as usize) * (h as usize) * 4];
    for (s, d) in src.chunks_exact(3).zip(dst.chunks_exact_mut(4)) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        // d[3] is already 255
    }
    RgbaImage::from_raw(w, h, dst).expect("fused bgra buffer matches dimensions")
}

/// Converts a `DynamicImage` directly into display-capped BGRA8, using fused RGB8->BGRA8 when opaque.
pub fn dynamic_to_bgra_capped(img: DynamicImage, max_dim: u32) -> (RgbaImage, u32, u32, bool, bool) {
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
pub fn apply_view_transform(base: &DecodedImage, transform: ViewTransform) -> (Arc<RenderImage>, u32, u32) {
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

/// Saves the current BGRA frame to disk using the format implied by `dest` extension (defaults to PNG).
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
    match ext.as_str() {
        "jpg" | "jpeg" => flatten_rgba_on_white(&rgba_img).save_with_format(dest, ImageFormat::Jpeg)?,
        "bmp" => flatten_rgba_on_white(&rgba_img).save_with_format(dest, ImageFormat::Bmp)?,
        "webp" => DynamicImage::ImageRgba8(rgba_img).save_with_format(dest, ImageFormat::WebP)?,
        "tif" | "tiff" => {
            DynamicImage::ImageRgba8(rgba_img).save_with_format(dest, ImageFormat::Tiff)?
        }
        _ => DynamicImage::ImageRgba8(rgba_img).save_with_format(dest, ImageFormat::Png)?,
    }
    Ok(())
}

/// Alpha-composites an RGBA image over opaque white for opaque export formats (JPEG/BMP).
fn flatten_rgba_on_white(rgba: &RgbaImage) -> image::RgbImage {
    let (w, h) = rgba.dimensions();
    let src = rgba.as_raw();
    let mut out = Vec::with_capacity((w as usize) * (h as usize) * 3);
    for px in src.chunks_exact(4) {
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
    img: DynamicImage,
    fmt_name: String,
    orientation: u32,
) -> DecodedFramesResult {
    let color_type = format!("{:?}", img.color());
    let oriented = apply_orientation_dyn(img, orientation);
    let (orig_w, orig_h) = (oriented.width(), oriented.height());
    let (bgra, disp_w, disp_h, has_alpha, downscaled) =
        dynamic_to_bgra_capped(oriented, MAX_DISPLAY_DIM);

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

fn decode_raster_single(path: &Path, ext: &str, orientation: u32) -> Result<DecodedFramesResult> {
    let reader = open_image_reader(path, ext)?;
    let fmt_name = reader
        .format()
        .map(format_display_name)
        .unwrap_or_else(|| ext.to_ascii_uppercase());
    let img = reader
        .decode()
        .with_context(|| format!("图片解码失败: {}", path.display()))?;
    Ok(finalize_single_dynamic(img, fmt_name, orientation))
}

fn decode_gif_frames(path: &Path, orientation: u32) -> Result<DecodedFramesResult> {
    let file = fs::File::open(path)?;
    let decoder = GifDecoder::new(BufReader::with_capacity(128 * 1024, file))
        .with_context(|| format!("GIF 解码失败: {}", path.display()))?;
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

fn decode_webp_frames(path: &Path, orientation: u32) -> Result<DecodedFramesResult> {
    let file = fs::File::open(path)?;
    let decoder = WebPDecoder::new(BufReader::with_capacity(128 * 1024, file))
        .with_context(|| format!("WebP 解码失败: {}", path.display()))?;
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
    let img = DynamicImage::from_decoder(decoder)
        .with_context(|| format!("WebP 静态图解码失败: {}", path.display()))?;
    Ok(finalize_single_dynamic(img, "WebP".to_string(), orientation))
}

fn decode_png_or_apng(path: &Path, orientation: u32) -> Result<DecodedFramesResult> {
    let file = fs::File::open(path)?;
    let decoder = PngDecoder::new(BufReader::with_capacity(128 * 1024, file))
        .with_context(|| format!("PNG 解码失败: {}", path.display()))?;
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
        return decode_raster_single(path, "png", orientation);
    }
    let img = DynamicImage::from_decoder(decoder)
        .with_context(|| format!("PNG 解码失败: {}", path.display()))?;
    Ok(finalize_single_dynamic(img, "PNG".to_string(), orientation))
}

fn collect_animated_frames(
    iter: &mut image::Frames<'_>,
    orientation: u32,
) -> Result<(SmallVec<[Frame; 1]>, Vec<u32>, u32, u32, u32, u32, bool, bool, bool)> {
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
        frames,
        delays,
        orig_w,
        orig_h,
        disp_w,
        disp_h,
        has_alpha,
        downscaled,
        truncated,
    ))
}

fn decode_svg(path: &Path, gzipped: bool, max_dim: u32) -> Result<(RgbaImage, u32, u32)> {
    let raw = fs::read(path).with_context(|| format!("无法读取 SVG: {}", path.display()))?;
    let svg_bytes = if gzipped {
        let mut gz = GzDecoder::new(raw.as_slice());
        let mut out = Vec::new();
        gz.read_to_end(&mut out).context("SVGZ 解压失败")?;
        out
    } else {
        raw
    };

    let mut options = resvg::usvg::Options::default();
    options.fontdb = Arc::clone(&SVG_FONTDB);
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
    for px in data.chunks_exact_mut(4) {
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

fn decode_jxl(path: &Path) -> Result<(RgbaImage, u32, u32)> {
    let image = jxl_oxide::JxlImage::builder()
        .open(path)
        .map_err(|e| anyhow!("JXL 打开失败: {e}"))?;
    let render = image
        .render_frame(0)
        .map_err(|e| anyhow!("JXL 渲染失败: {e}"))?;
    let fb = render.image_all_channels();
    let w = fb.width() as u32;
    let h = fb.height() as u32;
    let channels = fb.channels();
    let buf = fb.buf();

    let mut rgba = vec![255u8; (w as usize) * (h as usize) * 4];
    match channels {
        1 => {
            for (i, dst) in rgba.chunks_exact_mut(4).enumerate() {
                let v = (buf[i].clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[0] = v;
                dst[1] = v;
                dst[2] = v;
                dst[3] = 255;
            }
        }
        2 => {
            for (i, dst) in rgba.chunks_exact_mut(4).enumerate() {
                let v = (buf[i * 2].clamp(0.0, 1.0) * 255.0).round() as u8;
                let a = (buf[i * 2 + 1].clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[0] = v;
                dst[1] = v;
                dst[2] = v;
                dst[3] = a;
            }
        }
        3 => {
            for (i, dst) in rgba.chunks_exact_mut(4).enumerate() {
                dst[0] = (buf[i * 3].clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[1] = (buf[i * 3 + 1].clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[2] = (buf[i * 3 + 2].clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[3] = 255;
            }
        }
        c if c >= 4 => {
            for (i, dst) in rgba.chunks_exact_mut(4).enumerate() {
                dst[0] = (buf[i * c].clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[1] = (buf[i * c + 1].clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[2] = (buf[i * c + 2].clamp(0.0, 1.0) * 255.0).round() as u8;
                dst[3] = (buf[i * c + 3].clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
        _ => return Err(anyhow!("不支持的 JXL 通道数: {channels}")),
    }

    let img = RgbaImage::from_raw(w, h, rgba).context("JXL 像素缓冲构建失败")?;
    Ok((img, w, h))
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
    (image::imageops::resize(&img, nw, nh, FilterType::Triangle), true)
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
    for px in buf.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
}

#[inline]
fn detect_has_alpha(buf: &[u8]) -> bool {
    let mut chunks = buf.chunks_exact(16);
    for c in chunks.by_ref() {
        if (c[3] & c[7] & c[11] & c[15]) < 255 {
            return true;
        }
    }
    chunks.remainder().chunks_exact(4).any(|px| px[3] < 255)
}

fn transform_bgra_buffer(src: &[u8], w: u32, h: u32, t: ViewTransform) -> (Vec<u8>, u32, u32) {
    let wi = w as usize;
    let hi = h as usize;
    let turns = t.quarter_turns % 4;
    let swap_dims = turns == 1 || turns == 3;
    let (ow, oh) = if swap_dims { (hi, wi) } else { (wi, hi) };
    let mut dst = vec![0u8; ow * oh * 4];

    for y in 0..hi {
        for x in 0..wi {
            let (mut dx, mut dy) = match turns {
                0 => (x, y),
                1 => (hi - 1 - y, x),
                2 => (wi - 1 - x, hi - 1 - y),
                3 => (y, wi - 1 - x),
                _ => unreachable!(),
            };
            if t.flip_h {
                dx = ow - 1 - dx;
            }
            if t.flip_v {
                dy = oh - 1 - dy;
            }
            let si = (y * wi + x) * 4;
            let di = (dy * ow + dx) * 4;
            dst[di..di + 4].copy_from_slice(&src[si..si + 4]);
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
        assert_eq!((svg_dec.meta.orig_width, svg_dec.meta.orig_height), (120, 80));

        // Synthetic WebP
        let webp_path = dir.join("sample.webp");
        img.save_with_format(&webp_path, ImageFormat::WebP).unwrap();
        let webp_dec = decode_full(&webp_path).unwrap();
        assert_eq!((webp_dec.width, webp_dec.height), (64, 48));

        let _ = std::fs::remove_dir_all(&dir);
    }
}

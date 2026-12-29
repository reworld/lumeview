use crate::folder::is_supported_raw;
use crate::metadata::{
    ImageMetadata, format_system_time_utc, read_exif_fields, read_exif_orientation,
    read_png_text_metadata,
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
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Safe cap for GPU texture upload on D3D11 (directx_atlas allows 16384; 8192 keeps RAM/VRAM crisp & lean).
pub const MAX_DISPLAY_DIM: u32 = 8192;
/// Maximum uncompressed animation frame memory budget (~192 MB).
const MAX_ANIM_BYTES: usize = 192 * 1024 * 1024;
/// Maximum target pixel dimension for SVG vector rasterization.
const SVG_TARGET_MAX: u32 = 2048;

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
    let modified_text = format_system_time_utc(file_meta.modified().ok());
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let orientation = if matches!(ext.as_str(), "jpg" | "jpeg" | "jpe" | "jfif" | "tif" | "tiff" | "webp" | "heic" | "png" | "apng") {
        read_exif_orientation(path)
    } else {
        1
    };

    let (frames, frame_delays_ms, orig_w, orig_h, disp_w, disp_h, format_name, color_type, has_alpha, downscaled) =
        match ext.as_str() {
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
                )
            }
            _ if is_supported_raw(path) => {
                let mut raw = decode_raw_full(path, MAX_DISPLAY_DIM)?;
                let (w, h) = (raw.width, raw.height);
                rgba_to_bgra_in_place(raw.rgba.as_mut());
                (
                    smallvec::smallvec![Frame::new(raw.rgba)],
                    vec![0],
                    w,
                    h,
                    w,
                    h,
                    raw.format_name,
                    "RGB8".to_string(),
                    false,
                    false,
                )
            }
            "gif" => decode_gif_frames(path, orientation)?,
            "webp" => decode_webp_frames(path, orientation)?,
            "png" | "apng" => decode_png_or_apng(path, orientation)?,
            _ => decode_raster_single(path, &ext, orientation)?,
        };

    let frame_count = frames.len().max(1);
    let is_animated = frame_count > 1;
    let byte_size = frame_count
        .saturating_mul(disp_w as usize)
        .saturating_mul(disp_h as usize)
        .saturating_mul(4);

    let decode_ms = start.elapsed().as_secs_f32() * 1000.0;
    let render_image = Arc::new(RenderImage::new(frames));
    let exif = read_exif_fields(path);
    let ai_prompt = read_png_text_metadata(path);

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
            decode_ms,
            downscaled_for_gpu: downscaled,
            modified_text,
            exif,
            ai_prompt,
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
        _ => {
            let reader = open_image_reader(path, &ext)?;
            let img = reader.decode().with_context(|| format!("缩略图解码失败: {}", path.display()))?;
            let oriented = apply_orientation_dyn(img, read_exif_orientation(path));
            let thumb = oriented.thumbnail(max_dim, max_dim);
            thumb.to_rgba8()
        }
    };

    rgba_to_bgra_in_place(rgba.as_mut());
    Ok(Arc::new(RenderImage::new(smallvec::smallvec![Frame::new(rgba)])))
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
    let dyn_img = DynamicImage::ImageRgba8(rgba_img);

    let ext = dest
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "jpg" | "jpeg" => dyn_img.to_rgb8().save_with_format(dest, ImageFormat::Jpeg)?,
        "bmp" => dyn_img.to_rgb8().save_with_format(dest, ImageFormat::Bmp)?,
        "webp" => dyn_img.save_with_format(dest, ImageFormat::WebP)?,
        "tif" | "tiff" => dyn_img.save_with_format(dest, ImageFormat::Tiff)?,
        _ => dyn_img.save_with_format(dest, ImageFormat::Png)?,
    }
    Ok(())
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

fn decode_raster_single(path: &Path, ext: &str, orientation: u32) -> Result<DecodedFramesResult> {
    let reader = open_image_reader(path, ext)?;
    let fmt_name = reader
        .format()
        .map(format_display_name)
        .unwrap_or_else(|| ext.to_ascii_uppercase());
    let img = reader
        .decode()
        .with_context(|| format!("图片解码失败: {}", path.display()))?;
    let color_type = format!("{:?}", img.color());
    let has_alpha_type = img.color().has_alpha();
    let oriented = apply_orientation_dyn(img, orientation);
    let (orig_w, orig_h) = (oriented.width(), oriented.height());
    let rgba_raw = oriented.into_rgba8();
    let (mut rgba, downscaled) = cap_display_size(rgba_raw, MAX_DISPLAY_DIM);
    let (disp_w, disp_h) = rgba.dimensions();
    let has_alpha = has_alpha_type && detect_has_alpha(rgba.as_raw());
    rgba_to_bgra_in_place(rgba.as_mut());

    Ok((
        smallvec::smallvec![Frame::new(rgba)],
        vec![0],
        orig_w,
        orig_h,
        disp_w,
        disp_h,
        fmt_name,
        color_type,
        has_alpha,
        downscaled,
    ))
}

fn decode_gif_frames(path: &Path, orientation: u32) -> Result<DecodedFramesResult> {
    let file = fs::File::open(path)?;
    let decoder = GifDecoder::new(BufReader::with_capacity(128 * 1024, file))
        .with_context(|| format!("GIF 解码失败: {}", path.display()))?;
    let mut frames_iter = decoder.into_frames();
    let (frames, delays, orig_w, orig_h, disp_w, disp_h, has_alpha, downscaled) =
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
    ))
}

fn decode_webp_frames(path: &Path, orientation: u32) -> Result<DecodedFramesResult> {
    let file = fs::File::open(path)?;
    let decoder = WebPDecoder::new(BufReader::with_capacity(128 * 1024, file))
        .with_context(|| format!("WebP 解码失败: {}", path.display()))?;
    if decoder.has_animation() {
        let mut frames_iter = decoder.into_frames();
        let (frames, delays, orig_w, orig_h, disp_w, disp_h, has_alpha, downscaled) =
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
        ));
    }
    drop(decoder);
    decode_raster_single(path, "webp", orientation)
}

fn decode_png_or_apng(path: &Path, orientation: u32) -> Result<DecodedFramesResult> {
    let file = fs::File::open(path)?;
    let decoder = PngDecoder::new(BufReader::with_capacity(128 * 1024, file))
        .with_context(|| format!("PNG 解码失败: {}", path.display()))?;
    if decoder.is_apng().unwrap_or(false) {
        if let Ok(apng) = decoder.apng() {
            let mut frames_iter = apng.into_frames();
            let (frames, delays, orig_w, orig_h, disp_w, disp_h, has_alpha, downscaled) =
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
            ));
        }
    }
    decode_raster_single(path, "png", orientation)
}

fn collect_animated_frames(
    iter: &mut image::Frames<'_>,
    orientation: u32,
) -> Result<(SmallVec<[Frame; 1]>, Vec<u32>, u32, u32, u32, u32, bool, bool)> {
    let mut frames: SmallVec<[Frame; 1]> = SmallVec::new();
    let mut delays = Vec::new();
    let mut total_bytes = 0usize;
    let mut orig_w = 0;
    let mut orig_h = 0;
    let mut disp_w = 0;
    let mut disp_h = 0;
    let mut has_alpha = false;
    let mut downscaled = false;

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
    Ok((frames, delays, orig_w, orig_h, disp_w, disp_h, has_alpha, downscaled))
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

    let options = resvg::usvg::Options::default();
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

#[inline]
pub fn rgba_to_bgra_in_place(buf: &mut [u8]) {
    for px in buf.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
}

#[inline]
fn detect_has_alpha(buf: &[u8]) -> bool {
    // Stride-sample fast path for giant opaque photos, then check exact only if needed?
    // Checking every pixel is already >10 GB/s in release builds (~1 ms for 12MP).
    buf.chunks_exact(4).any(|px| px[3] < 255)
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

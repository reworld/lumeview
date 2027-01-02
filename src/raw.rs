//! Pure-Rust camera RAW preview extractor & metadata helper.
//!
//! Decodes high-resolution camera-embedded JPEG previews from common RAW formats
//! (Sony ARW, Canon CR2/CR3, Nikon NEF/NRW, Fuji RAF, Adobe DNG, Olympus ORF,
//! Panasonic RW2, Pentax PEF, Samsung SRW, Hasselblad 3FR, etc.) with zero
//! external codecs or C dependencies, falling back to direct TIFF raster decoding
//! for uncompressed DNG/TIFF RAW files.

use crate::decoder::{dynamic_to_bgra_capped, rgb8_downsample_oriented_to_bgra8};
use crate::metadata::read_exif_orientation;
use anyhow::{Context, Result, anyhow};
use image::{DynamicImage, ImageFormat, RgbaImage};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;

const MAX_FALLBACK_SCAN_BYTES: u64 = 16 * 1024 * 1024;
const MAX_PREVIEW_SLICE_BYTES: u64 = 48 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
struct JpegCandidate {
    offset: usize,
    length: usize,
    width: u32,
    height: u32,
    orientation: u32,
}

impl JpegCandidate {
    fn pixels(self) -> u64 {
        (self.width as u64) * (self.height as u64)
    }
}

#[derive(Debug, Clone)]
pub struct DecodedRaw {
    pub bgra: RgbaImage,
    pub width: u32,
    pub height: u32,
    pub orig_width: u32,
    pub orig_height: u32,
    pub downscaled: bool,
    pub format_name: String,
    pub is_embedded_preview: bool,
}

fn finalize_raw_dynamic(
    img: DynamicImage,
    orient: u32,
    max_dim: u32,
) -> (RgbaImage, u32, u32, u32, u32, bool) {
    let (raw_w, raw_h) = (img.width(), img.height());
    let (orig_w, orig_h) = if matches!(orient, 5..=8) {
        (raw_h, raw_w)
    } else {
        (raw_w, raw_h)
    };
    if let DynamicImage::ImageRgb8(ref rgb) = img
        && let Some(bgra) = rgb8_downsample_oriented_to_bgra8(rgb, orient, max_dim)
    {
        let (dw, dh) = bgra.dimensions();
        let downscaled = dw < orig_w || dh < orig_h;
        return (bgra, dw, dh, orig_w, orig_h, downscaled);
    }
    let oriented = apply_orientation(img, orient);
    let (bgra, w, h, _, downscaled) = dynamic_to_bgra_capped(oriented, max_dim);
    (
        bgra,
        w,
        h,
        orig_w,
        orig_h,
        downscaled || w < orig_w || h < orig_h,
    )
}

/// Decodes a RAW file to BGRA8 for full viewport viewing (picks the largest embedded preview).
/// Uses `File + Seek` partial reads so 50–100 MB RAW files never get loaded wholly into RAM
/// just to extract a 1–5 MB embedded JPEG preview.
#[cfg_attr(not(test), allow(dead_code))]
pub fn decode_raw_full(path: &Path, max_dim: u32) -> Result<DecodedRaw> {
    decode_raw_full_with_orientation(path, max_dim, None)
}

pub fn decode_raw_full_with_orientation(
    path: &Path,
    max_dim: u32,
    known_orientation: Option<u32>,
) -> Result<DecodedRaw> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_else(|| "RAW".to_string());
    let mut file =
        File::open(path).with_context(|| format!("无法读取 RAW 文件: {}", path.display()))?;
    let file_len = file.metadata()?.len();

    let mut header_orient = known_orientation
        .filter(|&v| (1..=8).contains(&v) && v != 1)
        .or_else(|| {
            parse_tiff_orientation_file(&mut file, file_len).filter(|&v| (1..=8).contains(&v))
        })
        .unwrap_or_else(|| known_orientation.unwrap_or_else(|| read_exif_orientation(path)));

    let (mut candidates, cr3_orient) = collect_jpeg_candidates_file(&mut file, file_len, &ext);
    if header_orient == 1
        && let Some(o) = cr3_orient.filter(|&v| (1..=8).contains(&v) && v != 1)
    {
        header_orient = o;
    }
    candidates.sort_by(|a, b| {
        b.pixels()
            .cmp(&a.pixels())
            .then_with(|| b.length.cmp(&a.length))
    });
    for cand in candidates {
        if let Some(slice) = read_slice(&mut file, file_len, cand.offset as u64, cand.length as u64)
            && let Ok(img) = image::load_from_memory_with_format(&slice, ImageFormat::Jpeg)
        {
            let orient = resolve_preview_orientation(
                header_orient,
                cand.orientation,
                cand.width,
                cand.height,
            );
            let (bgra, w, h, orig_w, orig_h, downscaled) =
                finalize_raw_dynamic(img, orient, max_dim);
            return Ok(DecodedRaw {
                bgra,
                width: w,
                height: h,
                orig_width: orig_w,
                orig_height: orig_h,
                downscaled,
                format_name: if crate::i18n::is_en() {
                    format!("RAW ({ext}) · Preview")
                } else {
                    format!("RAW ({ext}) · 机内预览")
                },
                is_embedded_preview: true,
            });
        }
    }

    // Bounded signature-scan fallback if structured headers yielded no usable preview.
    let scan_len = file_len.min(MAX_FALLBACK_SCAN_BYTES);
    if let Some(prefix) = read_slice(&mut file, file_len, 0, scan_len) {
        let mut fallback = scan_embedded_jpegs(&prefix);
        fallback.sort_by(|a, b| {
            b.pixels()
                .cmp(&a.pixels())
                .then_with(|| b.length.cmp(&a.length))
        });
        for cand in fallback {
            if let Some(slice) = prefix.get(cand.offset..cand.offset.saturating_add(cand.length))
                && let Ok(img) = image::load_from_memory_with_format(slice, ImageFormat::Jpeg)
            {
                let orient = resolve_preview_orientation(
                    header_orient,
                    cand.orientation,
                    cand.width,
                    cand.height,
                );
                let (bgra, w, h, orig_w, orig_h, downscaled) =
                    finalize_raw_dynamic(img, orient, max_dim);
                return Ok(DecodedRaw {
                    bgra,
                    width: w,
                    height: h,
                    orig_width: orig_w,
                    orig_height: orig_h,
                    downscaled,
                    format_name: if crate::i18n::is_en() {
                        format!("RAW ({ext}) · Preview")
                    } else {
                        format!("RAW ({ext}) · 机内预览")
                    },
                    is_embedded_preview: true,
                });
            }
        }
    }

    // Final fallback: direct TIFF decoding (works for uncompressed/linear DNG) or full sensor decode.
    drop(file);
    if let Ok(sensor) = decode_raw_sensor(path, Some(max_dim)) {
        return Ok(sensor);
    }
    let data = fs::read(path).with_context(|| format!("无法读取 RAW 文件: {}", path.display()))?;
    if let Ok(img) = image::load_from_memory_with_format(&data, ImageFormat::Tiff) {
        let (bgra, w, h, orig_w, orig_h, downscaled) =
            finalize_raw_dynamic(img, header_orient, max_dim);
        return Ok(DecodedRaw {
            bgra,
            width: w,
            height: h,
            orig_width: orig_w,
            orig_height: orig_h,
            downscaled,
            format_name: format!("RAW ({ext})"),
            is_embedded_preview: false,
        });
    }

    Err(anyhow!(
        "{}",
        if crate::i18n::is_en() {
            format!("Could not decode {ext} (unsupported compressed RAW or corrupted file)")
        } else {
            format!("无法解码 {ext} 文件（可能是暂不支持的压缩 RAW 或文件已损坏）")
        }
    ))
}

/// Resolves the EXIF orientation to apply to an embedded JPEG preview without double-rotating
/// previews that were already physically rotated into portrait orientation by Lightroom/DNG writers.
fn resolve_preview_orientation(
    header_orient: u32,
    cand_orient: u32,
    cand_w: u32,
    cand_h: u32,
) -> u32 {
    if (2..=8).contains(&cand_orient) {
        return cand_orient;
    }
    if matches!(header_orient, 5..=8) && cand_h > cand_w {
        return 1;
    }
    header_orient
}

/// True camera RAW sensor demosaicing via pure-Rust `flashraw` (strips camera-baked JPEG looks).
///
/// Decodes sensor data into clean neutral sRGB BGRA8 using the streaming `EdgeAware` pipeline
/// with bounded memory limits, zero-copy pixel ownership transfer, and post-downscale rolling-row
/// luminance capture sharpening (cutting peak RAM by 4x-6x on 60-100MP sensors).
pub fn decode_raw_sensor(path: &Path, max_dim: Option<u32>) -> Result<DecodedRaw> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_else(|| "RAW".to_string());
    let bytes = fs::read(path).with_context(|| format!("无法读取 RAW 文件: {}", path.display()))?;
    let limits = flashraw::Limits::default()
        .with_max_samples(160_000_000)
        .with_max_output_pixels(160_000_000)
        .with_max_memory(2 * 1024 * 1024 * 1024);
    let raw = flashraw::FlashRaw::open_with(bytes, limits)
        .map_err(|e| anyhow!("FlashRaw 无法解析 {ext} 文件: {e}"))?;
    let mut opts = flashraw::DecodeOptions::new(flashraw::OutputFormat::Rgba8);
    opts.demosaic = flashraw::Demosaic::EdgeAware;
    opts.highlights = flashraw::Highlights::Blend;
    opts.tone = flashraw::Tone::Standard;
    opts.noise_reduction = flashraw::NoiseReduction::Auto;
    opts.limits = limits;
    let frame = raw
        .decode(opts)
        .map_err(|e| anyhow!("FlashRaw 传感器解码失败 ({ext}): {e}"))?;
    // Release the 60-200 MB raw source buffer immediately before any pixel transforms.
    drop(raw);
    let orig_w = frame.width();
    let orig_h = frame.height();
    let mut bgra_vec = match frame.data {
        flashraw::RawPixelData::U8(v) => v,
        _ => return Err(anyhow!("FlashRaw 未返回预期 Rgba8 像素缓冲")),
    };
    crate::decoder::rgba_to_bgra_in_place(&mut bgra_vec);
    let mut bgra = RgbaImage::from_raw(orig_w, orig_h, bgra_vec)
        .ok_or_else(|| anyhow!("FlashRaw 像素尺寸与缓冲大小不匹配"))?;
    let mut downscaled = false;
    if let Some(limit) = max_dim
        && orig_w.max(orig_h) > limit
    {
        let (nw, nh) = crate::decoder::cap_dims_preserve_aspect(orig_w, orig_h, limit);
        bgra = image::imageops::resize(&bgra, nw, nh, image::imageops::FilterType::CatmullRom);
        downscaled = true;
    }
    let (w, h) = bgra.dimensions();
    // Apply luminance-only capture sharpening AFTER downscaling using an O(W) 3-row rolling buffer
    // (avoids allocating a 240-400 MB full-frame f32 luma buffer on 60-100MP sensors).
    apply_raw_capture_sharpen(bgra.as_mut(), w as usize, h as usize);
    Ok(DecodedRaw {
        bgra,
        width: w,
        height: h,
        orig_width: orig_w,
        orig_height: orig_h,
        downscaled,
        format_name: if crate::i18n::is_en() {
            format!("RAW ({ext}) · Sensor RAW")
        } else {
            format!("RAW ({ext}) · 真 RAW 底片")
        },
        is_embedded_preview: false,
    })
}

/// Subtle luminance-only 3x3 unsharp mask using a 3-row rolling ring buffer (`O(W)` memory).
/// Compensates for optical low-pass filter / Bayer interpolation softness while keeping
/// flat regions noise-free via a small threshold.
fn apply_raw_capture_sharpen(bgra: &mut [u8], w: usize, h: usize) {
    if w < 3 || h < 3 || bgra.len() < w * h * 4 {
        return;
    }
    const AMOUNT: f32 = 0.32;
    const THRESHOLD: f32 = 1.2;

    let fill_row = |src: &[u8], y: usize, dst: &mut [f32]| {
        let row_bytes = &src[y * w * 4..(y + 1) * w * 4];
        for (px, out) in row_bytes.as_chunks::<4>().0.iter().zip(dst.iter_mut()) {
            *out = 0.2126 * px[2] as f32 + 0.7152 * px[1] as f32 + 0.0722 * px[0] as f32;
        }
    };

    let mut prev = vec![0.0f32; w];
    let mut curr = vec![0.0f32; w];
    let mut next = vec![0.0f32; w];
    fill_row(bgra, 0, &mut prev);
    fill_row(bgra, 1, &mut curr);

    for y in 1..(h - 1) {
        fill_row(bgra, y + 1, &mut next);
        let row_bytes = &mut bgra[y * w * 4..(y + 1) * w * 4];
        for x in 1..(w - 1) {
            let blur = (prev[x - 1]
                + 2.0 * prev[x]
                + prev[x + 1]
                + 2.0 * curr[x - 1]
                + 4.0 * curr[x]
                + 2.0 * curr[x + 1]
                + next[x - 1]
                + 2.0 * next[x]
                + next[x + 1])
                * (1.0 / 16.0);
            let diff = curr[x] - blur;
            if diff.abs() > THRESHOLD {
                let delta = diff * AMOUNT;
                let p = x * 4;
                row_bytes[p] = (row_bytes[p] as f32 + delta).clamp(0.0, 255.0) as u8;
                row_bytes[p + 1] = (row_bytes[p + 1] as f32 + delta).clamp(0.0, 255.0) as u8;
                row_bytes[p + 2] = (row_bytes[p + 2] as f32 + delta).clamp(0.0, 255.0) as u8;
            }
        }
        std::mem::swap(&mut prev, &mut curr);
        std::mem::swap(&mut curr, &mut next);
    }
}

/// Fast aspect-fit thumbnail extracted from the most appropriate embedded JPEG preview.
pub fn decode_raw_thumbnail(path: &Path, max_dim: u32) -> Result<RgbaImage> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_else(|| "RAW".to_string());
    let mut file =
        File::open(path).with_context(|| format!("无法读取 RAW 文件: {}", path.display()))?;
    let file_len = file.metadata()?.len();

    let mut header_orient = parse_tiff_orientation_file(&mut file, file_len)
        .filter(|&v| (1..=8).contains(&v))
        .unwrap_or_else(|| read_exif_orientation(path));

    let (mut candidates, cr3_orient) = collect_jpeg_candidates_file(&mut file, file_len, &ext);
    if header_orient == 1
        && let Some(o) = cr3_orient.filter(|&v| (1..=8).contains(&v) && v != 1)
    {
        header_orient = o;
    }
    let target = max_dim.saturating_mul(2).max(160);
    // Prefer the smallest candidate whose longer edge is >= target (fast decode, sharp thumb).
    candidates.sort_by(|a, b| {
        let a_ok = a.width.max(a.height) >= target;
        let b_ok = b.width.max(b.height) >= target;
        match (a_ok, b_ok) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            (true, true) => a.pixels().cmp(&b.pixels()),
            (false, false) => b.pixels().cmp(&a.pixels()),
        }
    });

    for cand in candidates {
        if let Some(slice) = read_slice(&mut file, file_len, cand.offset as u64, cand.length as u64)
            && let Ok(img) = image::load_from_memory_with_format(&slice, ImageFormat::Jpeg)
        {
            let orient = resolve_preview_orientation(
                header_orient,
                cand.orientation,
                cand.width,
                cand.height,
            );
            let small = resize_thumb_fast(img, max_dim);
            return Ok(if orient != 1 {
                apply_orientation(DynamicImage::ImageRgba8(small), orient).into_rgba8()
            } else {
                small
            });
        }
    }

    let scan_len = file_len.min(MAX_FALLBACK_SCAN_BYTES);
    if let Some(prefix) = read_slice(&mut file, file_len, 0, scan_len) {
        let mut fallback = scan_embedded_jpegs(&prefix);
        fallback.sort_by_key(|a| a.pixels());
        for cand in fallback {
            if let Some(slice) = prefix.get(cand.offset..cand.offset.saturating_add(cand.length))
                && let Ok(img) = image::load_from_memory_with_format(slice, ImageFormat::Jpeg)
            {
                let orient = resolve_preview_orientation(
                    header_orient,
                    cand.orientation,
                    cand.width,
                    cand.height,
                );
                let small = resize_thumb_fast(img, max_dim);
                return Ok(if orient != 1 {
                    apply_orientation(DynamicImage::ImageRgba8(small), orient).into_rgba8()
                } else {
                    small
                });
            }
        }
    }

    drop(file);
    let data = fs::read(path).with_context(|| format!("无法读取 RAW 文件: {}", path.display()))?;
    if let Ok(img) = image::load_from_memory_with_format(&data, ImageFormat::Tiff) {
        let small = resize_thumb_fast(img, max_dim);
        return Ok(if header_orient != 1 {
            apply_orientation(DynamicImage::ImageRgba8(small), header_orient).into_rgba8()
        } else {
            small
        });
    }

    Err(anyhow!("无法从 {ext} 提取缩略图"))
}

fn read_slice(file: &mut File, file_len: u64, offset: u64, length: u64) -> Option<Vec<u8>> {
    if length == 0 || length > MAX_PREVIEW_SLICE_BYTES {
        return None;
    }
    let end = offset.checked_add(length)?;
    if end > file_len {
        return None;
    }
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut buf = vec![0u8; length as usize];
    file.read_exact(&mut buf).ok()?;
    Some(buf)
}

fn read_exact_at(file: &mut File, file_len: u64, offset: u64, len: usize) -> Option<Vec<u8>> {
    let end = offset.checked_add(len as u64)?;
    if end > file_len {
        return None;
    }
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut buf = vec![0u8; len];
    file.read_exact(&mut buf).ok()?;
    Some(buf)
}

/// Canon CR3 top-level preview UUID (`eaf42b5e-1c98-4b88-b9fb-b7dc406e4d16`), whose body begins
/// with an 8-byte header prefix before the `PRVW` child box.
const CR3_PREVIEW_UUID: [u8; 16] = [
    0xea, 0xf4, 0x2b, 0x5e, 0x1c, 0x98, 0x4b, 0x88, 0xb9, 0xfb, 0xb7, 0xdc, 0x40, 0x6e, 0x4d, 0x16,
];

fn collect_jpeg_candidates_file(
    file: &mut File,
    file_len: u64,
    ext: &str,
) -> (Vec<JpegCandidate>, Option<u32>) {
    let mut out = Vec::new();
    let mut seen_offsets = HashSet::new();
    let mut cr3_orient = None;
    let Some(head) = read_exact_at(file, file_len, 0, (file_len.min(128)) as usize) else {
        return (out, None);
    };

    // 1. Fuji RAF dedicated header (`FUJIFILMCCD-RAW`).
    if (ext == "RAF" || head.starts_with(b"FUJIFILMCCD-RAW"))
        && head.len() >= 0x5C
        && let (Some(offset), Some(length)) = (read_u32_be(&head, 0x54), read_u32_be(&head, 0x58))
        && let Some(cand) = build_candidate_file(file, file_len, offset as u64, length as u64)
        && seen_offsets.insert(cand.offset)
    {
        out.push(cand);
    }

    // 2. Canon CR3 ISOBMFF box parser (`PRVW` / `THMB` / `CMT1` EXIF orientation).
    if ext == "CR3" || is_isobmff(&head) {
        let mut cr3_out = Vec::new();
        walk_isobmff_boxes_file(
            file,
            file_len,
            0,
            file_len,
            0,
            &mut cr3_out,
            &mut cr3_orient,
        );
        for cand in cr3_out {
            if seen_offsets.insert(cand.offset) {
                out.push(cand);
            }
        }
    }

    // 3. Standard TIFF / IFD / SubIFD walker (ARW, CR2, NEF, DNG, ORF, RW2, PEF, SRW, 3FR...).
    for cand in parse_tiff_jpegs_file(file, file_len, &head) {
        if seen_offsets.insert(cand.offset) {
            out.push(cand);
        }
    }

    (out, cr3_orient)
}

fn build_candidate_file(
    file: &mut File,
    file_len: u64,
    offset: u64,
    length: u64,
) -> Option<JpegCandidate> {
    if !(512..=MAX_PREVIEW_SLICE_BYTES).contains(&length) {
        return None;
    }
    let end = offset.checked_add(length)?;
    if end > file_len {
        return None;
    }
    // Read only up to 64 KB header prefix to probe SOI, dimensions, and EXIF orientation.
    let probe_len = length.min(64 * 1024) as usize;
    let probe = read_exact_at(file, file_len, offset, probe_len)?;
    if !probe.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return None;
    }
    let (w, h) = parse_jpeg_dimensions(&probe)?;
    if w == 0 || h == 0 {
        return None;
    }
    let orient = read_jpeg_orientation(&probe);
    Some(JpegCandidate {
        offset: offset as usize,
        length: length as usize,
        width: w,
        height: h,
        orientation: orient,
    })
}

fn walk_isobmff_boxes_file(
    file: &mut File,
    file_len: u64,
    start: u64,
    end: u64,
    depth: usize,
    out: &mut Vec<JpegCandidate>,
    cr3_orient: &mut Option<u32>,
) {
    if depth > 6 {
        return;
    }
    let mut pos = start;
    while pos.saturating_add(8) <= end {
        let Some(hdr) = read_exact_at(file, file_len, pos, 8) else {
            break;
        };
        let Some(size32) = read_u32_be(&hdr, 0) else {
            break;
        };
        let box_type = [hdr[4], hdr[5], hdr[6], hdr[7]];
        let (header_len, box_size) = if size32 == 1 {
            let Some(ext_hdr) = read_exact_at(file, file_len, pos + 8, 8) else {
                break;
            };
            let Some(size64) = read_u64_be(&ext_hdr, 0) else {
                break;
            };
            (16u64, size64)
        } else if size32 == 0 {
            (8u64, end - pos)
        } else {
            (8u64, size32 as u64)
        };
        if box_size < header_len {
            break;
        }
        let Some(box_end) = pos.checked_add(box_size) else {
            break;
        };
        if box_end > end {
            break;
        }
        let body_start = pos + header_len;

        if matches!(&box_type, b"moov" | b"trak" | b"mdia") {
            walk_isobmff_boxes_file(
                file,
                file_len,
                body_start,
                box_end,
                depth + 1,
                out,
                cr3_orient,
            );
        } else if &box_type == b"uuid" && body_start.saturating_add(16) <= box_end {
            let child_start = if read_exact_at(file, file_len, body_start, 16)
                .is_some_and(|u| u.as_slice() == CR3_PREVIEW_UUID)
                && body_start.saturating_add(24) <= box_end
            {
                // Canon's top-level preview UUID has an 8-byte header prefix before `PRVW`.
                body_start + 24
            } else {
                body_start + 16
            };
            walk_isobmff_boxes_file(
                file,
                file_len,
                child_start,
                box_end,
                depth + 1,
                out,
                cr3_orient,
            );
        } else if &box_type == b"CMT1"
            && cr3_orient.is_none()
            && body_start.saturating_add(8) <= box_end
        {
            if let Some(orient) = parse_tiff_orientation_at(file, file_len, body_start) {
                *cr3_orient = Some(orient);
            }
        } else if &box_type == b"PRVW" && body_start.saturating_add(20) <= box_end {
            let cand = read_exact_at(file, file_len, body_start, 20).and_then(|b| {
                let jpeg_len = read_u32_be(&b, 16)? as u64;
                build_candidate_file(file, file_len, body_start + 20, jpeg_len)
            });
            if let Some(c) = cand {
                out.push(c);
            } else if let Some(body) = read_slice(
                file,
                file_len,
                body_start,
                (box_end - body_start).min(MAX_PREVIEW_SLICE_BYTES),
            ) {
                for mut c in scan_embedded_jpegs(&body) {
                    c.offset = c.offset.saturating_add(body_start as usize);
                    out.push(c);
                }
            }
        } else if &box_type == b"THMB"
            && body_start.saturating_add(12) <= box_end
            && let Some(body) = read_slice(
                file,
                file_len,
                body_start,
                (box_end - body_start).min(8 * 1024 * 1024),
            )
        {
            for mut c in scan_embedded_jpegs(&body) {
                c.offset = c.offset.saturating_add(body_start as usize);
                out.push(c);
            }
        }

        pos = box_end;
    }
}

fn parse_tiff_orientation_file(file: &mut File, file_len: u64) -> Option<u32> {
    parse_tiff_orientation_at(file, file_len, 0)
}

fn parse_tiff_orientation_at(file: &mut File, file_len: u64, base: u64) -> Option<u32> {
    let head = read_exact_at(file, file_len, base, 8)?;
    let le = parse_tiff_endian(&head)?;
    let ifd0_rel = read_u32(&head, 4, le)? as u64;
    let ifd0 = base.checked_add(ifd0_rel)?;
    let cnt_bytes = read_exact_at(file, file_len, ifd0, 2)?;
    let count = read_u16(&cnt_bytes, 0, le)? as usize;
    let table_len = count.min(256).checked_mul(12)?;
    let table = read_exact_at(file, file_len, ifd0.checked_add(2)?, table_len)?;
    for i in 0..count.min(256) {
        let off = i * 12;
        if off + 12 > table.len() {
            break;
        }
        let tag = read_u16(&table, off, le)?;
        if tag == 0x0112 {
            let val = read_u16(&table, off + 8, le)? as u32;
            if (1..=8).contains(&val) {
                return Some(val);
            }
        }
    }
    None
}

fn parse_tiff_jpegs_file(file: &mut File, file_len: u64, head: &[u8]) -> Vec<JpegCandidate> {
    let Some(le) = parse_tiff_endian(head) else {
        return Vec::new();
    };
    let Some(first_ifd) = read_u32(head, 4, le).map(|v| v as u64) else {
        return Vec::new();
    };

    let mut queue = vec![first_ifd];
    let mut visited = HashSet::new();
    let mut out = Vec::new();

    while let Some(ifd_off) = queue.pop() {
        if visited.len() >= 64 || !visited.insert(ifd_off) {
            continue;
        }
        let Some(cnt_bytes) = read_exact_at(file, file_len, ifd_off, 2) else {
            continue;
        };
        let Some(entry_count) = read_u16(&cnt_bytes, 0, le).map(|v| v as usize) else {
            continue;
        };
        if entry_count > 512 {
            continue;
        }
        let Some(table_len) = entry_count.checked_mul(12) else {
            continue;
        };
        let Some(table_and_next) =
            read_exact_at(file, file_len, ifd_off + 2, table_len.saturating_add(4))
        else {
            continue;
        };

        let mut jpeg_off: Option<u64> = None;
        let mut jpeg_len: Option<u64> = None;
        let mut strip_off: Option<u64> = None;
        let mut strip_len: Option<u64> = None;
        let mut compression: Option<u32> = None;

        for i in 0..entry_count {
            let off = i * 12;
            let (Some(tag), Some(field_type), Some(count)) = (
                read_u16(&table_and_next, off, le),
                read_u16(&table_and_next, off + 2, le),
                read_u32(&table_and_next, off + 4, le),
            ) else {
                continue;
            };
            let val_field = off + 8;

            match tag {
                0x0201 => {
                    jpeg_off = read_scalar_usize(&table_and_next, field_type, count, val_field, le)
                        .map(|v| v as u64)
                }
                0x0202 => {
                    jpeg_len = read_scalar_usize(&table_and_next, field_type, count, val_field, le)
                        .map(|v| v as u64)
                }
                0x0111 if count == 1 => {
                    strip_off = read_scalar_usize(&table_and_next, field_type, count, val_field, le)
                        .map(|v| v as u64)
                }
                0x0117 if count == 1 => {
                    strip_len = read_scalar_usize(&table_and_next, field_type, count, val_field, le)
                        .map(|v| v as u64)
                }
                0x0103 => {
                    compression =
                        read_scalar_usize(&table_and_next, field_type, count, val_field, le)
                            .map(|v| v as u32)
                }
                0x014A => {
                    for sub in read_u32_array_file(
                        file,
                        file_len,
                        &table_and_next,
                        field_type,
                        count,
                        val_field,
                        le,
                        32,
                    ) {
                        queue.push(sub as u64);
                    }
                }
                0x8769 => {
                    if let Some(exif_ifd) =
                        read_scalar_usize(&table_and_next, field_type, count, val_field, le)
                    {
                        queue.push(exif_ifd as u64);
                    }
                }
                _ => {}
            }
        }

        if let (Some(o), Some(l)) = (jpeg_off, jpeg_len)
            && let Some(cand) = build_candidate_file(file, file_len, o, l)
        {
            out.push(cand);
        }
        if let (Some(o), Some(l)) = (strip_off, strip_len) {
            let looks_jpeg = matches!(compression, Some(6 | 7))
                || read_exact_at(file, file_len, o, 3).as_deref() == Some(&[0xFF, 0xD8, 0xFF]);
            if looks_jpeg && let Some(cand) = build_candidate_file(file, file_len, o, l) {
                out.push(cand);
            }
        }

        if let Some(next_ifd) = read_u32(&table_and_next, table_len, le).map(|v| v as u64)
            && next_ifd != 0
            && next_ifd < file_len
        {
            queue.push(next_ifd);
        }
    }

    out
}

#[allow(clippy::too_many_arguments)]
fn read_u32_array_file(
    file: &mut File,
    file_len: u64,
    table: &[u8],
    field_type: u16,
    count: u32,
    val_off: usize,
    le: bool,
    max_items: usize,
) -> Vec<u32> {
    if !matches!(field_type, 4 | 13) || count == 0 {
        return Vec::new();
    }
    let n = (count as usize).min(max_items);
    if n == 1 {
        return read_u32(table, val_off, le).into_iter().collect();
    }
    let Some(ptr) = read_u32(table, val_off, le).map(|v| v as u64) else {
        return Vec::new();
    };
    let Some(byte_len) = n.checked_mul(4) else {
        return Vec::new();
    };
    let Some(arr) = read_exact_at(file, file_len, ptr, byte_len) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        if let Some(off) = i.checked_mul(4)
            && let Some(v) = read_u32(&arr, off, le)
        {
            out.push(v);
        }
    }
    out
}

#[cfg(test)]
fn collect_jpeg_candidates(data: &[u8], ext: &str) -> Vec<JpegCandidate> {
    let mut out = Vec::new();
    let mut seen_offsets = HashSet::new();

    // 1. Fuji RAF dedicated header (`FUJIFILMCCD-RAW`).
    if (ext == "RAF" || data.starts_with(b"FUJIFILMCCD-RAW"))
        && let Some(cand) = parse_fuji_raf_jpeg(data)
        && seen_offsets.insert(cand.offset)
    {
        out.push(cand);
    }

    // 2. Canon CR3 ISOBMFF box parser (`PRVW` / `THMB`).
    if ext == "CR3" || is_isobmff(data) {
        for cand in parse_cr3_jpegs(data) {
            if seen_offsets.insert(cand.offset) {
                out.push(cand);
            }
        }
    }

    // 3. Standard TIFF / IFD / SubIFD walker (ARW, CR2, NEF, DNG, ORF, RW2, PEF, SRW, 3FR...).
    for cand in parse_tiff_jpegs(data) {
        if seen_offsets.insert(cand.offset) {
            out.push(cand);
        }
    }

    // 4. Bounded signature scan fallback if no decently sized preview was found.
    let best_px = out.iter().map(|c| c.pixels()).max().unwrap_or(0);
    if best_px < 640 * 480 {
        for cand in scan_embedded_jpegs(data) {
            if seen_offsets.insert(cand.offset) {
                out.push(cand);
            }
        }
    }

    out
}

fn is_isobmff(data: &[u8]) -> bool {
    data.len() >= 12 && &data[4..8] == b"ftyp"
}

#[cfg(test)]
fn parse_fuji_raf_jpeg(data: &[u8]) -> Option<JpegCandidate> {
    if data.len() < 0x5C || !data.starts_with(b"FUJIFILMCCD-RAW") {
        return None;
    }
    let offset = read_u32_be(data, 0x54)? as usize;
    let length = read_u32_be(data, 0x58)? as usize;
    build_candidate(data, offset, length)
}

#[cfg(test)]
fn parse_cr3_jpegs(data: &[u8]) -> Vec<JpegCandidate> {
    let mut out = Vec::new();
    walk_isobmff_boxes(data, 0, data.len(), 0, &mut out);
    out
}

#[cfg(test)]
fn walk_isobmff_boxes(
    data: &[u8],
    start: usize,
    end: usize,
    depth: usize,
    out: &mut Vec<JpegCandidate>,
) {
    if depth > 6 {
        return;
    }
    let mut pos = start;
    while pos + 8 <= end {
        let Some(size32) = read_u32_be(data, pos) else {
            break;
        };
        let box_type = &data[pos + 4..pos + 8];
        let (header_len, box_size) = if size32 == 1 {
            if pos + 16 > end {
                break;
            }
            let Some(size64) = read_u64_be(data, pos + 8) else {
                break;
            };
            (16usize, size64 as usize)
        } else if size32 == 0 {
            (8usize, end - pos)
        } else {
            (8usize, size32 as usize)
        };
        if box_size < header_len || pos.saturating_add(box_size) > end {
            break;
        }
        let body_start = pos + header_len;
        let box_end = pos + box_size;

        if matches!(box_type, b"moov" | b"trak" | b"mdia") {
            walk_isobmff_boxes(data, body_start, box_end, depth + 1, out);
        } else if box_type == b"uuid" && body_start + 16 <= box_end {
            // Canon CR3 stores PRVW/THMB inside a UUID container box after the 16-byte UUID.
            walk_isobmff_boxes(data, body_start + 16, box_end, depth + 1, out);
        } else if box_type == b"PRVW" && body_start + 16 <= box_end {
            // PRVW: version/flags(4) + unknown(2) + type(2) + w(2) + h(2) + unknown(4) + jpeg_size(4) + jpeg
            let cand = if body_start + 20 <= box_end {
                let jpeg_len = read_u32_be(data, body_start + 16).unwrap_or(0) as usize;
                let jpeg_off = body_start + 20;
                build_candidate(data, jpeg_off, jpeg_len)
            } else {
                None
            };
            if let Some(c) = cand {
                out.push(c);
            } else {
                out.extend(scan_embedded_jpegs_range(data, body_start, box_end));
            }
        } else if box_type == b"THMB" && body_start + 12 <= box_end {
            out.extend(scan_embedded_jpegs_range(data, body_start, box_end));
        }

        pos = box_end;
    }
}

fn parse_tiff_endian(data: &[u8]) -> Option<bool> {
    if data.len() < 8 {
        return None;
    }
    let le = match &data[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let magic = read_u16(data, 2, le)?;
    // 42 = standard TIFF/ARW/CR2/NEF/DNG/PEF/SRW, 0x0055 = Panasonic RW2, 0x4F52/0x5352 = Olympus ORF.
    if matches!(magic, 42 | 0x0055 | 0x4F52 | 0x5352) {
        Some(le)
    } else {
        None
    }
}

#[cfg(test)]
fn parse_tiff_jpegs(data: &[u8]) -> Vec<JpegCandidate> {
    let Some(le) = parse_tiff_endian(data) else {
        return Vec::new();
    };
    let Some(first_ifd) = read_u32(data, 4, le).map(|v| v as usize) else {
        return Vec::new();
    };

    let mut queue = vec![first_ifd];
    let mut visited = HashSet::new();
    let mut out = Vec::new();

    while let Some(ifd_off) = queue.pop() {
        if visited.len() >= 64 || !visited.insert(ifd_off) {
            continue;
        }
        if ifd_off + 2 > data.len() {
            continue;
        }
        let Some(entry_count) = read_u16(data, ifd_off, le).map(|v| v as usize) else {
            continue;
        };
        if entry_count > 512 {
            continue;
        }

        let mut jpeg_off: Option<usize> = None;
        let mut jpeg_len: Option<usize> = None;
        let mut strip_off: Option<usize> = None;
        let mut strip_len: Option<usize> = None;
        let mut compression: Option<u32> = None;

        for i in 0..entry_count {
            let off = ifd_off + 2 + i * 12;
            if off + 12 > data.len() {
                break;
            }
            let (Some(tag), Some(field_type), Some(count)) = (
                read_u16(data, off, le),
                read_u16(data, off + 2, le),
                read_u32(data, off + 4, le),
            ) else {
                continue;
            };
            let val_field = off + 8;

            match tag {
                0x0201 => jpeg_off = read_scalar_usize(data, field_type, count, val_field, le),
                0x0202 => jpeg_len = read_scalar_usize(data, field_type, count, val_field, le),
                0x0111 if count == 1 => {
                    strip_off = read_scalar_usize(data, field_type, count, val_field, le)
                }
                0x0117 if count == 1 => {
                    strip_len = read_scalar_usize(data, field_type, count, val_field, le)
                }
                0x0103 => {
                    compression =
                        read_scalar_usize(data, field_type, count, val_field, le).map(|v| v as u32)
                }
                0x014A => {
                    // SubIFDs pointer array (Sony ARW / Nikon NEF / Canon CR2 / DNG).
                    for sub in read_u32_array(data, field_type, count, val_field, le, 32) {
                        queue.push(sub as usize);
                    }
                }
                0x8769 => {
                    if let Some(exif_ifd) =
                        read_scalar_usize(data, field_type, count, val_field, le)
                    {
                        queue.push(exif_ifd);
                    }
                }
                _ => {}
            }
        }

        if let (Some(o), Some(l)) = (jpeg_off, jpeg_len)
            && let Some(cand) = build_candidate(data, o, l)
        {
            out.push(cand);
        }
        if let (Some(o), Some(l)) = (strip_off, strip_len) {
            let looks_jpeg = matches!(compression, Some(6 | 7))
                || o.checked_add(3).and_then(|end| data.get(o..end)) == Some(&[0xFF, 0xD8, 0xFF]);
            if looks_jpeg && let Some(cand) = build_candidate(data, o, l) {
                out.push(cand);
            }
        }

        let next_ptr_off = ifd_off + 2 + entry_count * 12;
        if let Some(next_ifd) = read_u32(data, next_ptr_off, le).map(|v| v as usize)
            && next_ifd != 0
            && next_ifd < data.len()
        {
            queue.push(next_ifd);
        }
    }

    out
}

fn scan_embedded_jpegs(data: &[u8]) -> Vec<JpegCandidate> {
    scan_embedded_jpegs_range(data, 0, data.len())
}

fn scan_embedded_jpegs_range(data: &[u8], start: usize, end: usize) -> Vec<JpegCandidate> {
    let mut out = Vec::new();
    let limit = end.min(data.len());
    let mut pos = start;
    // Cap matches so malformed huge files stay fast.
    while pos + 16 < limit && out.len() < 12 {
        let Some(rel) = find_jpeg_soi(&data[pos..limit]) else {
            break;
        };
        let soi = pos + rel;
        if let Some((w, h, orient, approx_end)) = probe_jpeg_stream(data, soi, limit)
            && w >= 128
            && h >= 96
            && approx_end > soi + 512
        {
            out.push(JpegCandidate {
                offset: soi,
                length: approx_end - soi,
                width: w,
                height: h,
                orientation: orient,
            });
            pos = approx_end;
            continue;
        }
        pos = soi + 3;
    }
    out
}

fn find_jpeg_soi(slice: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i + 3 < slice.len() {
        if slice[i] == 0xFF && slice[i + 1] == 0xD8 && slice[i + 2] == 0xFF {
            let m = slice[i + 3];
            // Valid markers directly after SOI (APP0..APP15, DQT, DHT, SOF0..SOF2, DRI, COM).
            if matches!(m, 0xE0..=0xEF | 0xDB | 0xC0..=0xC2 | 0xC4 | 0xDD | 0xFE) {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

#[cfg(test)]
fn build_candidate(data: &[u8], offset: usize, length: usize) -> Option<JpegCandidate> {
    if length < 512 {
        return None;
    }
    let end = offset.checked_add(length)?;
    let slice = data.get(offset..end)?;
    if !slice.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return None;
    }
    let (w, h) = parse_jpeg_dimensions(slice)?;
    if w == 0 || h == 0 {
        return None;
    }
    let orient = read_jpeg_orientation(slice);
    Some(JpegCandidate {
        offset,
        length,
        width: w,
        height: h,
        orientation: orient,
    })
}

/// Walks JPEG segments from SOI through SOS and scans to EOI (`FF D9`).
fn probe_jpeg_stream(data: &[u8], soi: usize, limit: usize) -> Option<(u32, u32, u32, usize)> {
    let slice = data.get(soi..limit)?;
    if slice.len() < 16 || !slice.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return None;
    }
    let (w, h) = parse_jpeg_dimensions(slice)?;
    let mut pos = 2usize;
    let mut in_entropy = false;
    while pos + 1 < slice.len() {
        if !in_entropy {
            if slice[pos] != 0xFF {
                return None;
            }
            while pos < slice.len() && slice[pos] == 0xFF {
                pos += 1;
            }
            if pos >= slice.len() {
                return None;
            }
            let marker = slice[pos];
            pos += 1;
            match marker {
                0xD8 | 0x01 | 0xD0..=0xD7 => continue,
                0xD9 => return Some((w, h, read_jpeg_orientation(&slice[..pos]), soi + pos)),
                0xDA => {
                    // Start of Scan: skip SOS header then scan entropy data for EOI.
                    if pos + 2 > slice.len() {
                        return None;
                    }
                    let seg_len = u16::from_be_bytes([slice[pos], slice[pos + 1]]) as usize;
                    if seg_len < 2 || pos + seg_len > slice.len() {
                        return None;
                    }
                    pos += seg_len;
                    in_entropy = true;
                }
                _ => {
                    if pos + 2 > slice.len() {
                        return None;
                    }
                    let seg_len = u16::from_be_bytes([slice[pos], slice[pos + 1]]) as usize;
                    if seg_len < 2 || pos + seg_len > slice.len() {
                        return None;
                    }
                    pos += seg_len;
                }
            }
        } else if slice[pos] == 0xFF {
            let next = slice[pos + 1];
            if next == 0x00 || (0xD0..=0xD7).contains(&next) || next == 0xFF {
                pos += if next == 0xFF { 1 } else { 2 };
            } else if next == 0xD9 {
                let end_rel = pos + 2;
                let orient = read_jpeg_orientation(&slice[..end_rel]);
                return Some((w, h, orient, soi + end_rel));
            } else {
                pos += 1;
            }
        } else {
            pos += 1;
        }
    }
    None
}

fn parse_jpeg_dimensions(slice: &[u8]) -> Option<(u32, u32)> {
    if slice.len() < 4 || slice[0] != 0xFF || slice[1] != 0xD8 {
        return None;
    }
    let mut pos = 2usize;
    while pos + 3 < slice.len() {
        if slice[pos] != 0xFF {
            return None;
        }
        while pos < slice.len() && slice[pos] == 0xFF {
            pos += 1;
        }
        if pos >= slice.len() {
            return None;
        }
        let marker = slice[pos];
        pos += 1;
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if matches!(marker, 0x01 | 0xD0..=0xD7) {
            continue;
        }
        if pos + 2 > slice.len() {
            return None;
        }
        let seg_len = u16::from_be_bytes([slice[pos], slice[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > slice.len() {
            return None;
        }
        if matches!(marker, 0xC0..=0xC2) && seg_len >= 7 {
            let h = u16::from_be_bytes([slice[pos + 3], slice[pos + 4]]) as u32;
            let w = u16::from_be_bytes([slice[pos + 5], slice[pos + 6]]) as u32;
            return Some((w, h));
        }
        pos += seg_len;
    }
    None
}

fn read_jpeg_orientation(slice: &[u8]) -> u32 {
    let mut cur = Cursor::new(slice);
    exif::Reader::new()
        .read_from_container(&mut cur)
        .ok()
        .and_then(|e| {
            e.get_field(exif::Tag::Orientation, exif::In::PRIMARY)
                .and_then(|f| f.value.get_uint(0))
                .filter(|&v| (1..=8).contains(&v))
        })
        .unwrap_or(1)
}

fn apply_orientation(img: DynamicImage, orientation: u32) -> DynamicImage {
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

fn resize_thumb_fast(img: DynamicImage, max_dim: u32) -> RgbaImage {
    let rgba = img.into_rgba8();
    let (w, h) = rgba.dimensions();
    if w <= max_dim && h <= max_dim {
        return rgba;
    }
    let scale = max_dim as f32 / w.max(h) as f32;
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    image::imageops::resize(&rgba, nw, nh, image::imageops::FilterType::Triangle)
}

fn read_u16(data: &[u8], off: usize, le: bool) -> Option<u16> {
    let b = data.get(off..off + 2)?;
    Some(if le {
        u16::from_le_bytes([b[0], b[1]])
    } else {
        u16::from_be_bytes([b[0], b[1]])
    })
}

fn read_u32(data: &[u8], off: usize, le: bool) -> Option<u32> {
    let b = data.get(off..off + 4)?;
    Some(if le {
        u32::from_le_bytes([b[0], b[1], b[2], b[3]])
    } else {
        u32::from_be_bytes([b[0], b[1], b[2], b[3]])
    })
}

fn read_u32_be(data: &[u8], off: usize) -> Option<u32> {
    read_u32(data, off, false)
}

fn read_u64_be(data: &[u8], off: usize) -> Option<u64> {
    let b = data.get(off..off + 8)?;
    Some(u64::from_be_bytes([
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
    ]))
}

fn read_scalar_usize(
    data: &[u8],
    field_type: u16,
    count: u32,
    val_off: usize,
    le: bool,
) -> Option<usize> {
    if count != 1 {
        return None;
    }
    match field_type {
        3 => read_u16(data, val_off, le).map(|v| v as usize), // SHORT
        4 | 13 => read_u32(data, val_off, le).map(|v| v as usize), // LONG / IFD
        _ => None,
    }
}

#[cfg(test)]
fn read_u32_array(
    data: &[u8],
    field_type: u16,
    count: u32,
    val_off: usize,
    le: bool,
    max_items: usize,
) -> Vec<u32> {
    if !matches!(field_type, 4 | 13) || count == 0 {
        return Vec::new();
    }
    let n = (count as usize).min(max_items);
    if n == 1 {
        return read_u32(data, val_off, le).into_iter().collect();
    }
    let Some(ptr) = read_u32(data, val_off, le).map(|v| v as usize) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        if let Some(off) = i.checked_mul(4).and_then(|d| ptr.checked_add(d))
            && let Some(v) = read_u32(data, off, le)
        {
            out.push(v);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn make_jpeg(w: u32, h: u32, color: [u8; 3]) -> Vec<u8> {
        let img = image::RgbImage::from_fn(w, h, |_, _| image::Rgb(color));
        let mut buf = Vec::new();
        DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut buf), ImageFormat::Jpeg)
            .expect("encode jpeg");
        buf
    }

    fn make_tiff_with_jpeg(jpeg: &[u8], orientation: u16) -> Vec<u8> {
        // Header (8) + IFD0 count (2) + 4 entries (48) + next IFD (4) = 62 -> JPEG at 64.
        let jpeg_off: u32 = 64;
        let mut buf = Vec::new();
        buf.extend_from_slice(b"II");
        buf.extend_from_slice(&42u16.to_le_bytes());
        buf.extend_from_slice(&8u32.to_le_bytes());
        buf.extend_from_slice(&4u16.to_le_bytes());

        // Orientation (0x0112)
        buf.extend_from_slice(&0x0112u16.to_le_bytes());
        buf.extend_from_slice(&3u16.to_le_bytes());
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&orientation.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());

        // Compression = 6 (JPEG)
        buf.extend_from_slice(&0x0103u16.to_le_bytes());
        buf.extend_from_slice(&3u16.to_le_bytes());
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&6u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());

        // JpegInterchangeFormat (0x0201)
        buf.extend_from_slice(&0x0201u16.to_le_bytes());
        buf.extend_from_slice(&4u16.to_le_bytes());
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&jpeg_off.to_le_bytes());

        // JpegInterchangeFormatLength (0x0202)
        buf.extend_from_slice(&0x0202u16.to_le_bytes());
        buf.extend_from_slice(&4u16.to_le_bytes());
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&(jpeg.len() as u32).to_le_bytes());

        buf.extend_from_slice(&0u32.to_le_bytes()); // next IFD
        buf.resize(jpeg_off as usize, 0);
        buf.extend_from_slice(jpeg);
        buf
    }

    #[test]
    fn tiff_arw_extracts_preview_and_applies_orientation() {
        let jpeg = make_jpeg(320, 180, [220, 120, 40]);
        let arw_bytes = make_tiff_with_jpeg(&jpeg, 6); // rotate 90° CW -> 180x320
        let tmp = std::env::temp_dir().join(format!("lumeview-raw-{}.arw", std::process::id()));
        fs::write(&tmp, &arw_bytes).unwrap();

        let decoded = decode_raw_full(&tmp, 1024).expect("decode synthetic ARW");
        assert_eq!(decoded.width, 180);
        assert_eq!(decoded.height, 320);
        assert!(decoded.is_embedded_preview);
        assert!(decoded.format_name.contains("ARW"));

        let thumb = decode_raw_thumbnail(&tmp, 128).expect("decode synthetic ARW thumb");
        assert!(thumb.width() <= 128 && thumb.height() <= 128);
        assert!(thumb.height() > thumb.width());

        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn fuji_raf_extracts_header_jpeg_preview() {
        let jpeg = make_jpeg(240, 160, [40, 160, 220]);
        let mut raf = vec![0u8; 128];
        raf[..15].copy_from_slice(b"FUJIFILMCCD-RAW");
        raf[0x54..0x58].copy_from_slice(&128u32.to_be_bytes());
        raf[0x58..0x5C].copy_from_slice(&(jpeg.len() as u32).to_be_bytes());
        raf.extend_from_slice(&jpeg);

        let cands = collect_jpeg_candidates(&raf, "RAF");
        assert_eq!(cands.len(), 1);
        assert_eq!(cands[0].width, 240);
        assert_eq!(cands[0].height, 160);
    }

    #[test]
    fn fallback_scan_finds_hidden_jpeg_stream() {
        let jpeg = make_jpeg(200, 150, [100, 200, 80]);
        let mut blob = vec![0xAA; 64];
        blob.extend_from_slice(&jpeg);
        blob.extend_from_slice(&[0x55; 32]);

        let cands = scan_embedded_jpegs(&blob);
        assert_eq!(cands.len(), 1);
        assert_eq!(cands[0].width, 200);
        assert_eq!(cands[0].height, 150);
    }

    #[test]
    fn corrupt_raw_returns_error_without_panic() {
        let tmp = std::env::temp_dir().join(format!("lumeview-corrupt-{}.cr3", std::process::id()));
        fs::write(&tmp, b"not a valid raw file").unwrap();
        assert!(decode_raw_full(&tmp, 1024).is_err());
        assert!(decode_raw_thumbnail(&tmp, 128).is_err());
        let _ = fs::remove_file(&tmp);
    }

    #[test]
    fn cr3_prvw_box_extracts_preview_via_seek() {
        let jpeg = make_jpeg(260, 180, [10, 140, 240]);
        let mut prvw = Vec::new();
        prvw.extend_from_slice(&[0u8; 16]);
        prvw.extend_from_slice(&(jpeg.len() as u32).to_be_bytes());
        prvw.extend_from_slice(&jpeg);
        let prvw_len = (8 + prvw.len()) as u32;

        let mut uuid_body = vec![0x11u8; 16];
        uuid_body.extend_from_slice(&prvw_len.to_be_bytes());
        uuid_body.extend_from_slice(b"PRVW");
        uuid_body.extend_from_slice(&prvw);
        let uuid_len = (8 + uuid_body.len()) as u32;

        let mut cr3 = Vec::new();
        cr3.extend_from_slice(&12u32.to_be_bytes());
        cr3.extend_from_slice(b"ftyp");
        cr3.extend_from_slice(b"crx ");
        cr3.extend_from_slice(&uuid_len.to_be_bytes());
        cr3.extend_from_slice(b"uuid");
        cr3.extend_from_slice(&uuid_body);

        let tmp = std::env::temp_dir().join(format!("lumeview-synth-{}.cr3", std::process::id()));
        fs::write(&tmp, &cr3).unwrap();
        let decoded = decode_raw_full(&tmp, 1024).expect("decode synthetic CR3");
        assert_eq!(decoded.width, 260);
        assert_eq!(decoded.height, 180);
        let _ = fs::remove_file(&tmp);
    }
}

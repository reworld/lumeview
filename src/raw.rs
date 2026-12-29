//! Pure-Rust camera RAW preview extractor & metadata helper.
//!
//! Decodes high-resolution camera-embedded JPEG previews from common RAW formats
//! (Sony ARW, Canon CR2/CR3, Nikon NEF/NRW, Fuji RAF, Adobe DNG, Olympus ORF,
//! Panasonic RW2, Pentax PEF, Samsung SRW, Hasselblad 3FR, etc.) with zero
//! external codecs or C dependencies, falling back to direct TIFF raster decoding
//! for uncompressed DNG/TIFF RAW files.

use crate::metadata::read_exif_orientation;
use anyhow::{Context, Result, anyhow};
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, RgbaImage};
use std::collections::HashSet;
use std::fs;
use std::io::Cursor;
use std::path::Path;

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
    pub rgba: RgbaImage,
    pub width: u32,
    pub height: u32,
    pub format_name: String,
    pub is_embedded_preview: bool,
}

/// Decodes a RAW file to RGBA8 for full viewport viewing (picks the largest embedded preview).
pub fn decode_raw_full(path: &Path, max_dim: u32) -> Result<DecodedRaw> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_else(|| "RAW".to_string());
    let data = fs::read(path).with_context(|| format!("无法读取 RAW 文件: {}", path.display()))?;

    let mut candidates = collect_jpeg_candidates(&data, &ext);
    let header_orient = parse_tiff_orientation(&data)
        .filter(|&v| (1..=8).contains(&v))
        .unwrap_or_else(|| read_exif_orientation(path));

    // Try largest embedded JPEG previews first.
    candidates.sort_by(|a, b| b.pixels().cmp(&a.pixels()).then_with(|| b.length.cmp(&a.length)));
    for cand in candidates {
        if let Some(slice) = data.get(cand.offset..cand.offset.saturating_add(cand.length)) {
            if let Ok(img) = image::load_from_memory_with_format(slice, ImageFormat::Jpeg) {
                let orient = if header_orient != 1 {
                    header_orient
                } else {
                    cand.orientation
                };
                let oriented = apply_orientation(img, orient);
                let (rgba, w, h) = cap_rgba(oriented.to_rgba8(), max_dim);
                return Ok(DecodedRaw {
                    rgba,
                    width: w,
                    height: h,
                    format_name: format!("RAW ({ext}) · 机内预览"),
                    is_embedded_preview: true,
                });
            }
        }
    }

    // Fallback: try direct TIFF decoding (works for uncompressed/linear DNG).
    if let Ok(img) = image::load_from_memory_with_format(&data, ImageFormat::Tiff) {
        let oriented = apply_orientation(img, header_orient);
        let (rgba, w, h) = cap_rgba(oriented.to_rgba8(), max_dim);
        return Ok(DecodedRaw {
            rgba,
            width: w,
            height: h,
            format_name: format!("RAW ({ext})"),
            is_embedded_preview: false,
        });
    }

    Err(anyhow!(
        "无法从 {ext} 文件中提取预览图（可能是暂不支持的压缩 RAW 或文件已损坏）"
    ))
}

/// Fast aspect-fit thumbnail extracted from the most appropriate embedded JPEG preview.
pub fn decode_raw_thumbnail(path: &Path, max_dim: u32) -> Result<RgbaImage> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_else(|| "RAW".to_string());
    let data = fs::read(path).with_context(|| format!("无法读取 RAW 文件: {}", path.display()))?;

    let mut candidates = collect_jpeg_candidates(&data, &ext);
    let header_orient = parse_tiff_orientation(&data)
        .filter(|&v| (1..=8).contains(&v))
        .unwrap_or(1);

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
        if let Some(slice) = data.get(cand.offset..cand.offset.saturating_add(cand.length)) {
            if let Ok(img) = image::load_from_memory_with_format(slice, ImageFormat::Jpeg) {
                let orient = if header_orient != 1 {
                    header_orient
                } else {
                    cand.orientation
                };
                let oriented = apply_orientation(img, orient);
                return Ok(oriented.thumbnail(max_dim, max_dim).to_rgba8());
            }
        }
    }

    if let Ok(img) = image::load_from_memory_with_format(&data, ImageFormat::Tiff) {
        let oriented = apply_orientation(img, header_orient);
        return Ok(oriented.thumbnail(max_dim, max_dim).to_rgba8());
    }

    Err(anyhow!("无法从 {ext} 提取缩略图"))
}

fn collect_jpeg_candidates(data: &[u8], ext: &str) -> Vec<JpegCandidate> {
    let mut out = Vec::new();
    let mut seen_offsets = HashSet::new();

    // 1. Fuji RAF dedicated header (`FUJIFILMCCD-RAW`).
    if ext == "RAF" || data.starts_with(b"FUJIFILMCCD-RAW") {
        if let Some(cand) = parse_fuji_raf_jpeg(data) {
            if seen_offsets.insert(cand.offset) {
                out.push(cand);
            }
        }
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

fn parse_fuji_raf_jpeg(data: &[u8]) -> Option<JpegCandidate> {
    if data.len() < 0x5C || !data.starts_with(b"FUJIFILMCCD-RAW") {
        return None;
    }
    let offset = read_u32_be(data, 0x54)? as usize;
    let length = read_u32_be(data, 0x58)? as usize;
    build_candidate(data, offset, length)
}

fn parse_cr3_jpegs(data: &[u8]) -> Vec<JpegCandidate> {
    let mut out = Vec::new();
    walk_isobmff_boxes(data, 0, data.len(), 0, &mut out);
    out
}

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

fn parse_tiff_orientation(data: &[u8]) -> Option<u32> {
    let le = parse_tiff_endian(data)?;
    let ifd0 = read_u32(data, 4, le)? as usize;
    if ifd0 + 2 > data.len() {
        return None;
    }
    let count = read_u16(data, ifd0, le)? as usize;
    for i in 0..count.min(256) {
        let off = ifd0 + 2 + i * 12;
        if off + 12 > data.len() {
            break;
        }
        let tag = read_u16(data, off, le)?;
        if tag == 0x0112 {
            let val = read_u16(data, off + 8, le)? as u32;
            if (1..=8).contains(&val) {
                return Some(val);
            }
        }
    }
    None
}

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

        if let (Some(o), Some(l)) = (jpeg_off, jpeg_len) {
            if let Some(cand) = build_candidate(data, o, l) {
                out.push(cand);
            }
        }
        if let (Some(o), Some(l)) = (strip_off, strip_len) {
            let looks_jpeg = matches!(compression, Some(6 | 7))
                || data.get(o..o + 3) == Some(&[0xFF, 0xD8, 0xFF]);
            if looks_jpeg {
                if let Some(cand) = build_candidate(data, o, l) {
                    out.push(cand);
                }
            }
        }

        let next_ptr_off = ifd_off + 2 + entry_count * 12;
        if let Some(next_ifd) = read_u32(data, next_ptr_off, le).map(|v| v as usize) {
            if next_ifd != 0 && next_ifd < data.len() {
                queue.push(next_ifd);
            }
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
        if let Some((w, h, orient, approx_end)) = probe_jpeg_stream(data, soi, limit) {
            if w >= 128 && h >= 96 && approx_end > soi + 512 {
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
        if matches!(marker, 0xC0 | 0xC1 | 0xC2) && seg_len >= 7 {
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

fn cap_rgba(rgba: RgbaImage, max_dim: u32) -> (RgbaImage, u32, u32) {
    let (w, h) = rgba.dimensions();
    if w <= max_dim && h <= max_dim {
        return (rgba, w, h);
    }
    let scale = max_dim as f32 / w.max(h) as f32;
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    let resized = image::imageops::resize(&rgba, nw, nh, FilterType::Triangle);
    (resized, nw, nh)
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
        if let Some(v) = read_u32(data, ptr + i * 4, le) {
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
}
